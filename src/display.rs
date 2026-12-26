//! Cell-aware text shared by terminal lists, paths and transfer progress.
use std::borrow::Cow;
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

/// Never let a filename write a newline, a tab or a terminal escape.
pub(crate) fn one_line(text: &str) -> Cow<'_, str> {
    let unsafe_char = |ch: char| {
        ch.is_control()
            || matches!(
                ch, '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'
            )
    };
    if text.contains(unsafe_char) {
        Cow::Owned(text.replace(unsafe_char, "�"))
    } else {
        Cow::Borrowed(text)
    }
}

/// Shorten in the middle. File extensions and distinguishing suffixes matter
/// as much as the beginning of a filename; for paths prefer the last component.
pub(crate) fn fit_name(text: &str, width: usize) -> String {
    let text = one_line(text);
    if text.width() <= width {
        return text.into_owned();
    }
    if width <= 1 {
        return "…".repeat(width);
    }
    if width >= 4
        && let Some(path) = text.strip_prefix('/')
    {
        // Keep complete components. A fragment of a parent is easy to
        // mistake for an actual directory when reading a breadcrumb.
        if !path.contains('/') {
            return format!("/{}", fit_name(path, width - 1));
        }
        let mut parts = path.rsplit('/');
        let last = parts.next().unwrap_or_default();
        if last.width() > width - 3 {
            return format!("/…/{}", fit_name(last, width - 3));
        }
        let mut room = width - 3 - last.width();
        let mut start = path.len() - last.len();
        for parent in parts {
            let cells = parent.width() + 1;
            if cells > room {
                break;
            }
            room -= cells;
            start -= parent.len() + 1;
        }
        return format!("/…/{}", &path[start..]);
    }
    let room = width - 1;
    let tail_room = (room / 3).max(4).min(room.saturating_sub(1));
    let mut tail = text.len();
    let mut used = 0;
    for (i, cluster) in text.grapheme_indices(true).rev() {
        if used + cluster.width() > tail_room {
            break;
        }
        used += cluster.width();
        tail = i;
    }
    let mut head = 0;
    for cluster in text[..tail].graphemes(true) {
        if used + cluster.width() > room {
            break;
        }
        used += cluster.width();
        head += cluster.len();
    }
    format!("{}…{}", &text[..head], &text[tail..])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_titles_keep_suffixes_and_graphemes_within_the_cell_budget() {
        for name in [
            "项目_拍摄_01_final.mp4",
            "🏕️👩‍🔬_Café_e\u{301}👩‍💻.mov",
            "/目录/資料/相片/京都",
        ] {
            for width in 0..=name.width() + 2 {
                let result = fit_name(name, width);
                assert!(result.width() <= width, "{width}: {result:?}");
                assert!(!result.ends_with('\u{200d}'));
                assert!(!result.contains("…\u{301}"));
            }
        }
        assert!(fit_name("项目_拍摄_01_final.mp4", 15).ends_with(".mp4"));
        assert_eq!(fit_name("/目录/資料/相片/京都", 12), "/…/相片/京都");
        assert_eq!(fit_name("/Photos/01 Travel/京都", 11), "/…/京都");
        assert_eq!(fit_name("/Files/very-long-name.pdf", 13), "/…/very-….pdf");
        assert_eq!(fit_name("a\r\nb\x1b", 10), "a��b�");
    }
}
