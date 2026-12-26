//! Terminal capabilities for human-readable CLI output. A redirection of
//! stdout must never inherit the layout or color support of stderr.
use std::borrow::Cow;
use std::io::{self, IsTerminal, Write};

fn interactive() -> bool {
    !matches!(std::env::var("TERM").as_deref(), Ok("dumb" | "unknown"))
}

pub(super) fn stdout_terminal() -> bool {
    static TERMINAL: std::sync::LazyLock<bool> =
        std::sync::LazyLock::new(|| io::stdout().is_terminal() && interactive());
    *TERMINAL
}

pub(super) fn stderr_terminal() -> bool {
    io::stderr().is_terminal() && interactive()
}

pub fn stderr_color() -> bool {
    stderr_terminal() && std::env::var_os("NO_COLOR").is_none()
}

pub(crate) fn stdout_color() -> bool {
    static ENABLED: std::sync::LazyLock<bool> =
        std::sync::LazyLock::new(|| stdout_terminal() && std::env::var_os("NO_COLOR").is_none());
    *ENABLED
}

pub(super) fn styled(line: &str) -> Cow<'_, str> {
    if stdout_color() {
        Cow::Borrowed(line)
    } else {
        console::strip_ansi_codes(line)
    }
}

pub(super) fn columns() -> usize {
    crossterm::terminal::size()
        .ok()
        .map(|(w, _)| usize::from(w))
        .filter(|&w| w > 0)
        .unwrap_or(80)
}

/// A short reader (e.g. head) closing the pipe is normal for a listing.
pub(super) fn write_stdout(bytes: &[u8]) -> io::Result<()> {
    match io::stdout().lock().write_all(bytes) {
        Err(e) if e.kind() == io::ErrorKind::BrokenPipe => Ok(()),
        result => result,
    }
}

/// Rust format widths count scalars, so aligned tables need explicit cell padding.
/// Never discard a filename because a redirected output has no terminal width.
pub(super) fn cell(value: &str, width: usize) -> String {
    use unicode_width::UnicodeWidthStr;
    let mut value = if stdout_terminal() {
        crate::display::fit_name(value, width)
    } else {
        crate::display::one_line(value).into_owned()
    };
    value.push_str(&" ".repeat(width.saturating_sub(value.width())));
    value
}

pub(super) fn table_width() -> usize {
    if stdout_terminal() { columns() } else { 120 }
}

#[cfg(test)]
mod tests {
    #[test]
    fn pad_counts_cells_instead_of_scalars() {
        assert_eq!(super::cell("甲号", 6), "甲号  ");
        assert_eq!(super::cell("e\u{301}!", 4), "e\u{301}!  ");
    }
}
