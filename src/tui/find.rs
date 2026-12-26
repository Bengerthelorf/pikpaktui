//! Incremental find in the current listing. Keep the original entries and
//! their indices intact so actions, history and previews still refer to them.
use super::{App, Entry, InputMode, KeyCode, KeyModifiers, handle_text_input};

pub(super) struct Find {
    pub(super) query: String,
    original: Option<String>,
    original_index: usize,
    original_scroll: usize,
    hits: Vec<usize>,
}

impl Find {
    pub(super) fn new(app: &App) -> Self {
        Self {
            query: String::new(),
            original: app.current_entry().map(|e| e.id.clone()),
            original_index: app.selected,
            original_scroll: app.scroll_offset.get(),
            hits: Vec::new(),
        }
    }

    // Rebuild only on an edit or a replacement/re-sort of the listing, never
    // on redraw, cursor blink or cycling between matches.
    fn rebuild(&mut self, entries: &[Entry], selected: usize) -> Option<usize> {
        self.hits.clear();
        if self.query.is_empty() {
            return None;
        }
        let needle = self.query.to_lowercase();
        self.hits.extend(
            entries
                .iter()
                .enumerate()
                .filter_map(|(i, entry)| entry.name.to_lowercase().contains(&needle).then_some(i)),
        );
        let next = self.hits.partition_point(|&i| i < selected);
        self.hits.get(next).or_else(|| self.hits.first()).copied()
    }

    pub(super) fn counter(&self, selected: usize) -> String {
        if self.query.is_empty() {
            String::new()
        } else if let Ok(i) = self.hits.binary_search(&selected) {
            format!("{}/{}", i + 1, self.hits.len())
        } else {
            "No match".into()
        }
    }

    fn restore(&self, app: &mut App) {
        let index = self
            .original
            .as_ref()
            .and_then(|id| app.entries.iter().position(|e| e.id == *id))
            .unwrap_or_else(|| self.original_index.min(app.entries.len().saturating_sub(1)));
        app.select_match(index);
        app.scroll_offset.set(self.original_scroll);
    }

    pub(super) fn key(mut self, app: &mut App, code: KeyCode, modifiers: KeyModifiers) {
        match code {
            KeyCode::Esc => {
                self.restore(app);
                return;
            }
            KeyCode::Enter => {
                if self.query.is_empty() || !self.hits.is_empty() {
                    return;
                }
            }
            KeyCode::Up | KeyCode::Down | KeyCode::Tab | KeyCode::BackTab => {
                if let Ok(i) = self.hits.binary_search(&app.selected) {
                    let n = self.hits.len();
                    let back = matches!(code, KeyCode::Up | KeyCode::BackTab)
                        || code == KeyCode::Tab && modifiers.contains(KeyModifiers::SHIFT);
                    let step = if back { n - 1 } else { 1 };
                    app.select_match(self.hits[(i + step) % n]);
                }
            }
            _ => {
                let len = self.query.len();
                if code == KeyCode::Char('u') && modifiers.contains(KeyModifiers::CONTROL) {
                    self.query.clear();
                    app.text_cursor = 0;
                } else {
                    handle_text_input(&mut self.query, &mut app.text_cursor, code, modifiers);
                }
                if len != self.query.len() {
                    if let Some(i) = self.rebuild(&app.entries, app.selected) {
                        app.select_match(i);
                    } else if self.query.is_empty() {
                        self.restore(app);
                    }
                }
            }
        }
        app.input = InputMode::Find(self);
    }
}

impl App {
    fn select_match(&mut self, index: usize) {
        if self.selected != index {
            self.selected = index;
            self.on_cursor_move();
        }
    }

    pub(super) fn refresh_find(&mut self) {
        if let InputMode::Find(find) = &mut self.input
            && let Some(i) = find.rebuild(&self.entries, self.selected)
        {
            self.select_match(i);
        }
    }
}
