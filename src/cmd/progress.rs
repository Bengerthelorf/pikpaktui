//! One transient stderr line. Short operations finish before the first paint.
//! A channel wakes the painter on completion, including early error returns.
use super::{format_size, output};
use crate::display::fit_name;
use std::{
    io::{self, Write},
    sync::mpsc::{self, RecvTimeoutError},
    thread,
    time::{Duration, Instant},
};
use unicode_width::UnicodeWidthStr;

pub(super) struct LiveLine {
    stop: mpsc::Sender<()>,
    worker: Option<thread::JoinHandle<()>>,
}

impl LiveLine {
    pub(super) fn new(msg: &str) -> Option<Self> {
        let msg = msg.to_owned();
        Self::start(move |width| fit_name(&msg, width))
    }

    fn start(mut line: impl FnMut(usize) -> String + Send + 'static) -> Option<Self> {
        if !output::stderr_terminal() || !output::stdout_terminal() {
            return None;
        }
        let (stop, rx) = mpsc::channel();
        let worker = thread::spawn(move || {
            let frames = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];
            let color = output::stderr_color();
            let mut previous = 0;
            let mut tick = 0;
            let mut delay = Duration::from_millis(180);
            while rx.recv_timeout(delay) == Err(RecvTimeoutError::Timeout) {
                delay = Duration::from_millis(125);
                let cells = output::columns().saturating_sub(1);
                if cells < 12 {
                    continue;
                }
                let text = line(cells - 2);
                let frame = frames[tick % frames.len()];
                let width = text.width() + 2;
                let pad = " ".repeat(previous.min(cells).saturating_sub(width));
                let mut err = io::stderr().lock();
                let result = if color {
                    write!(err, "\r\x1b[96m{frame}\x1b[0m {}{pad}", color_track(&text))
                } else {
                    write!(err, "\r{frame} {text}{pad}")
                };
                if result.and_then(|_| err.flush()).is_err() {
                    return;
                }
                previous = width;
                tick += 1;
            }
            if previous > 0 {
                let n = previous.min(output::columns().saturating_sub(1));
                let _ = write!(io::stderr(), "\r{}\r", " ".repeat(n));
            }
        });
        Some(Self {
            stop,
            worker: Some(worker),
        })
    }

    pub(super) fn transfer(
        name: String,
        mut sample: impl FnMut() -> (String, u64, u64) + Send + 'static,
    ) -> Option<Self> {
        let mut last = None;
        let mut speed: Option<f64> = None;
        Self::start(move |width| {
            let (stage, bytes, total) = sample();
            let now = Instant::now();
            // Don't count a resumed prefix, a hash pass or a retried range
            // toward the next phase's throughput.
            match &last {
                Some((previous, done, at)) if *previous == stage && bytes >= *done => {
                    // Disk and network counters may arrive in bursts. Measure
                    // from the last change, not the most recent animation tick.
                    let elapsed = now.duration_since(*at).as_secs_f64();
                    if bytes > *done && elapsed > 0.0 {
                        let rate = (bytes - *done) as f64 / elapsed;
                        speed = Some(speed.map_or(rate, |s| s * 0.75 + rate * 0.25));
                        last = Some((stage.clone(), bytes, now));
                    } else if elapsed >= 2.0 {
                        speed = None;
                    }
                }
                _ => {
                    last = Some((stage.clone(), bytes, now));
                    speed = None;
                }
            }
            transfer_line(width, &stage, &name, bytes, total, speed)
        })
    }
}

impl Drop for LiveLine {
    fn drop(&mut self) {
        let _ = self.stop.send(());
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

// Apply color only after measuring the plain line, keeping the spinner
// and progress track distinguishable even when color is turned off.
fn color_track(text: &str) -> std::borrow::Cow<'_, str> {
    let Some((stage, track)) = text.split_once("  ") else {
        return text.into();
    };
    let unfilled = track.trim_start_matches('━');
    let rest = unfilled.trim_start_matches('─');
    if rest == track {
        return text.into();
    }
    let done = &track[..track.len() - unfilled.len()];
    let remaining = &unfilled[..unfilled.len() - rest.len()];
    format!("{stage}  \x1b[96m{done}\x1b[90m{remaining}\x1b[0m{rest}").into()
}

fn transfer_line(
    width: usize,
    stage: &str,
    name: &str,
    bytes: u64,
    total: u64,
    speed: Option<f64>,
) -> String {
    let stage = if stage == "Uploading" && total > 0 && bytes >= total {
        "Waiting for server"
    } else {
        stage
    };
    let pct = if total > 0 {
        (u128::from(bytes.min(total)) * 100 / u128::from(total)) as usize
    } else {
        0
    };
    let mut left = stage.to_string();
    let mut right = String::new();
    let active = matches!(stage, "Downloading" | "Uploading" | "Hashing");
    if active && total > 0 {
        right = format!("{pct:>3}%");
    }
    let mut append = |part: String| {
        let sep = if right.is_empty() { "" } else { "  " };
        if stage.width() + 2 + right.width() + sep.len() + part.width() <= width {
            right.push_str(sep);
            right.push_str(&part);
            true
        } else {
            false
        }
    };
    if active {
        let done = format_size(bytes);
        if total == 0 || !append(format!("{done} / {}", format_size(total))) {
            append(done);
        }
        if let Some(rate) = speed.filter(|&rate| rate >= 1.0 && rate.is_finite())
            && append(format!("{}/s", format_size(rate as u64)))
            && total > bytes
        {
            let secs = ((total - bytes) as f64 / rate).ceil() as u64;
            append(format!("ETA {:02}:{:02}", secs / 60, secs % 60));
        }
    }
    let spare = width.saturating_sub(left.width() + right.width() + 2);
    if active && total > 0 && spare >= 12 {
        let bar = (spare / 2).clamp(8, 28);
        let done = bar * pct / 100;
        left.push_str(&format!("  {}{}", "━".repeat(done), "─".repeat(bar - done)));
    }
    let spare = width.saturating_sub(left.width() + right.width() + 2);
    if spare >= 10 {
        left.push_str("  ");
        left.push_str(&fit_name(name, spare - 2));
    }
    if right.is_empty() {
        fit_name(&left, width)
    } else if left.width() + 2 + right.width() <= width {
        format!(
            "{left}{}{right}",
            " ".repeat(width - left.width() - right.width())
        )
    } else {
        fit_name(&format!("{stage} {right}"), width)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn narrow_transfers_fit_and_unknown_totals_do_not_guess() {
        for width in 0..=320 {
            for (bytes, total) in [(0, 0), (99, 0), (45, 100), (u64::MAX, u64::MAX)] {
                let line = transfer_line(
                    width,
                    "Downloading",
                    "月夜旅行🎞️_2026.mp4",
                    bytes,
                    total,
                    Some(1024.),
                );
                assert!(line.width() <= width, "{width} {line}");
                if total == 0 {
                    assert!(!line.contains('%') && !line.contains("ETA"));
                }
            }
        }
        let line = transfer_line(96, "Uploading", "example.mp4", 20, 100, Some(10.));
        for text in ["20%", "ETA 00:08", "10 B/s", "example.mp4"] {
            assert!(line.contains(text), "{line}");
        }
        assert_eq!(console::strip_ansi_codes(&color_track(&line)), line);
        let line = transfer_line(80, "Uploading", "example.mp4", 100, 100, None);
        assert!(!line.contains("100%") && line.contains("Waiting for server"));
        let line = transfer_line(80, "Finalizing", "example.mp4", 100, 100, None);
        assert!(!line.contains("100%") && line.contains("Finalizing"));
    }
}
