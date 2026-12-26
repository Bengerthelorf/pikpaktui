use super::{B, COMMAND_GROUPS, D, G, R, command_help_text, output};
use anyhow::Result;
use unicode_width::UnicodeWidthStr;

const CYAN: &str = "\x1b[36m";

pub fn run(short: bool) -> Result<()> {
    print_help(&overview(width(), short))
}

pub(super) fn command(cmd: &str) -> Result<()> {
    let (usage, desc, body) = command_help_text(cmd);
    let text = format!(
        "{B}pikpaktui {CYAN}{cmd}{R}  {desc}\n\n{B}Usage{R}  {G}pikpaktui{R} {usage}\n\n{body}"
    );
    let mut out = String::new();
    let width = width();
    for line in text.lines() {
        push_line(&mut out, line, width, 4);
    }
    print_help(&out)
}

fn width() -> usize {
    if output::stdout_terminal() {
        output::columns()
    } else {
        100
    }
}

fn print_help(text: &str) -> Result<()> {
    Ok(output::write_stdout(output::styled(text).as_bytes())?)
}

fn overview(width: usize, short: bool) -> String {
    let mut out = String::new();
    let version = env!("CARGO_PKG_VERSION");
    push_line(
        &mut out,
        &format!("{B}{CYAN}pikpaktui{R}  {D}v{version}{R}   PikPak cloud storage"),
        width,
        2,
    );
    push_line(
        &mut out,
        "  pikpaktui                  Open the file browser",
        width,
        4,
    );
    push_line(
        &mut out,
        "  pikpaktui <command> --help Show options and examples",
        width,
        4,
    );
    if short {
        out.push('\n');
        for (group, commands) in COMMAND_GROUPS {
            let line = if width >= 54 {
                format!("  {B}{group:<19}{R}{G}{}{R}", commands.join("  "))
            } else {
                format!("{B}{group}{R}  {G}{}{R}", commands.join(" "))
            };
            push_line(&mut out, &line, width, if width >= 54 { 21 } else { 2 });
        }
        out.push('\n');
        push_line(
            &mut out,
            "  --help  Command descriptions    -V  Version",
            width,
            2,
        );
        return out;
    }
    for (group, commands) in COMMAND_GROUPS {
        out.push('\n');
        push_line(&mut out, &format!("{B}{group}{R}"), width, 0);
        for cmd in *commands {
            let (_, desc, _) = command_help_text(cmd);
            let line = format!("  {G}{cmd:<13}{R}{desc}");
            push_line(&mut out, &line, width, if width >= 44 { 15 } else { 4 });
        }
    }
    out.push('\n');
    push_line(&mut out, "  -h             Quick command list", width, 4);
    push_line(
        &mut out,
        "  --help         Show command descriptions",
        width,
        4,
    );
    push_line(&mut out, "  -V, --version  Show version", width, 4);
    out
}

/// Preserve the author's spacing and styles on lines that already fit.
/// Wrap long usage examples and descriptions at words, keeping a hanging
/// indent. A single long option is kept intact for copying.
fn push_line(out: &mut String, line: &str, width: usize, indent: usize) {
    let plain = console::strip_ansi_codes(line);
    if plain.width() <= width {
        out.push_str(line);
    } else {
        let indent = indent.min(width / 2);
        let mut used = 0;
        for chunk in plain.split_inclusive(' ') {
            let word = chunk.trim_end();
            if !word.is_empty() && used > 0 && used + word.width() > width {
                while out.ends_with(' ') {
                    out.pop();
                }
                out.push('\n');
                out.push_str(&" ".repeat(indent));
                used = indent;
            }
            out.push_str(chunk);
            used += chunk.width();
        }
    }
    out.push('\n');
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quick_reference_fits_a_standard_terminal_and_lists_every_command() {
        let help = overview(80, true);
        let plain = console::strip_ansi_codes(&help);
        assert!(plain.lines().count() <= 20);
        assert!(plain.lines().all(|line| line.width() <= 80));
        for (_, commands) in COMMAND_GROUPS {
            for cmd in *commands {
                assert!(plain.split_whitespace().any(|word| word == *cmd), "{cmd}");
            }
        }
    }

    #[test]
    fn command_index_is_readable_at_phone_and_desktop_widths() {
        for width in [24, 36, 40, 60, 80, 160] {
            let help = overview(width, false);
            let plain = console::strip_ansi_codes(&help);
            for line in plain.lines() {
                assert!(line.width() <= width, "width {width} {line:?}");
            }
            for (_, group) in COMMAND_GROUPS {
                for cmd in *group {
                    assert!(plain.contains(cmd));
                }
            }
        }
    }
}
