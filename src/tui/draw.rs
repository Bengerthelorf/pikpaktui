use ratatui::Frame;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span, Text};
use ratatui::widgets::{
    Block, BorderType, Borders, Clear, List, ListItem, ListState, Paragraph, Wrap,
};

use crate::config::{BorderStyle, ColorScheme};
use crate::pikpak::{Entry, EntryKind};
use crate::theme;

use super::completion::PathInput;
use super::image_render::{ImageMode, center_image_rect};
use super::local_completion::LocalPathInput;
use super::widgets;
use super::{
    App, InputMode, LoginField, NORMAL_ACTIONS, PickerState, PreviewState, SPINNER_FRAMES,
    StatusKind, centered_rect, format_size, pad_to_width, text_input_view, truncate_name,
};

/// One Settings row: (label, description, current-value string).
type SettingItem = (String, String, String);
/// One Settings category: (name, rows).
type SettingsCategory = (&'static str, Vec<SettingItem>);

mod browser_panes;

/// tmux accounts for both cells of a VS16 emoji. Ratatui 0.30 may send
/// an extra blank for its second cell if the old row had content there.
/// Crossterm then advances one cell too far and leaves a ghost at the end
/// of the filename. Protect only that blank, for this frame.
pub(super) fn protect_tmux_emoji_cells(buffer: &mut ratatui::buffer::Buffer) {
    use unicode_width::UnicodeWidthStr;
    for row in buffer
        .content
        .chunks_mut(usize::from(buffer.area.width).max(1))
    {
        for i in 1..row.len() {
            let symbol = row[i - 1].symbol();
            if symbol.len() >= 4
                && symbol.contains('\u{fe0f}')
                && symbol.width() == 2
                && row[i].symbol() == " "
            {
                row[i].set_skip(true);
            }
        }
    }
}

impl App {
    fn text_input_display(&self, value: &str, max_width: usize) -> String {
        text_input_view(value, self.text_cursor, max_width, self.cursor_visible)
    }

    pub(super) fn set_mouse_list_rows(
        &self,
        area: Rect,
        first_row: u16,
        offset: usize,
        visible: usize,
    ) {
        self.mouse_list_area.set(area);
        self.mouse_list_first_row.set(first_row);
        self.mouse_list_offset.set(offset);
        self.mouse_list_visible.set(visible);
    }

    /// Returns `true` when a popup overlay is active that may cover the preview pane.
    /// Used to suppress terminal-image-protocol rendering so that iTerm2 / Kitty
    /// don't leave stale image data under the overlay.
    fn has_overlay(&self) -> bool {
        if matches!(self.input, InputMode::DownloadView)
            && self.download_view_mode == super::DownloadViewMode::Collapsed
        {
            return true;
        }
        !matches!(
            self.input,
            InputMode::Normal
                | InputMode::Login { .. }
                | InputMode::MovePicker { .. }
                | InputMode::CopyPicker { .. }
                | InputMode::DownloadView
        )
    }

    fn draw_trash_view(&self, f: &mut Frame, entries: &[Entry], selected: usize, expanded: bool) {
        let title = format!(" Trash ({}) ", entries.len());
        let (tr_bc, tr_tc) = if self.is_vibrant() {
            (Color::LightRed, Color::LightRed)
        } else {
            (Color::Cyan, Color::Red)
        };

        if expanded {
            let (list_area, help_bar_area) = self.layout_with_help_bar(f.area());

            if entries.is_empty() {
                let lines = vec![Line::from(""), widgets::empty_state_line("Trash is empty.")];
                let p = Paragraph::new(Text::from(lines)).block(
                    self.styled_block()
                        .title(title)
                        .title_style(Style::default().fg(tr_tc))
                        .border_style(Style::default().fg(tr_bc)),
                );
                f.render_widget(p, list_area);
            } else {
                let mut lines = vec![Line::from("")];
                let max_visible = list_area.height.saturating_sub(4) as usize;
                let scroll_offset = widgets::scroll_offset(selected, max_visible);
                self.set_mouse_list_rows(
                    list_area,
                    list_area.y.saturating_add(2),
                    scroll_offset,
                    entries.len().saturating_sub(scroll_offset).min(max_visible),
                );
                let name_max = list_area.width.saturating_sub(20) as usize;

                for (i, entry) in entries
                    .iter()
                    .enumerate()
                    .skip(scroll_offset)
                    .take(max_visible)
                {
                    let is_sel = i == selected;
                    let prefix = if is_sel { " \u{203a} " } else { "   " };
                    let cat = theme::categorize(entry);
                    let icon = theme::cli_icon(cat, self.config.nerd_font);
                    let icon_color = self.file_color(cat);
                    let size_str = if entry.kind == EntryKind::Folder {
                        "-".to_string()
                    } else {
                        format_size(entry.size)
                    };
                    let name_style = if is_sel {
                        Style::default()
                            .fg(Color::Cyan)
                            .add_modifier(Modifier::BOLD)
                    } else {
                        Style::default().fg(Color::Reset)
                    };
                    lines.push(Line::from(vec![
                        Span::styled(prefix, name_style),
                        Span::styled(format!("{} ", icon), Style::default().fg(icon_color)),
                        Span::styled(truncate_name(&entry.name, name_max), name_style),
                        Span::styled(
                            format!("  {:>9}", size_str),
                            Style::default().fg(Color::DarkGray),
                        ),
                    ]));
                }

                widgets::push_remaining_indicator(
                    &mut lines,
                    entries.len(),
                    scroll_offset,
                    max_visible,
                );

                let p = Paragraph::new(Text::from(lines)).block(
                    self.styled_block()
                        .title(title)
                        .title_style(Style::default().fg(tr_tc))
                        .border_style(Style::default().fg(tr_bc)),
                );
                f.render_widget(p, list_area);
            }

            if let Some(bar_area) = help_bar_area {
                let pairs = self.help_pairs();
                let mut spans = vec![Span::raw(" ")];
                spans.extend(Self::styled_help_spans_fit(
                    &pairs,
                    (bar_area.width as usize).saturating_sub(1),
                ));
                let bar = Paragraph::new(Line::from(spans));
                f.render_widget(bar, bar_area);
            }
        } else {
            let pct = widgets::dynamic_overlay_height(entries.len(), 15, f.area().height, 25, 75);
            let area = centered_rect(75, pct, f.area());
            clear_overlay_area(f, area);

            if entries.is_empty() {
                let mut lines = vec![Line::from(""), widgets::empty_state_line("Trash is empty.")];
                lines.push(Line::from(""));
                let hints = vec![("r", "refresh"), ("Esc", "close")];
                let mut hint_spans = vec![Span::raw("  ")];
                hint_spans.extend(Self::styled_help_spans(&hints));
                lines.push(Line::from(hint_spans));

                let p = Paragraph::new(Text::from(lines)).block(
                    self.styled_block()
                        .title(title)
                        .title_style(Style::default().fg(tr_tc))
                        .border_style(Style::default().fg(tr_bc)),
                );
                f.render_widget(p, area);
            } else {
                let mut lines = vec![Line::from("")];
                let max_visible = 15;
                let scroll_offset = widgets::scroll_offset(selected, max_visible);
                self.set_mouse_list_rows(
                    area,
                    area.y.saturating_add(2),
                    scroll_offset,
                    entries.len().saturating_sub(scroll_offset).min(max_visible),
                );

                for (i, entry) in entries
                    .iter()
                    .enumerate()
                    .skip(scroll_offset)
                    .take(max_visible)
                {
                    let is_sel = i == selected;
                    let prefix = if is_sel { " \u{203a} " } else { "   " };
                    let cat = theme::categorize(entry);
                    let icon = theme::cli_icon(cat, self.config.nerd_font);
                    let icon_color = self.file_color(cat);
                    let size_str = if entry.kind == EntryKind::Folder {
                        "-".to_string()
                    } else {
                        format_size(entry.size)
                    };
                    let name_style = if is_sel {
                        Style::default()
                            .fg(Color::Cyan)
                            .add_modifier(Modifier::BOLD)
                    } else {
                        Style::default().fg(Color::Reset)
                    };
                    lines.push(Line::from(vec![
                        Span::styled(prefix, name_style),
                        Span::styled(format!("{} ", icon), Style::default().fg(icon_color)),
                        Span::styled(truncate_name(&entry.name, 35), name_style),
                        Span::styled(
                            format!("  {:>9}", size_str),
                            Style::default().fg(Color::DarkGray),
                        ),
                    ]));
                }

                widgets::push_remaining_indicator(
                    &mut lines,
                    entries.len(),
                    scroll_offset,
                    max_visible,
                );

                lines.push(Line::from(""));
                let hints = vec![
                    ("j/k", "nav"),
                    ("Enter", "expand"),
                    ("Space", "info"),
                    ("u", "restore"),
                    ("x", "delete"),
                    ("r", "refresh"),
                    ("Esc", "close"),
                ];
                let mut hint_spans = vec![Span::raw("  ")];
                hint_spans.extend(Self::styled_help_spans(&hints));
                lines.push(Line::from(hint_spans));

                let p = Paragraph::new(Text::from(lines)).block(
                    self.styled_block()
                        .title(title)
                        .title_style(Style::default().fg(tr_tc))
                        .border_style(Style::default().fg(tr_bc)),
                );
                f.render_widget(p, area);
            }
        }
    }

    fn playback_overlay_area(&self, f: &mut Frame, height: u16, title: &str) -> Rect {
        let screen = f.area();
        let width = (screen.width * 7 / 10).max(48).min(screen.width);
        let height = height.min(screen.height);
        let area = Rect::new(
            screen.x + (screen.width - width) / 2,
            screen.y + (screen.height - height) / 2,
            width,
            height,
        );
        clear_overlay_area(f, area);
        let (bc, tc) = if self.is_vibrant() {
            (Color::LightGreen, Color::LightGreen)
        } else {
            (Color::Cyan, Color::Yellow)
        };
        let block = self.overlay_block(title, bc, tc);
        let inner = block.inner(area);
        f.render_widget(block, area);
        inner
    }

    fn draw_quality_rows(
        &self,
        f: &mut Frame,
        area: Rect,
        medias: &[super::PlayOption],
        cursor: usize,
        chosen: Option<usize>,
    ) {
        let visible = (area.height as usize).min(medias.len());
        let offset = cursor
            .saturating_add(1)
            .saturating_sub(visible)
            .min(medias.len().saturating_sub(visible));
        self.set_mouse_list_rows(area, area.y, offset, visible);
        let lines: Vec<_> = medias
            .iter()
            .enumerate()
            .skip(offset)
            .take(visible)
            .map(|(i, option)| {
                let style = if !option.available {
                    Style::default().fg(Color::DarkGray)
                } else if i == cursor {
                    Style::default()
                        .fg(Color::Cyan)
                        .add_modifier(Modifier::BOLD)
                } else {
                    Style::default().fg(Color::Reset)
                };
                let prefix = if i == cursor { " › " } else { "   " };
                let mark = if chosen == Some(i) { " ✓" } else { "" };
                let reason = option
                    .unavailable_reason
                    .map(|r| format!(" — {r}"))
                    .unwrap_or_default();
                Line::from(Span::styled(
                    format!("{prefix}{}{mark}{reason}", option.display_label()),
                    style,
                ))
            })
            .collect();
        f.render_widget(Paragraph::new(lines), area);
    }

    fn draw_confirm_play_overlay(&self, f: &mut Frame, dialog: &super::playback::PlaybackDialog) {
        let expanded = dialog.quality_cursor.is_some();
        let rows = if expanded {
            dialog.medias.len().min(8) as u16
        } else {
            0
        };
        let inner = self.playback_overlay_area(f, 10 + rows, "Play Video");
        if inner.height < 8 || inner.width < 16 {
            f.render_widget(Paragraph::new("Enlarge terminal to select quality"), inner);
            return;
        }
        let name = truncate_name(&dialog.name, inner.width.saturating_sub(10) as usize);
        f.render_widget(
            Paragraph::new(vec![
                Line::from(Span::styled(
                    format!("  Play \"{name}\"?"),
                    Style::default()
                        .fg(Color::Yellow)
                        .add_modifier(Modifier::BOLD),
                )),
                Line::from(""),
                Line::from(vec![
                    Span::styled("  Open with: ", Style::default().fg(Color::DarkGray)),
                    Span::styled(
                        self.config.player.as_deref().unwrap_or("not configured"),
                        Style::default().fg(Color::Green),
                    ),
                ]),
            ]),
            Rect::new(inner.x, inner.y, inner.width, 3),
        );
        let quality = Rect::new(inner.x + 2, inner.y + 4, inner.width.saturating_sub(4), 1);
        self.play_quality_area.set(quality);
        let label = dialog
            .option()
            .map(|o| o.display_label())
            .unwrap_or_else(|| "Unavailable".into());
        let arrow = if expanded { "▴" } else { "▾" };
        f.render_widget(
            Paragraph::new(Line::from(vec![
                Span::styled("Quality: ", Style::default().fg(Color::DarkGray)),
                Span::styled(
                    format!("[ {label} {arrow} ]"),
                    Style::default()
                        .fg(Color::Cyan)
                        .add_modifier(Modifier::BOLD),
                ),
            ])),
            quality,
        );
        if let Some(cursor) = dialog.quality_cursor {
            let list = Rect::new(
                inner.x + 2,
                quality.y + 1,
                inner.width.saturating_sub(4),
                inner.height.saturating_sub(8),
            );
            self.draw_quality_rows(f, list, &dialog.medias, cursor, Some(dialog.selected));
        }
        let note = dialog
            .option()
            .filter(|o| !o.available)
            .and_then(|o| o.unavailable_reason)
            .map(str::to_owned)
            .unwrap_or_else(|| dialog.preference_note(self.config.playback_quality));
        f.render_widget(
            Paragraph::new(Line::from(Span::styled(
                format!("  {note}"),
                Style::default().fg(Color::DarkGray),
            ))),
            Rect::new(inner.x, inner.y + inner.height - 2, inner.width, 1),
        );
        let hints = if expanded {
            Self::hint_line(&[("j/k", "quality"), ("Enter", "select"), ("Esc", "back")])
        } else {
            Self::hint_line(&[
                ("q/Space", "quality"),
                ("y/Enter", "play"),
                ("n/Esc", "cancel"),
            ])
        };
        f.render_widget(
            Paragraph::new(hints),
            Rect::new(inner.x, inner.y + inner.height - 1, inner.width, 1),
        );
    }

    fn draw_play_picker_overlay(
        &self,
        f: &mut Frame,
        name: &str,
        medias: &[super::PlayOption],
        selected: usize,
    ) {
        let inner = self.playback_overlay_area(f, 6 + medias.len().min(10) as u16, "Select Stream");
        if inner.height < 4 {
            return;
        }
        f.render_widget(
            Paragraph::new(Line::from(Span::styled(
                format!(
                    "  Play \"{}\"",
                    truncate_name(name, inner.width.saturating_sub(10) as usize)
                ),
                Style::default().fg(Color::Yellow),
            ))),
            Rect::new(inner.x, inner.y, inner.width, 1),
        );
        self.draw_quality_rows(
            f,
            Rect::new(
                inner.x,
                inner.y + 2,
                inner.width,
                inner.height.saturating_sub(4),
            ),
            medias,
            selected,
            None,
        );
        f.render_widget(
            Paragraph::new(Self::hint_line(&[
                ("j/k", "quality"),
                ("Enter", "play"),
                ("Esc", "cancel"),
            ])),
            Rect::new(inner.x, inner.y + inner.height - 1, inner.width, 1),
        );
    }

    fn draw_player_input_overlay(&self, f: &mut Frame, value: &str) {
        let area = self.prepare_overlay(f, 60, 20);
        let display = self.text_input_display(value, area.width.saturating_sub(7) as usize);
        let (bc, tc) = if self.is_vibrant() {
            (Color::LightYellow, Color::LightYellow)
        } else {
            (Color::Cyan, Color::Yellow)
        };
        f.render_widget(
            Paragraph::new(vec![
                Line::from(""),
                Line::from(Span::styled(
                    "  Enter player command (e.g. mpv, open -a IINA):",
                    Style::default().fg(Color::Cyan),
                )),
                Line::from(""),
                Line::from(vec![
                    Span::styled("  > ", Style::default().fg(Color::Cyan)),
                    Span::styled(display, Style::default().fg(Color::Yellow)),
                ]),
                Line::from(""),
                Self::hint_line(&[("Enter", "confirm"), ("Esc", "cancel")]),
            ])
            .block(self.overlay_block("Player Command", bc, tc)),
            area,
        );
    }

    /// The startup-cached image picker with the configured protocol override
    /// applied. `None` when no terminal protocol is available (callers fall back
    /// to half-block). Never reads stdin — that query happens once before the
    /// input loop, so rendering can't steal keypresses.
    pub(super) fn configured_image_picker(&self) -> Option<ratatui_image::picker::Picker> {
        use ratatui_image::picker::ProtocolType;
        self.image_picker.clone().map(|mut p| {
            match self.config.current_image_protocol() {
                crate::config::ImageProtocol::Auto => {
                    // iTerm2 is sometimes misdetected as Kitty.
                    if p.protocol_type() == ProtocolType::Kitty
                        && std::env::var("TERM_PROGRAM").is_ok_and(|t| t.contains("iTerm"))
                    {
                        p.set_protocol_type(ProtocolType::Iterm2);
                    }
                }
                crate::config::ImageProtocol::Kitty => p.set_protocol_type(ProtocolType::Kitty),
                crate::config::ImageProtocol::Iterm2 => p.set_protocol_type(ProtocolType::Iterm2),
                crate::config::ImageProtocol::Sixel => p.set_protocol_type(ProtocolType::Sixel),
            }
            p
        })
    }

    /// The Name/Size/Created/Modified/markers block shown for the selected
    /// entry, shared by the basic-info and thumbnail preview panes.
    fn entry_info_lines<'a>(&self, entry: &'a Entry, wrap_w: usize) -> Vec<Line<'a>> {
        let mut lines = wrap_labeled_field(
            "  Name:  ",
            &entry.name,
            Style::default().fg(Color::Cyan),
            Style::default().fg(Color::Reset),
            wrap_w,
        );
        if entry.kind == EntryKind::File {
            lines.push(Line::from(vec![
                Span::styled("  Size:  ", Style::default().fg(Color::Cyan)),
                Span::styled(format_size(entry.size), Style::default().fg(Color::Reset)),
            ]));
        }
        if !entry.created_time.is_empty() {
            lines.push(Line::from(vec![
                Span::styled("  Created: ", Style::default().fg(Color::Cyan)),
                Span::styled(&entry.created_time, Style::default().fg(Color::DarkGray)),
            ]));
        }
        if !entry.modified_time.is_empty() {
            lines.push(Line::from(vec![
                Span::styled("  Modified: ", Style::default().fg(Color::Cyan)),
                Span::styled(&entry.modified_time, Style::default().fg(Color::DarkGray)),
            ]));
        }
        let mut markers = Vec::new();
        if entry.starred {
            markers.push(Span::styled(
                "\u{2605} Starred",
                Style::default().fg(Color::Yellow),
            ));
        }
        if self.cart_ids.contains(&entry.id) {
            if !markers.is_empty() {
                markers.push(Span::raw("  "));
            }
            markers.push(Span::styled(
                "\u{2606} In cart",
                Style::default()
                    .fg(Color::Yellow)
                    .add_modifier(Modifier::DIM),
            ));
        }
        if !markers.is_empty() {
            let mut line = vec![Span::styled("  ", Style::default())];
            line.extend(markers);
            lines.push(Line::from(line));
        }
        lines
    }

    pub(super) fn draw(&self, f: &mut Frame) {
        self.image_render_cache.borrow_mut().begin_frame();
        self.play_quality_area.set(Rect::default());
        self.mouse_list_area.set(Rect::default());
        self.mouse_list_visible.set(0);
        match &self.input {
            InputMode::Login { .. } => self.draw_login_screen(f),
            InputMode::Archive(page) => page.draw(f),
            InputMode::IncomingShare(view) => view.draw(self, f),
            InputMode::MovePicker { .. } | InputMode::CopyPicker { .. } => self.draw_picker(f),
            InputMode::CartMovePicker { .. } | InputMode::CartCopyPicker { .. } => {
                self.draw_cart_picker(f)
            }
            InputMode::DownloadView => {
                if self.download_view_mode == super::DownloadViewMode::Collapsed {
                    self.draw_main(f);
                    self.draw_download_collapsed(f);
                } else {
                    self.draw_download_expanded(f);
                }
            }
            InputMode::TrashView {
                entries,
                selected,
                expanded: true,
            } => {
                if self.loading {
                    self.draw_trash_view(f, entries, *selected, true);
                    self.draw_info_loading_overlay(f);
                } else {
                    self.draw_trash_view(f, entries, *selected, true);
                }
            }
            InputMode::MySharesView {
                shares,
                selected,
                confirm_delete,
            } => {
                self.draw_my_shares_view(f, shares, *selected, confirm_delete.as_deref());
                if self.loading {
                    self.draw_info_loading_overlay(f);
                }
                if self.show_logs_overlay {
                    let log_area = Layout::default()
                        .direction(Direction::Horizontal)
                        .constraints([Constraint::Percentage(55), Constraint::Percentage(45)])
                        .split(f.area())[1];
                    self.draw_log_overlay(f, log_area);
                }
            }
            InputMode::InfoView {
                info,
                image,
                has_thumbnail,
                ..
            } if !self.trash_entries.is_empty() => {
                self.draw_trash_view(
                    f,
                    &self.trash_entries,
                    self.trash_selected,
                    self.trash_expanded,
                );
                self.draw_info_overlay(f, info, image.as_ref(), *has_thumbnail);
            }
            _ => self.draw_main(f),
        }
        self.image_render_cache.borrow_mut().finish_frame();
    }

    pub(super) fn styled_block(&self) -> Block<'static> {
        let block = Block::default().borders(Borders::ALL);
        match self.config.border_style {
            BorderStyle::Rounded => block.border_type(BorderType::Rounded),
            BorderStyle::Thick | BorderStyle::ThickRounded => block.border_type(BorderType::Thick),
            BorderStyle::Double => block.border_type(BorderType::Double),
        }
    }

    pub(super) fn is_vibrant(&self) -> bool {
        self.config.color_scheme == ColorScheme::Vibrant
    }

    fn themed_colors(&self, base: Color) -> (Color, Color) {
        if self.is_vibrant() {
            let v = vibrant(base);
            (v, v)
        } else {
            (base, base)
        }
    }

    /// Returns `(border, title)` colors for distinct base colors.
    /// In vibrant mode, each is mapped to its light variant.
    fn themed_colors_pair(&self, border: Color, title: Color) -> (Color, Color) {
        if self.is_vibrant() {
            (vibrant(border), vibrant(title))
        } else {
            (border, title)
        }
    }

    /// Split the area into a main content region and an optional help bar row.
    fn layout_with_help_bar(&self, area: Rect) -> (Rect, Option<Rect>) {
        if self.config.show_help_bar || matches!(self.input, InputMode::Find(_)) {
            let outer = Layout::default()
                .direction(Direction::Vertical)
                .constraints([Constraint::Min(1), Constraint::Length(1)])
                .split(area);
            (outer[0], Some(outer[1]))
        } else {
            (area, None)
        }
    }

    fn prepare_overlay(&self, f: &mut Frame, pct_x: u16, pct_y: u16) -> Rect {
        let area = centered_rect(pct_x, pct_y, f.area());
        clear_overlay_area(f, area);
        area
    }

    fn overlay_block(&self, title: &str, bc: Color, tc: Color) -> Block<'static> {
        self.styled_block()
            .title(Span::styled(
                format!(" {} ", title),
                Style::default().fg(tc),
            ))
            .border_style(Style::default().fg(bc))
    }

    fn hint_line(hints: &[(&str, &str)]) -> Line<'static> {
        let mut spans = vec![Span::raw("  ")];
        spans.extend(Self::styled_help_spans(hints));
        Line::from(spans)
    }

    fn file_color(&self, cat: theme::FileCategory) -> Color {
        self.config.get_color(cat)
    }

    /// Highlight style for selected items.
    fn highlight_style(&self) -> Style {
        if self.is_vibrant() {
            Style::default()
                .fg(Color::LightCyan)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD)
        }
    }

    fn draw_login_screen(&self, f: &mut Frame) {
        let bg = Block::default().style(Style::default().bg(Color::Reset));
        f.render_widget(bg, f.area());
        let area = centered_rect(50, 40, f.area());

        if let InputMode::Login {
            field,
            email,
            password,
            error,
            logging_in,
        } = &self.input
        {
            clear_overlay_area(f, area);
            let email_style = match field {
                LoginField::Email => Style::default().fg(Color::Yellow),
                LoginField::Password => Style::default().fg(Color::Reset),
            };
            let pass_style = match field {
                LoginField::Password => Style::default().fg(Color::Yellow),
                LoginField::Email => Style::default().fg(Color::Reset),
            };
            let masked: String = "*".repeat(password.chars().count());
            let input_width = area.width.saturating_sub(14) as usize;
            let email_display = if matches!(field, LoginField::Email) {
                self.text_input_display(email, input_width)
            } else {
                pad_to_width(email, input_width)
            };
            let masked_display = if matches!(field, LoginField::Password) {
                let mut byte_cursor = self.text_cursor.min(password.len());
                while !password.is_char_boundary(byte_cursor) {
                    byte_cursor = byte_cursor.saturating_sub(1);
                }
                let masked_cursor = password[..byte_cursor].chars().count();
                text_input_view(&masked, masked_cursor, input_width, self.cursor_visible)
            } else {
                pad_to_width(&masked, input_width)
            };

            let mut lines = vec![
                Line::from(""),
                Line::from(vec![
                    Span::styled("  Email:    ", email_style),
                    Span::styled(email_display, email_style),
                ]),
                Line::from(""),
                Line::from(vec![
                    Span::styled("  Password: ", pass_style),
                    Span::styled(masked_display, pass_style),
                ]),
                Line::from(""),
            ];
            if *logging_in {
                lines.push(Line::from(Span::styled(
                    "  Logging in...",
                    Style::default().fg(Color::Cyan),
                )));
            } else if let Some(err) = error {
                lines.push(Line::from(Span::styled(
                    format!("  {}", err),
                    Style::default().fg(Color::Red),
                )));
                lines.push(Line::from(""));
            }
            lines.push(Line::from(""));
            let login_hints = vec![("Tab", "switch"), ("Enter", "login"), ("Esc", "quit")];
            let mut hint_spans = vec![Span::raw("  ")];
            hint_spans.extend(Self::styled_help_spans(&login_hints));
            lines.push(Line::from(hint_spans));

            let (bc, tc) = self.themed_colors(Color::Cyan);
            let p = Paragraph::new(Text::from(lines))
                .block(
                    self.styled_block()
                        .title(" PikPak Login ")
                        .title_style(Style::default().fg(tc))
                        .border_style(Style::default().fg(bc)),
                )
                .wrap(Wrap { trim: false });
            f.render_widget(p, area);
        }
    }

    fn draw_main(&self, f: &mut Frame) {
        let (main_area, help_bar_area) = self.layout_with_help_bar(f.area());

        self.draw_browser_panes(f, main_area);

        if let Some(bar_area) = help_bar_area {
            self.draw_help_bar(f, bar_area);
        }
        if help_bar_area.is_none() || !matches!(self.input, InputMode::Normal | InputMode::Find(_))
        {
            self.draw_status_toast(f, main_area);
        }
        self.draw_overlay(f);

        if self.loading
            && (self
                .modal_request
                .as_ref()
                .is_some_and(|r| r.kind == super::AsyncRequestKind::MyShares)
                || matches!(&self.input, InputMode::ShareCreatedView { shares } if shares.is_empty() && self.share_creations_pending > 0))
        {
            self.draw_info_loading_overlay(f);
        }

        if self.show_help_sheet {
            self.draw_help_sheet(f);
        }
    }

    fn draw_help_bar(&self, f: &mut Frame, bar_area: Rect) {
        if let InputMode::Find(find) = &self.input {
            use unicode_width::UnicodeWidthStr;
            let width = bar_area.width as usize;
            let label = if width >= 28 { " Find  " } else { " " };
            let count = find.counter(self.selected);
            let tips = if width >= 70 {
                "   ↑↓ next   Enter keep   Esc cancel "
            } else if width >= 44 {
                "   ↑↓   ↵ keep   Esc "
            } else {
                " "
            };
            let budget = width.saturating_sub(label.width() + count.width() + tips.width() + 1);
            let query = self.text_input_display(&find.query, budget);
            let pad = " ".repeat(budget.saturating_sub(query.width()));
            let color = if count == "No match" {
                Color::Yellow
            } else {
                Color::Cyan
            };
            f.render_widget(
                Line::from(vec![
                    Span::styled(
                        label,
                        Style::default()
                            .fg(Color::Cyan)
                            .add_modifier(Modifier::BOLD),
                    ),
                    Span::raw(query),
                    Span::raw(" "),
                    Span::styled(count, Style::default().fg(color)),
                    Span::raw(pad),
                    Span::styled(tips, Style::default().fg(Color::DarkGray)),
                ]),
                bar_area,
            );
            return;
        }
        if matches!(self.input, InputMode::Normal)
            && let Some(status) = self.status_message.as_ref()
            && status.expires_at >= std::time::Instant::now()
        {
            let (label, color) = match status.kind {
                StatusKind::Info => ("✓", Color::Green),
                StatusKind::Warning => ("Notice", Color::Yellow),
                StatusKind::Error => ("Error", Color::Red),
            };
            let label = format!(" {label}  ");
            let budget = (bar_area.width as usize)
                .saturating_sub(unicode_width::UnicodeWidthStr::width(label.as_str()));
            f.render_widget(
                Line::from(vec![
                    Span::styled(
                        label,
                        Style::default().fg(color).add_modifier(Modifier::BOLD),
                    ),
                    Span::raw(truncate_name(&status.text, budget)),
                ]),
                bar_area,
            );
            return;
        }
        let pairs = self.help_pairs();
        let quota_info = match (self.quota_used, self.quota_limit) {
            (Some(used), Some(limit)) if limit > 0 => {
                let pct = (used as f64 / limit as f64).clamp(0.0, 1.0);
                let bar_color = if pct >= 0.9 {
                    Color::Red
                } else if pct >= 0.7 {
                    Color::Yellow
                } else {
                    Color::Cyan
                };
                use crate::config::QuotaBarStyle;
                match self.config.quota_bar_style {
                    QuotaBarStyle::Bar => {
                        const BAR_W: usize = 10;
                        let filled = (pct * BAR_W as f64).round() as usize;
                        let used_str = format_size(used);
                        let limit_str = format_size(limit);
                        let total_w =
                            (3 + used_str.len() + 3 + limit_str.len() + 2 + BAR_W + 1) as u16;
                        let spans: Vec<Span<'static>> = vec![
                            Span::styled(" │ ", Style::default().fg(Color::DarkGray)),
                            Span::styled(
                                used_str,
                                Style::default()
                                    .fg(Color::White)
                                    .add_modifier(Modifier::BOLD),
                            ),
                            Span::styled(" / ", Style::default().fg(Color::DarkGray)),
                            Span::styled(limit_str, Style::default().fg(Color::DarkGray)),
                            Span::styled("  ", Style::default()),
                            Span::styled("▪".repeat(filled), Style::default().fg(bar_color)),
                            Span::styled(
                                "▫".repeat(BAR_W - filled),
                                Style::default().fg(Color::DarkGray),
                            ),
                            Span::styled(" ", Style::default()),
                        ];
                        Some((spans, total_w))
                    }
                    QuotaBarStyle::Percent => {
                        let pct_str = format!("{:.0}%", pct * 100.0);
                        let used_str = format_size(used);
                        let limit_str = format_size(limit);
                        // " │ " + used + " / " + limit + " " + pct + " "
                        let total_w =
                            (3 + used_str.len() + 3 + limit_str.len() + 1 + pct_str.len() + 1)
                                as u16;
                        let spans: Vec<Span<'static>> = vec![
                            Span::styled(" │ ", Style::default().fg(Color::DarkGray)),
                            Span::styled(
                                used_str,
                                Style::default()
                                    .fg(Color::White)
                                    .add_modifier(Modifier::BOLD),
                            ),
                            Span::styled(" / ", Style::default().fg(Color::DarkGray)),
                            Span::styled(limit_str, Style::default().fg(Color::DarkGray)),
                            Span::styled(" ", Style::default()),
                            Span::styled(
                                pct_str,
                                Style::default().fg(bar_color).add_modifier(Modifier::BOLD),
                            ),
                            Span::styled(" ", Style::default()),
                        ];
                        Some((spans, total_w))
                    }
                }
            }
            (Some(used), None) => {
                let used_str = format_size(used);
                let total_w = (3 + used_str.len() + 6) as u16;
                let spans: Vec<Span<'static>> = vec![
                    Span::styled(" │ ", Style::default().fg(Color::DarkGray)),
                    Span::styled(
                        used_str,
                        Style::default()
                            .fg(Color::White)
                            .add_modifier(Modifier::BOLD),
                    ),
                    Span::styled(" used ", Style::default().fg(Color::DarkGray)),
                ];
                Some((spans, total_w))
            }
            _ => None,
        };

        let update_badge: Option<(Vec<Span<'static>>, u16)> =
            if self.config.update_check == crate::config::UpdateCheck::Notify {
                self.update_available.as_ref().map(|v| {
                    let text = format!(" ↑ v{} ", v);
                    let w = unicode_width::UnicodeWidthStr::width(text.as_str()) as u16 + 3;
                    let spans = vec![
                        Span::styled(" │ ", Style::default().fg(Color::DarkGray)),
                        Span::styled(
                            text,
                            Style::default()
                                .fg(Color::Yellow)
                                .add_modifier(Modifier::BOLD),
                        ),
                    ];
                    (spans, w)
                })
            } else {
                None
            };

        let mut right_spans: Vec<Span<'static>> = Vec::new();
        let mut right_w: u16 = 0;

        if let Some((badge_spans, badge_w)) = update_badge {
            right_spans.extend(badge_spans);
            right_w += badge_w;
        }
        // Keep a complete key hint before spending space on storage.
        // A clipped quota or a half-drawn progress bar is misleading.
        if let Some((quota_spans, quota_w)) = quota_info {
            if bar_area.width >= right_w + quota_w + 66 {
                right_spans.extend(quota_spans);
                right_w += quota_w;
            } else if bar_area.width >= right_w + 72
                && let (Some(used), Some(limit)) = (self.quota_used, self.quota_limit)
                && limit > 0
            {
                let percent = (used as f64 / limit as f64 * 100.).min(100.);
                let label = format!(" │ {percent:.0}% used ");
                right_w += unicode_width::UnicodeWidthStr::width(label.as_str()) as u16;
                right_spans.push(Span::styled(
                    label,
                    Style::default().fg(if percent >= 90. {
                        Color::Red
                    } else {
                        Color::Gray
                    }),
                ));
            }
        }
        if right_w + 20 > bar_area.width {
            right_spans.clear();
            right_w = 0;
        }
        let help_w = bar_area.width.saturating_sub(right_w);
        let mut left = vec![Span::raw(" ")];
        let compact = [
            ("h", "help"),
            ("q", "quit"),
            ("?", "actions"),
            ("/", "search"),
            ("↑↓", "move"),
        ];
        let hints = if matches!(self.input, InputMode::Normal) && help_w < 56 {
            &compact[..]
        } else {
            &pairs
        };
        left.extend(Self::styled_help_spans_fit(
            hints,
            help_w.saturating_sub(1) as usize,
        ));
        f.render_widget(
            Line::from(left),
            Rect {
                width: help_w,
                ..bar_area
            },
        );
        if right_w > 0 {
            f.render_widget(
                Line::from(right_spans),
                Rect {
                    x: bar_area.x + help_w,
                    width: right_w,
                    ..bar_area
                },
            );
        }
    }

    fn draw_status_toast(&self, f: &mut Frame, main_area: Rect) {
        let Some(status) = self
            .status_message
            .as_ref()
            .filter(|status| status.expires_at >= std::time::Instant::now())
        else {
            return;
        };
        if main_area.width < 16 || main_area.height < 4 {
            return;
        }

        let max_width = main_area.width.saturating_sub(4);
        let text_width =
            unicode_width::UnicodeWidthStr::width(status.text.as_str()).min(max_width as usize);
        let width = (text_width as u16 + 4).clamp(12, max_width);
        let x = main_area.x + (main_area.width.saturating_sub(width)) / 2;
        let y = main_area.y + main_area.height.saturating_sub(3);
        let area = Rect::new(x, y, width, 3);
        let (title, color) = match status.kind {
            StatusKind::Info => ("Status", Color::Green),
            StatusKind::Warning => ("Notice", Color::Yellow),
            StatusKind::Error => ("Error", Color::Red),
        };
        clear_overlay_area(f, area);
        let visible = pad_to_width(&status.text, width.saturating_sub(4) as usize);
        f.render_widget(
            Paragraph::new(Line::from(Span::styled(
                visible,
                Style::default().fg(color),
            )))
            .block(self.overlay_block(title, color, color)),
            area,
        );
    }

    fn thumbnail_preview_layout<'a>(
        &self,
        area: Rect,
        entry: Option<&'a Entry>,
    ) -> (Rect, Rect, Vec<Line<'a>>) {
        let panel_width = area.width.saturating_sub(2);
        let panel_height = area.height.saturating_sub(2);
        let info_lines = entry
            .map(|entry| self.entry_info_lines(entry, panel_width.max(1) as usize))
            .unwrap_or_default();
        let min_image_height = (panel_height / 2).max(4);
        let info_height =
            (info_lines.len() as u16).min(panel_height.saturating_sub(min_image_height));
        let chunks = Layout::vertical([
            Constraint::Length(panel_height.saturating_sub(info_height)),
            Constraint::Length(info_height),
        ])
        .split(Rect::new(
            area.x.saturating_add(1),
            area.y.saturating_add(1),
            panel_width,
            panel_height,
        ));
        (chunks[0], chunks[1], info_lines)
    }

    fn draw_entry_preview(
        &self,
        f: &mut Frame,
        area: Rect,
        entry: Option<&Entry>,
        state: &PreviewState,
        scroll_offset: usize,
    ) {
        if self.config.thumbnail_placeholders
            && self.config.thumbnail_mode != crate::config::ThumbnailMode::Off
            && matches!(
                state,
                PreviewState::Empty | PreviewState::Loading | PreviewState::FileBasicInfo
            )
            // A video without a thumbnail URL has no image request to retry.
            // Give its metadata the whole pane instead of showing a false error.
            && let Some(entry) = entry.filter(|entry| {
                super::browser::inline_thumbnail_url(entry).is_some()
                    || theme::categorize(entry) == theme::FileCategory::Image
            })
        {
            use super::thumbnail_placeholder::{ThumbnailPlaceholder, draw_thumbnail_placeholder};
            let placeholder = if matches!(state, PreviewState::Loading) {
                ThumbnailPlaceholder::Loading
            } else {
                self.thumbnail_placeholder_state(entry)
            };
            let (image_area, info_area, info_lines) =
                self.thumbnail_preview_layout(area, Some(entry));
            draw_thumbnail_placeholder(f, image_area, placeholder, self.spinner_idx);
            f.render_widget(Paragraph::new(Text::from(info_lines)), info_area);
            f.render_widget(
                self.styled_block()
                    .title(format!(
                        " {} ",
                        crate::display::fit_name(
                            &entry.name,
                            area.width.saturating_sub(4) as usize
                        )
                    ))
                    .title_style(Style::default().fg(Color::DarkGray))
                    .border_style(Style::default().fg(Color::DarkGray)),
                area,
            );
            return;
        }
        match state {
            PreviewState::Empty => {
                let hint = if self.config.lazy_preview {
                    "Select an item"
                } else {
                    "Press p to load preview"
                };
                let p = Paragraph::new(Text::from(vec![
                    Line::from(""),
                    Line::from(Span::styled(
                        format!("  {}", hint),
                        Style::default().fg(Color::DarkGray),
                    )),
                ]))
                .block(
                    self.styled_block()
                        .title(
                            entry
                                .map(|e| {
                                    format!(
                                        " {} ",
                                        crate::display::fit_name(
                                            &e.name,
                                            area.width.saturating_sub(4) as usize
                                        )
                                    )
                                })
                                .unwrap_or_else(|| " Preview ".into()),
                        )
                        .title_style(Style::default().fg(Color::DarkGray))
                        .border_style(Style::default().fg(Color::DarkGray)),
                );
                f.render_widget(p, area);
            }
            PreviewState::Loading => {
                let spinner = SPINNER_FRAMES[self.spinner_idx];
                let p = Paragraph::new(Text::from(vec![
                    Line::from(""),
                    Line::from(Span::styled(
                        format!("  {} Loading...", spinner),
                        Style::default().fg(Color::Cyan),
                    )),
                ]))
                .block(
                    self.styled_block()
                        .title(
                            entry
                                .map(|e| {
                                    format!(
                                        " {} ",
                                        crate::display::fit_name(
                                            &e.name,
                                            area.width.saturating_sub(4) as usize
                                        )
                                    )
                                })
                                .unwrap_or_else(|| " Preview ".into()),
                        )
                        .title_style(Style::default().fg(Color::DarkGray))
                        .border_style(Style::default().fg(Color::DarkGray)),
                );
                f.render_widget(p, area);
            }
            PreviewState::FolderListing(children) => {
                let visible_h = area.height.saturating_sub(2) as usize;
                let max_scroll = children.len().saturating_sub(visible_h.max(1));
                let scroll = scroll_offset.min(max_scroll);
                let items: Vec<ListItem> = children
                    .iter()
                    .skip(scroll)
                    .map(|e| {
                        let cat = theme::categorize(e);
                        let ico = theme::icon(cat, self.config.nerd_font);
                        let c = self.file_color(cat);
                        ListItem::new(Line::from(vec![
                            Span::styled(ico, Style::default().fg(c)),
                            Span::styled(" ", Style::default()),
                            Span::styled(&e.name, Style::default().fg(c)),
                        ]))
                    })
                    .collect();

                let title = if children.is_empty() {
                    " Preview (empty) ".to_string()
                } else {
                    format!(" Preview ({}) ", children.len())
                };

                let list = List::new(items).block(
                    self.styled_block()
                        .title(title)
                        .title_style(Style::default().fg(Color::DarkGray))
                        .border_style(Style::default().fg(Color::DarkGray)),
                );
                f.render_widget(list, area);
            }
            PreviewState::FileTextPreview {
                name,
                lines: highlighted,
                size,
                truncated,
            } => {
                let size = format_size(*size);
                let budget = (area.width as usize).saturating_sub(size.len() + 7);
                let title = if budget >= 8 {
                    format!(" {} ({size}) ", crate::display::fit_name(name, budget))
                } else {
                    format!(
                        " {} ",
                        crate::display::fit_name(name, area.width.saturating_sub(4) as usize)
                    )
                };

                let inner_height = area.height.saturating_sub(2) as usize;
                let max_lines = inner_height.saturating_sub(if *truncated { 1 } else { 0 });
                let max_scroll = highlighted.len().saturating_sub(max_lines.max(1));
                let scroll = scroll_offset.min(max_scroll);
                let mut lines: Vec<Line> = highlighted
                    .iter()
                    .skip(scroll)
                    .take(max_lines)
                    .cloned()
                    .collect();

                if *truncated {
                    lines.push(Line::from(Span::styled(
                        format!(
                            " ... truncated at {} ",
                            format_size(self.config.preview_max_size)
                        ),
                        Style::default().fg(Color::DarkGray),
                    )));
                }

                let p = Paragraph::new(Text::from(lines)).block(
                    self.styled_block()
                        .title(title)
                        .title_style(
                            Style::default()
                                .fg(Color::Cyan)
                                .add_modifier(Modifier::BOLD),
                        )
                        .border_style(Style::default().fg(Color::DarkGray)),
                );
                f.render_widget(p, area);
            }
            PreviewState::FileBasicInfo => {
                let wrap_w = area.width.saturating_sub(2) as usize;
                let mut lines = vec![Line::from("")];
                if let Some(entry) = entry {
                    lines.extend(self.entry_info_lines(entry, wrap_w));
                    lines.push(Line::from(""));
                    let focused = self
                        .current_entry()
                        .is_some_and(|selected| selected.id == entry.id);
                    let failed = self
                        .browser
                        .failed
                        .contains(&super::browser::LoadKey::File(entry.id.clone()))
                        || super::browser::inline_thumbnail_url(entry).is_some_and(|url| {
                            self.browser
                                .failed
                                .contains(&super::browser::LoadKey::InlineImage(url.to_owned()))
                        });
                    let hint = if failed && focused {
                        "  Preview unavailable; p to retry"
                    } else if failed {
                        "  Unavailable; click, then p to retry"
                    } else if !focused {
                        "  Click to focus; p to load"
                    } else if entry.kind == EntryKind::File
                        && crate::theme::is_text_previewable(entry)
                        && entry.size > self.config.preview_max_size
                    {
                        "  Press p to preview (large file)"
                    } else {
                        "  Press p to load"
                    };
                    lines.push(Line::from(Span::styled(
                        hint,
                        Style::default().fg(Color::DarkGray),
                    )));
                }

                let p = Paragraph::new(Text::from(lines)).block(
                    self.styled_block()
                        .title(
                            entry
                                .map(|e| {
                                    format!(
                                        " {} ",
                                        crate::display::fit_name(
                                            &e.name,
                                            area.width.saturating_sub(4) as usize
                                        )
                                    )
                                })
                                .unwrap_or_else(|| " Preview ".into()),
                        )
                        .title_style(Style::default().fg(Color::DarkGray))
                        .border_style(Style::default().fg(Color::DarkGray)),
                );
                f.render_widget(p, area);
            }
            PreviewState::ThumbnailImage { image } if !self.has_overlay() => {
                use crate::config::ThumbnailRenderMode;

                let (image_area, info_area, info_lines) =
                    self.thumbnail_preview_layout(area, entry);

                let picker = self.configured_image_picker();
                let render_mode = if self.config.thumbnail_mode
                    == crate::config::ThumbnailMode::Auto
                    && picker.as_ref().is_some_and(|picker| {
                        picker.protocol_type() != ratatui_image::picker::ProtocolType::Halfblocks
                    }) {
                    // A successfully detected/configured image protocol is
                    // stronger evidence than optional COLORTERM/TERM hints.
                    ThumbnailRenderMode::Auto
                } else {
                    self.config.thumbnail_mode.should_use_color()
                };

                let id = format!(
                    "preview:{}",
                    entry.map_or("manual-preview", |entry| entry.id.as_str())
                );
                match render_mode {
                    ThumbnailRenderMode::Auto => {
                        if let Some(picker) = picker.filter(|_| {
                            !(self.show_help_sheet
                                || (self.show_logs_overlay
                                    && image_area.intersects(self.logs_overlay_area.get())))
                        }) {
                            self.draw_prepared_image(
                                f,
                                center_image_rect(image, image_area),
                                &id,
                                image,
                                ImageMode::Native(picker),
                                2,
                            );
                        } else {
                            self.draw_prepared_image(
                                f,
                                image_area,
                                &id,
                                image,
                                ImageMode::Colored,
                                2,
                            );
                        }
                    }
                    ThumbnailRenderMode::ColoredHalf => {
                        self.draw_prepared_image(f, image_area, &id, image, ImageMode::Colored, 2)
                    }
                    ThumbnailRenderMode::Grayscale => {
                        self.draw_prepared_image(f, image_area, &id, image, ImageMode::Grayscale, 2)
                    }
                    ThumbnailRenderMode::Off => {}
                }

                let info_p = Paragraph::new(Text::from(info_lines));
                f.render_widget(info_p, info_area);

                let title = entry
                    .map(|e| {
                        format!(
                            " \u{1f5bc} {} ",
                            crate::display::fit_name(
                                &e.name,
                                area.width.saturating_sub(7) as usize
                            )
                        )
                    })
                    .unwrap_or_else(|| " Preview ".to_string());

                let border = self
                    .styled_block()
                    .title(title)
                    .title_style(
                        Style::default()
                            .fg(Color::Magenta)
                            .add_modifier(Modifier::BOLD),
                    )
                    .border_style(Style::default().fg(Color::DarkGray));
                f.render_widget(border, area);
            }
            // Overlay is active — suppress protocol-image to avoid artifacts in iTerm2
            PreviewState::ThumbnailImage { .. } => {
                let p = Paragraph::new(Text::from(vec![
                    Line::from(""),
                    Line::from(Span::styled(
                        "  [thumbnail hidden during overlay]",
                        Style::default().fg(Color::DarkGray),
                    )),
                ]))
                .block(
                    self.styled_block()
                        .title(
                            entry
                                .map(|e| {
                                    format!(
                                        " {} ",
                                        crate::display::fit_name(
                                            &e.name,
                                            area.width.saturating_sub(4) as usize
                                        )
                                    )
                                })
                                .unwrap_or_else(|| " Preview ".into()),
                        )
                        .title_style(Style::default().fg(Color::DarkGray))
                        .border_style(Style::default().fg(Color::DarkGray)),
                );
                f.render_widget(p, area);
            }
            PreviewState::FileDetailedInfo(info) => {
                let wrap_w = area.width.saturating_sub(2) as usize;
                let mut lines = vec![Line::from("")];
                lines.extend(wrap_labeled_field(
                    "  Name:  ",
                    &info.name,
                    Style::default().fg(Color::Cyan),
                    Style::default().fg(Color::Reset),
                    wrap_w,
                ));
                if let Some(size) = &info.size {
                    let size_n: u64 = size.parse().unwrap_or(0);
                    lines.push(Line::from(vec![
                        Span::styled("  Size:  ", Style::default().fg(Color::Cyan)),
                        Span::styled(
                            format!("{} ({})", format_size(size_n), size),
                            Style::default().fg(Color::Reset),
                        ),
                    ]));
                }
                if let Some(hash) = &info.hash {
                    lines.extend(wrap_labeled_field(
                        "  Hash:  ",
                        hash,
                        Style::default().fg(Color::Cyan),
                        Style::default().fg(Color::DarkGray),
                        wrap_w,
                    ));
                }
                if let Some(link) = &info.web_content_link {
                    lines.extend(wrap_labeled_field(
                        "  Link:  ",
                        link,
                        Style::default().fg(Color::Cyan),
                        Style::default().fg(Color::Blue),
                        wrap_w,
                    ));
                }

                let p = Paragraph::new(Text::from(lines)).block(
                    self.styled_block()
                        .title(format!(
                            " \u{2139} {} ",
                            crate::display::fit_name(
                                &info.name,
                                area.width.saturating_sub(6) as usize
                            )
                        ))
                        .title_style(
                            Style::default()
                                .fg(Color::Cyan)
                                .add_modifier(Modifier::BOLD),
                        )
                        .border_style(Style::default().fg(Color::DarkGray)),
                );
                f.render_widget(p, area);
            }
        }
    }

    fn draw_log_overlay(&self, f: &mut Frame, area: ratatui::layout::Rect) {
        self.logs_overlay_area.set(area);
        clear_overlay_area(f, area);
        let visible = area.height.saturating_sub(2) as usize;
        let content_width = area.width.saturating_sub(2).max(1) as usize;

        let all_lines = super::wrap_logs(self.logs.iter().map(|s| s.as_str()), content_width);
        let total_visual = all_lines.len();
        let max_scroll = total_visual.saturating_sub(visible);

        // None = auto-follow bottom, Some(y) = pinned at absolute offset
        let scroll_y = match self.logs_scroll {
            None => max_scroll,
            Some(y) => y.min(max_scroll),
        };

        let visible_lines: Vec<Line> = all_lines
            .into_iter()
            .skip(scroll_y)
            .take(visible)
            .map(Line::from)
            .collect();

        let (log_bc, log_tc) = if self.is_vibrant() {
            (Color::Magenta, Color::LightMagenta)
        } else {
            (Color::Cyan, Color::Green)
        };
        let title = if self.logs_scroll.is_some() {
            format!("Logs [{}/{}] (l to close)", self.logs.len(), total_visual)
        } else {
            format!("Logs [{}] (l to close)", self.logs.len())
        };
        f.render_widget(
            Paragraph::new(Text::from(visible_lines))
                .block(self.overlay_block(&title, log_bc, log_tc)),
            area,
        );
    }

    pub(super) fn help_pairs(&self) -> Vec<(&str, &str)> {
        match &self.input {
            InputMode::Normal => {
                vec![
                    ("↑↓", "move"),
                    ("↵", "open"),
                    ("←", "back"),
                    ("h", "help"),
                    ("q", "quit"),
                    ("/", "search"),
                    ("?", "actions"),
                    ("Ctrl+F", "find"),
                    ("0", "auto"),
                    (":", "goto"),
                    ("a", "cart"),
                    ("r", "refresh"),
                    (",", "settings"),
                    ("Ctrl+U/D", "half page"),
                ]
            }
            InputMode::MovePicker { .. } | InputMode::CopyPicker { .. } => vec![
                ("j/k", "nav"),
                ("Enter", "open"),
                ("Bksp", "back"),
                ("Space", "confirm"),
                ("h", "help"),
                ("Esc", "cancel"),
            ],
            InputMode::MoveInput { .. }
            | InputMode::CopyInput { .. }
            | InputMode::CartMoveInput { .. }
            | InputMode::CartCopyInput { .. } => vec![
                ("Tab", "complete"),
                ("Enter", "confirm"),
                ("Ctrl+B", "picker"),
                ("Esc", "cancel"),
            ],
            InputMode::Rename { .. } | InputMode::Mkdir { .. } => {
                vec![("Enter", "confirm"), ("Esc", "cancel")]
            }
            InputMode::Find(_) => vec![("↑↓", "next"), ("Enter", "keep"), ("Esc", "cancel")],
            InputMode::LibraryPending => vec![("Esc", "back")],
            InputMode::Library(page) => match page.source {
                super::library::Source::Links => {
                    vec![("Space", "select"), ("Enter", "submit"), ("Esc", "back")]
                }
                super::library::Source::Search(_) | super::library::Source::Starred => vec![
                    ("Enter", "locate"),
                    ("a", "cart"),
                    ("n", "more"),
                    ("Esc", "back"),
                ],
                _ => vec![("Enter", "locate"), ("n", "more"), ("Esc", "back")],
            },
            InputMode::SearchInput(_) => vec![
                ("↑/↓", "field"),
                ("Tab", "scope"),
                ("Ctrl+t", "type"),
                ("Enter", "search"),
                ("Esc", "cancel"),
            ],
            InputMode::GotoPath { .. } => {
                vec![("Enter", "go"), ("Esc", "cancel")]
            }
            InputMode::ConfirmQuit => {
                vec![("y", "quit"), ("n/Esc", "cancel")]
            }
            InputMode::ConfirmDelete => {
                vec![("y", "confirm"), ("p", "permanent"), ("n/Esc", "cancel")]
            }
            InputMode::ConfirmPermanentDelete { .. } => {
                vec![("Enter", "confirm"), ("Esc", "cancel")]
            }
            InputMode::CartView => vec![
                ("j/k", "nav"),
                ("x", "remove"),
                ("C", "clear all"),
                ("v", "verify GCID"),
                ("Enter", "download"),
                ("m", "move"),
                ("c", "copy"),
                ("t", "trash"),
                ("s", "share"),
                ("S", "quick share"),
                ("Esc", "close"),
            ],
            InputMode::CartMovePicker { .. } | InputMode::CartCopyPicker { .. } => vec![
                ("j/k", "nav"),
                ("Enter", "open folder"),
                ("Space", "confirm here"),
                ("/", "type path"),
                ("Backspace", "go up"),
                ("Esc", "cancel"),
            ],
            InputMode::ConfirmCartDelete => {
                vec![("y/Enter", "trash"), ("n/Esc", "cancel")]
            }
            InputMode::DownloadInput { .. } | InputMode::UploadInput { .. } => {
                vec![("Tab", "complete"), ("Enter", "confirm"), ("Esc", "cancel")]
            }
            InputMode::DownloadView => vec![
                ("j/k", "nav"),
                ("Enter", "expand"),
                ("p", "pause/resume"),
                ("P/R", "pause/resume all"),
                ("x", "cancel"),
                ("r", "retry"),
                ("Esc", "back"),
            ],
            InputMode::UploadView => vec![("x", "cancel upload"), ("Esc", "background")],
            InputMode::OfflineInput { .. } => vec![("Enter", "preview"), ("Esc", "cancel")],
            InputMode::OfflineTasksView { .. } => vec![
                ("Enter", "locate"),
                ("i", "details"),
                ("j/k", "nav"),
                ("r", "refresh"),
                ("R", "retry"),
                ("x", "delete"),
                ("Esc", "back"),
            ],
            InputMode::TrashView { expanded, .. } => {
                if *expanded {
                    vec![
                        ("j/k", "nav"),
                        ("Space", "info"),
                        ("u", "restore"),
                        ("x", "delete"),
                        ("r", "refresh"),
                        ("Enter", "collapse"),
                        ("Esc", "close"),
                    ]
                } else {
                    vec![
                        ("j/k", "nav"),
                        ("Enter", "expand"),
                        ("Space", "info"),
                        ("u", "restore"),
                        ("x", "delete"),
                        ("r", "refresh"),
                        ("Esc", "close"),
                    ]
                }
            }
            InputMode::InfoLoading => vec![("Esc", "cancel")],
            InputMode::InfoView { .. } | InputMode::InfoFolderView { .. } => {
                vec![("any key", "close")]
            }
            InputMode::TextPreviewView { .. } => {
                vec![("j/k", "scroll"), ("PgUp/PgDn", "page"), ("Esc/q", "close")]
            }
            InputMode::Settings { editing, .. } => {
                if *editing {
                    vec![
                        ("Left/Right", "change"),
                        ("Space", "toggle"),
                        ("Enter", "confirm"),
                        ("Esc", "cancel"),
                    ]
                } else {
                    vec![
                        ("j/k", "nav"),
                        ("Space/Enter", "edit"),
                        ("s", "save"),
                        ("Esc", "close"),
                    ]
                }
            }
            InputMode::ConfirmDiscardSettings { .. } => {
                vec![("y/Enter", "discard"), ("n/Esc", "keep editing")]
            }
            InputMode::ActionMenu { .. } => {
                vec![("j/k", "nav"), ("Enter", "run"), ("Esc/?", "close")]
            }
            InputMode::CustomColorSettings { editing_rgb, .. } => {
                if *editing_rgb {
                    vec![("0-9", "input"), ("Enter", "confirm"), ("Esc", "cancel")]
                } else {
                    vec![
                        ("j/k", "nav"),
                        ("r/g/b", "edit RGB"),
                        ("s", "save"),
                        ("Esc", "back"),
                    ]
                }
            }
            InputMode::ImageProtocolSettings { .. } => {
                vec![
                    ("j/k", "nav"),
                    ("Left/Right", "protocol"),
                    ("s", "save"),
                    ("Esc", "back"),
                ]
            }
            InputMode::ConfirmPlay { dialog } if dialog.quality_cursor.is_some() => {
                vec![("j/k", "quality"), ("Enter", "select"), ("Esc", "back")]
            }
            InputMode::ConfirmPlay { .. } => {
                vec![
                    ("q/Space", "quality"),
                    ("y/Enter", "play"),
                    ("n/Esc", "cancel"),
                ]
            }
            InputMode::PlayPicker { .. } => {
                vec![("j/k", "nav"), ("Enter", "play"), ("Esc", "cancel")]
            }
            InputMode::PlayerInput { .. } => {
                vec![("Enter", "confirm"), ("Esc", "cancel")]
            }
            InputMode::ShareEdit { .. } => vec![("Enter", "confirm"), ("Esc", "cancel")],
            InputMode::SharePage { page, .. } => {
                use super::share_views::SharePage;
                match page {
                    SharePage::Following => vec![
                        ("Enter", "updates"),
                        ("o", "browse"),
                        ("a/d", "follow/unfollow"),
                        ("r", "refresh"),
                        ("Esc", "back"),
                    ],
                    SharePage::Updates(_) => vec![
                        ("Enter", "show files"),
                        ("o", "browse share"),
                        ("r", "refresh"),
                        ("Esc", "back"),
                    ],
                    SharePage::Files(..) => vec![
                        ("Space", "select"),
                        ("s", "save selected"),
                        ("y", "copy ID"),
                        ("Esc", "back"),
                    ],
                    SharePage::CodeInfo(_) => {
                        vec![("a/e/d", "add/edit/remove"), ("y", "copy"), ("Esc", "back")]
                    }
                    SharePage::Codes(_) => {
                        vec![("Enter", "browse"), ("y", "copy URL"), ("Esc", "back")]
                    }
                    _ => vec![("j/k", "navigate"), ("y", "copy"), ("Esc", "back")],
                }
            }
            InputMode::SharePrompt { .. } => {
                vec![
                    ("g", "group/separate"),
                    ("0-9", "expiry days"),
                    ("i", "status"),
                    ("p", "public share"),
                    ("P", "with password"),
                    ("Esc", "cancel"),
                ]
            }
            InputMode::ShareCreatedView { .. } => {
                vec![
                    ("y", "copy URL"),
                    ("Esc", "close top"),
                    ("Ctrl+Esc", "close all"),
                ]
            }
            InputMode::MySharesView { confirm_delete, .. } => {
                if confirm_delete.is_some() {
                    vec![("y/Enter", "confirm delete"), ("n/Esc", "cancel")]
                } else {
                    vec![
                        ("j/k", "nav"),
                        ("y", "copy URL"),
                        ("Y", "format link"),
                        ("e/p", "expiry/password"),
                        ("b", "allow follows"),
                        ("c/C", "resolve/show code"),
                        ("f/v", "following/updates"),
                        ("d", "delete"),
                        ("r", "refresh"),
                        ("Esc", "back"),
                    ]
                }
            }
            _ => vec![],
        }
    }

    /// Like `styled_help_spans`, but only whole "key desc" units that fit in
    /// `max_width` cells — the bar otherwise clips mid-word ("r refr│").
    pub(super) fn styled_help_spans_fit(
        pairs: &[(&str, &str)],
        max_width: usize,
    ) -> Vec<Span<'static>> {
        use unicode_width::UnicodeWidthStr;
        let mut used = 0;
        let mut fitting = 0;
        for (i, (key, desc)) in pairs.iter().enumerate() {
            let sep = if i > 0 { 3 } else { 0 }; // " • "
            let unit = sep + UnicodeWidthStr::width(*key) + 1 + UnicodeWidthStr::width(*desc);
            if used + unit > max_width {
                break;
            }
            used += unit;
            fitting = i + 1;
        }
        Self::styled_help_spans(&pairs[..fitting])
    }

    pub(super) fn styled_help_spans(pairs: &[(&str, &str)]) -> Vec<Span<'static>> {
        let key_style = Style::default()
            .fg(Color::White)
            .add_modifier(Modifier::BOLD);
        let desc_style = Style::default().fg(Color::DarkGray);
        let sep_style = Style::default().fg(Color::DarkGray);

        let mut spans = Vec::new();
        for (i, (key, desc)) in pairs.iter().enumerate() {
            if i > 0 {
                spans.push(Span::styled(" • ", sep_style));
            }
            spans.push(Span::styled(key.to_string(), key_style));
            spans.push(Span::styled(format!(" {}", desc), desc_style));
        }
        spans
    }

    fn draw_overlay(&self, f: &mut Frame) {
        let cur = if self.cursor_visible { "\u{2588}" } else { " " };

        match &self.input {
            InputMode::Normal
            | InputMode::Find(_)
            | InputMode::Login { .. }
            | InputMode::MovePicker { .. }
            | InputMode::CopyPicker { .. }
            | InputMode::CartMovePicker { .. }
            | InputMode::CartCopyPicker { .. }
            | InputMode::DownloadView
            | InputMode::IncomingShare(_)
            | InputMode::Archive(_)
            | InputMode::MySharesView { .. } => {}

            InputMode::MoveInput { input, .. } => {
                self.draw_path_input_overlay(f, "Move", "Move to path", input, cur);
            }
            InputMode::CopyInput { input, .. } => {
                self.draw_path_input_overlay(f, "Copy", "Copy to path", input, cur);
            }
            InputMode::CartMoveInput { input } => {
                self.draw_path_input_overlay(
                    f,
                    "Move Cart",
                    "Move all cart items to path",
                    input,
                    cur,
                );
            }
            InputMode::CartCopyInput { input } => {
                self.draw_path_input_overlay(
                    f,
                    "Copy Cart",
                    "Copy all cart items to path",
                    input,
                    cur,
                );
            }
            InputMode::ActionMenu { selected } => {
                self.draw_action_menu(f, *selected);
            }
            InputMode::Rename { value } => {
                self.draw_rename_overlay(f, value, cur);
            }
            InputMode::Mkdir { value } => {
                self.draw_mkdir_overlay(f, value, cur);
            }
            InputMode::LibraryPending => {
                let area = self.prepare_overlay(f, 70, 20);
                f.render_widget(
                    Paragraph::new(self.loading_label.as_deref().unwrap_or("Loading…"))
                        .block(self.styled_block()),
                    area,
                );
            }
            InputMode::Library(page) => {
                let area = self.prepare_overlay(f, 86, 70);
                let count = area.height.saturating_sub(2) as usize;
                let offset = (page.selected + 1).saturating_sub(count);
                let mut lines: Vec<_> = page
                    .rows
                    .iter()
                    .enumerate()
                    .skip(offset)
                    .take(count)
                    .map(|(i, r)| {
                        let marker = if matches!(page.source, super::library::Source::Links) {
                            if r.checked { "[x] " } else { "[ ] " }
                        } else if page.in_cart(i, &self.cart_ids) {
                            "+ "
                        } else {
                            ""
                        };
                        let line = Line::from(format!(" {marker}{}", r.label));
                        if i == page.selected {
                            line.style(Style::default().add_modifier(Modifier::REVERSED))
                        } else {
                            line
                        }
                    })
                    .collect();
                if lines.is_empty() {
                    lines.push(Line::from(" No items"));
                }
                let more = if page.next.is_some() {
                    " · n for more"
                } else {
                    ""
                };
                let title = format!("{} · {}{}", page.source.title(), page.rows.len(), more);
                f.render_widget(
                    Paragraph::new(lines).block(self.styled_block().title(title)),
                    area,
                );
            }
            InputMode::SearchInput(form) => {
                let area = self.prepare_overlay(f, 72, 35);
                let scope = if form.scoped {
                    self.current_path_display()
                } else {
                    "Entire drive".into()
                };
                let kind = match form.kind {
                    Some(EntryKind::File) => "Files",
                    Some(EntryKind::Folder) => "Folders",
                    None => "All",
                };
                let mut lines = Vec::new();
                for (i, (label, value)) in [
                    ("Name", &form.name),
                    ("Minimum bytes", &form.min_size),
                    ("Maximum bytes", &form.max_size),
                ]
                .into_iter()
                .enumerate()
                {
                    let text = if i == form.field {
                        self.text_input_display(value, area.width.saturating_sub(20) as usize)
                    } else {
                        value.clone()
                    };
                    lines.push(Line::from(format!(
                        " {} {label}: {text}",
                        if i == form.field { ">" } else { " " }
                    )));
                }
                lines.push(Line::from(format!("   Scope: {scope} (Tab)")));
                lines.push(Line::from(format!("   Type: {kind} (Ctrl+t)")));
                f.render_widget(
                    Paragraph::new(lines).block(self.styled_block().title("Search filenames")),
                    area,
                );
            }
            InputMode::GotoPath { query } => {
                self.draw_goto_overlay(f, query, cur);
            }
            InputMode::UploadView => self.draw_upload_progress_overlay(f),
            InputMode::ConfirmQuit => {
                self.draw_confirm_quit_overlay(f);
            }
            InputMode::ConfirmDelete => {
                self.draw_confirm_delete_overlay(f);
            }
            InputMode::ConfirmPermanentDelete { value } => {
                self.draw_confirm_permanent_delete_overlay(f, value, cur);
            }
            InputMode::CartView => {
                self.draw_cart_overlay(f);
            }
            InputMode::ConfirmCartDelete => {
                self.draw_confirm_cart_delete_overlay(f);
            }
            InputMode::DownloadInput { input } => {
                self.draw_download_input_overlay(f, input, cur);
            }
            InputMode::UploadInput { input } => {
                self.draw_upload_input_overlay(f, input, cur);
            }
            InputMode::OfflineInput { value } => {
                self.draw_offline_input_overlay(f, value, cur);
            }
            InputMode::OfflineTasksView { tasks, selected } => {
                self.draw_offline_tasks_overlay(f, tasks, *selected);
            }
            InputMode::TrashView {
                entries,
                selected,
                expanded,
            } => {
                if self.loading {
                    self.draw_info_loading_overlay(f);
                } else {
                    self.draw_trash_view(f, entries, *selected, *expanded);
                }
            }
            InputMode::InfoLoading => {
                self.draw_info_loading_overlay(f);
            }
            InputMode::InfoView {
                info,
                image,
                has_thumbnail,
                ..
            } => {
                self.draw_info_overlay(f, info, image.as_ref(), *has_thumbnail);
            }
            InputMode::InfoFolderView { name, entries } => {
                self.draw_info_folder_overlay(f, name, entries);
            }
            InputMode::TextPreviewView {
                name,
                lines,
                truncated,
                scroll,
            } => {
                self.draw_text_preview_overlay(f, name, lines, *truncated, *scroll);
            }
            InputMode::Settings {
                selected,
                editing,
                draft,
                modified,
            } => {
                self.draw_settings_overlay(f, *selected, *editing, draft, *modified);
            }
            InputMode::ConfirmDiscardSettings { selected, draft } => {
                self.draw_settings_overlay(f, *selected, false, draft, true);
                self.draw_discard_settings_overlay(f);
            }
            InputMode::CustomColorSettings {
                selected,
                draft,
                modified,
                editing_rgb,
                rgb_input,
                rgb_component,
            } => {
                self.draw_custom_color_overlay(
                    f,
                    *selected,
                    draft,
                    *modified,
                    *editing_rgb,
                    rgb_input,
                    *rgb_component,
                );
            }
            InputMode::ImageProtocolSettings {
                selected,
                draft,
                modified,
                current_terminal,
                terminals,
            } => {
                self.draw_image_protocol_overlay(
                    f,
                    *selected,
                    draft,
                    *modified,
                    current_terminal,
                    terminals,
                );
            }
            InputMode::ConfirmPlay { dialog } => {
                self.draw_confirm_play_overlay(f, dialog);
            }
            InputMode::PlayPicker {
                name,
                medias,
                selected,
                ..
            } => {
                self.draw_play_picker_overlay(f, name, medias, *selected);
            }
            InputMode::PlayerInput { value, .. } => {
                self.draw_player_input_overlay(f, value);
            }
            InputMode::ShareEdit { field, value } => {
                let area = self.prepare_overlay(f, 84, 35);
                let display = if matches!(
                    field,
                    super::share_views::ShareField::Password(_)
                        | super::share_views::ShareField::Save {
                            destination: Some(_),
                            ..
                        }
                ) {
                    let hidden = "*".repeat(value.chars().count());
                    let cursor = value
                        .get(..self.text_cursor.min(value.len()))
                        .unwrap_or(value)
                        .chars()
                        .count();
                    text_input_view(
                        &hidden,
                        cursor,
                        area.width.saturating_sub(5) as usize,
                        self.cursor_visible,
                    )
                } else {
                    self.text_input_display(value, area.width.saturating_sub(5) as usize)
                };
                let lines = vec![
                    Line::from(field.title()),
                    Line::from(display),
                    Self::hint_line(&[("Enter", "confirm"), ("Esc", "cancel")]),
                ];
                f.render_widget(
                    Paragraph::new(lines)
                        .wrap(Wrap { trim: false })
                        .block(self.overlay_block("Share", Color::Cyan, Color::LightBlue)),
                    area,
                );
            }
            InputMode::SharePage {
                page,
                rows,
                selected,
                marked,
            } => {
                let area = self.prepare_overlay(f, 88, 70);
                let list_height = area.height.saturating_sub(3) as usize;
                let mut lines = vec![];
                if rows.is_empty() {
                    lines.push(Line::from(if self.loading {
                        "Loading..."
                    } else {
                        "No entries"
                    }));
                }
                let start = selected.saturating_add(1).saturating_sub(list_height);
                for (i, row) in rows.iter().enumerate().skip(start).take(list_height) {
                    let mark = if marked.contains(&i) { "[x] " } else { "" };
                    let text = format!(
                        "{}{}{}",
                        if i == *selected { "› " } else { "  " },
                        mark,
                        page.label(row)
                    );
                    let style = if i == *selected {
                        Style::default().fg(Color::Cyan)
                    } else {
                        Style::default()
                    };
                    lines.push(Line::styled(text, style));
                }
                f.render_widget(
                    Paragraph::new(lines).block(self.overlay_block(
                        page.title(),
                        Color::Cyan,
                        Color::LightBlue,
                    )),
                    area,
                );
            }
            InputMode::SharePrompt { grouped, days } => {
                self.draw_cart_overlay(f);
                self.draw_share_prompt_overlay(f, *grouped, days);
            }
            InputMode::ShareCreatedView { shares } => {
                self.draw_cart_overlay(f);
                self.draw_share_created_view(f, shares);
            }
        }
    }

    fn draw_rename_overlay(&self, f: &mut Frame, value: &str, _cur: &str) {
        let area = self.prepare_overlay(f, 60, 20);
        let display = self.text_input_display(value, area.width.saturating_sub(14) as usize);
        let (bc, tc) = if self.is_vibrant() {
            (Color::LightYellow, Color::LightYellow)
        } else {
            (Color::Cyan, Color::Yellow)
        };
        f.render_widget(
            Paragraph::new(vec![
                Line::from(""),
                Line::from(vec![
                    Span::styled("  New name: ", Style::default().fg(Color::Cyan)),
                    Span::styled(display, Style::default().fg(Color::Yellow)),
                ]),
                Line::from(""),
                Self::hint_line(&[("Enter", "confirm"), ("Esc", "cancel")]),
            ])
            .block(self.overlay_block("Rename", bc, tc)),
            area,
        );
    }

    fn draw_discard_settings_overlay(&self, f: &mut Frame) {
        let area = self.prepare_overlay(f, 52, 22);
        let (bc, tc) = self.themed_colors_pair(Color::Red, Color::Yellow);
        f.render_widget(
            Paragraph::new(vec![
                Line::from(""),
                Line::from(Span::styled(
                    "  Discard unsaved settings?",
                    Style::default().fg(Color::Yellow),
                )),
                Line::from(""),
                Self::hint_line(&[("y/Enter", "discard"), ("n/Esc", "keep editing")]),
            ])
            .block(self.overlay_block("Unsaved Settings", bc, tc)),
            area,
        );
    }

    fn draw_mkdir_overlay(&self, f: &mut Frame, value: &str, _cur: &str) {
        let area = self.prepare_overlay(f, 60, 20);
        let display = self.text_input_display(value, area.width.saturating_sub(17) as usize);
        let (bc, tc) = if self.is_vibrant() {
            (Color::LightYellow, Color::LightYellow)
        } else {
            (Color::Cyan, Color::Yellow)
        };
        f.render_widget(
            Paragraph::new(vec![
                Line::from(""),
                Line::from(vec![
                    Span::styled("  Folder name: ", Style::default().fg(Color::Cyan)),
                    Span::styled(display, Style::default().fg(Color::Yellow)),
                ]),
                Line::from(""),
                Self::hint_line(&[("Enter", "confirm"), ("Esc", "cancel")]),
            ])
            .block(self.overlay_block("New Folder", bc, tc)),
            area,
        );
    }

    fn draw_goto_overlay(&self, f: &mut Frame, query: &str, _cur: &str) {
        let area = self.prepare_overlay(f, 70, 20);
        let display = self.text_input_display(query, area.width.saturating_sub(10) as usize);
        let (bc, tc) = self.themed_colors(Color::Cyan);
        f.render_widget(
            Paragraph::new(vec![
                Line::from(""),
                Line::from(vec![
                    Span::styled("  Path: ", Style::default().fg(Color::Cyan)),
                    Span::styled(display, Style::default().fg(Color::Yellow)),
                ]),
                Line::from(Span::styled(
                    "  e.g. /My Files/Movies",
                    Style::default().fg(Color::DarkGray),
                )),
                Line::from(""),
                Self::hint_line(&[("Enter", "go"), ("Esc", "cancel")]),
            ])
            .block(self.overlay_block("Go to Path", bc, tc)),
            area,
        );
    }

    /// Draw a simple confirmation overlay with title, body lines, and base color.
    fn draw_simple_confirm(
        &self,
        f: &mut Frame,
        title: &str,
        body: Vec<Line<'_>>,
        base_color: Color,
    ) {
        let width = (f.area().width as usize * 60 / 100)
            .saturating_sub(2)
            .max(1);
        let rows: usize = body
            .iter()
            .map(|line| line.width().div_ceil(width).max(1))
            .sum();
        let height = ((rows + 2) * 100)
            .div_ceil(f.area().height.max(1) as usize)
            .clamp(20, 95) as u16;
        let area = self.prepare_overlay(f, 60, height);
        let (bc, tc) = self.themed_colors(base_color);
        f.render_widget(
            Paragraph::new(body)
                .wrap(Wrap { trim: true })
                .block(self.overlay_block(title, bc, tc)),
            area,
        );
    }

    fn draw_upload_progress_overlay(&self, f: &mut Frame) {
        let height = 1000u16.div_ceil(f.area().height.max(1)).clamp(30, 95);
        let area = self.prepare_overlay(f, 85, height);
        let Some(control) = &self.active_upload else {
            return;
        };
        let progress = control.snapshot();
        let width = area.width.saturating_sub(4) as usize;
        let phase = if control.is_cancelled() {
            "Stopping after current step…"
        } else if progress.stage.is_empty() {
            "Starting upload…"
        } else {
            &progress.stage
        };
        let lines = vec![
            Line::from(""),
            Line::from(truncate_name(&progress.name, width)),
            Line::from(truncate_name(phase, width)),
            Line::from(format!(
                "  {} / {}",
                format_size(progress.bytes),
                format_size(progress.total)
            )),
            Line::from(format!(
                "  {} complete · {} failed",
                progress.completed, progress.failed
            )),
            Line::from(""),
            Self::hint_line(&[("x", "cancel"), ("Esc", "background")]),
        ];
        f.render_widget(
            Paragraph::new(lines).block(self.overlay_block("Upload", Color::Yellow, Color::Yellow)),
            area,
        );
    }

    fn draw_confirm_quit_overlay(&self, f: &mut Frame) {
        let active = self
            .download_state
            .tasks
            .iter()
            .filter(|t| {
                matches!(
                    t.status,
                    super::download::TaskStatus::Downloading | super::download::TaskStatus::Pending
                )
            })
            .count()
            .max(self.download_state.active_ids.len());
        self.draw_simple_confirm(
            f,
            "Confirm Quit",
            vec![
                Line::from(""),
                Line::from(vec![
                    Span::styled("  ", Style::default()),
                    Span::styled(
                        format!(
                            "{} download(s), {} upload(s), {} operation(s) active.",
                            active,
                            usize::from(self.active_upload.is_some()),
                            self.file_mutations_pending
                                + self
                                    .background_writes
                                    .load(std::sync::atomic::Ordering::Relaxed)
                        ),
                        Style::default()
                            .fg(Color::Yellow)
                            .add_modifier(Modifier::BOLD),
                    ),
                ]),
                Line::from(Span::styled(
                    "  Quit anyway?",
                    Style::default().fg(Color::Yellow),
                )),
                Line::from(""),
                Self::hint_line(&[("y", "quit"), ("n/Esc", "cancel")]),
            ],
            Color::Yellow,
        );
    }

    fn draw_confirm_delete_overlay(&self, f: &mut Frame) {
        let name = self
            .current_entry()
            .map(|e| e.name.as_str())
            .unwrap_or("<none>");
        self.draw_simple_confirm(
            f,
            "Confirm Remove",
            vec![
                Line::from(""),
                Line::from(vec![
                    Span::styled("  Delete ", Style::default().fg(Color::Red)),
                    Span::styled(
                        format!("`{}`", name),
                        Style::default()
                            .fg(Color::Yellow)
                            .add_modifier(Modifier::BOLD),
                    ),
                    Span::styled(" to trash?", Style::default().fg(Color::Red)),
                ]),
                Line::from(""),
                Self::hint_line(&[("y", "trash"), ("p", "permanent"), ("n/Esc", "cancel")]),
            ],
            Color::Red,
        );
    }

    fn draw_confirm_permanent_delete_overlay(&self, f: &mut Frame, value: &str, _cur: &str) {
        let area = self.prepare_overlay(f, 60, 55);
        let display = self.text_input_display(value, area.width.saturating_sub(29) as usize);
        let name = self
            .current_entry()
            .map(|e| e.name.as_str())
            .unwrap_or("<none>");
        let warn_lines = warn_triangle_lines();
        let mut lines = vec![Line::from("")];
        lines.extend(warn_lines);
        lines.push(Line::from(""));
        lines.push(Line::from(vec![
            Span::styled(
                "      PERMANENTLY DELETE ",
                Style::default().fg(Color::Red).add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                format!("`{}`", name),
                Style::default()
                    .fg(Color::Yellow)
                    .add_modifier(Modifier::BOLD),
            ),
        ]));
        lines.push(Line::from(Span::styled(
            "        This cannot be undone!",
            Style::default().fg(Color::Red),
        )));
        lines.push(Line::from(""));
        lines.push(Line::from(vec![
            Span::styled(
                "  Type 'yes' to confirm: ",
                Style::default().fg(Color::Reset),
            ),
            Span::styled(display, Style::default().fg(Color::Yellow)),
        ]));
        lines.push(Line::from(""));
        lines.push(Self::hint_line(&[("Enter", "confirm"), ("Esc", "cancel")]));
        f.render_widget(
            Paragraph::new(lines).block(
                self.styled_block()
                    .title(Span::styled(
                        " \u{26a0} Permanent Delete ",
                        Style::default().fg(Color::Red),
                    ))
                    .border_style(Style::default().fg(Color::Red)),
            ),
            area,
        );
    }

    fn draw_confirm_cart_delete_overlay(&self, f: &mut Frame) {
        let count = self.cart.len();
        self.draw_simple_confirm(
            f,
            "Confirm Trash Cart",
            vec![
                Line::from(""),
                Line::from(vec![
                    Span::styled("  Trash ", Style::default().fg(Color::Red)),
                    Span::styled(
                        format!("{} item(s)", count),
                        Style::default()
                            .fg(Color::Yellow)
                            .add_modifier(Modifier::BOLD),
                    ),
                    Span::styled(" from cart?", Style::default().fg(Color::Red)),
                ]),
                Line::from(""),
                Self::hint_line(&[("y/Enter", "trash"), ("n/Esc", "cancel")]),
            ],
            Color::Red,
        );
    }

    fn draw_path_input_overlay(
        &self,
        f: &mut Frame,
        title: &str,
        label: &str,
        input: &PathInput,
        _cur: &str,
    ) {
        let candidate_lines = input.candidates.len().min(8);
        let base_height = 6; // padding + input line + help line
        let total_lines = base_height
            + if candidate_lines > 0 {
                candidate_lines + 1
            } else {
                0
            };
        let pct = ((total_lines as u16 * 100) / f.area().height.max(1)).clamp(20, 60);
        let area = centered_rect(70, pct, f.area());
        clear_overlay_area(f, area);
        let label_width = unicode_width::UnicodeWidthStr::width(format!("  {}: ", label).as_str());
        let display = self.text_input_display(
            &input.value,
            (area.width as usize).saturating_sub(label_width + 2),
        );

        let mut lines = vec![
            Line::from(""),
            Line::from(vec![
                Span::styled(format!("  {}: ", label), Style::default().fg(Color::Cyan)),
                Span::styled(display, Style::default().fg(Color::Yellow)),
            ]),
        ];

        if !input.candidates.is_empty() {
            lines.push(Line::from(""));
            for (i, name) in input.candidates.iter().enumerate().take(8) {
                let is_sel = input.candidate_idx == Some(i);
                let prefix = if is_sel { "  > " } else { "    " };
                let style = if is_sel {
                    Style::default()
                        .fg(Color::Yellow)
                        .add_modifier(Modifier::BOLD)
                } else {
                    Style::default().fg(Color::Blue)
                };
                lines.push(Line::from(Span::styled(
                    format!("{}{}/", prefix, name),
                    style,
                )));
            }
            if input.candidates.len() > 8 {
                lines.push(Line::from(Span::styled(
                    format!("    ... and {} more", input.candidates.len() - 8),
                    Style::default().fg(Color::DarkGray),
                )));
            }
        }

        lines.push(Line::from(""));
        lines.push(Self::hint_line(&[
            ("Tab", "complete"),
            ("Enter", "confirm"),
            ("Ctrl+B", "picker"),
            ("Esc", "cancel"),
        ]));

        let (mc_bc, mc_tc) = self.themed_colors_pair(Color::Cyan, Color::Yellow);
        f.render_widget(
            Paragraph::new(Text::from(lines)).block(self.overlay_block(title, mc_bc, mc_tc)),
            area,
        );
    }

    /// Returns `(outer, chunks)` for the 2-pane picker layout.
    /// `outer[0]` = main area, `outer[1]` = help bar (only if show_help_bar).
    /// `chunks[0]` = left pane, `chunks[1]` = right pane.
    fn build_picker_layout(&self, f: &Frame) -> (std::rc::Rc<[Rect]>, std::rc::Rc<[Rect]>) {
        let outer = if self.config.show_help_bar {
            Layout::default()
                .direction(Direction::Vertical)
                .constraints([Constraint::Min(1), Constraint::Length(1)])
                .split(f.area())
        } else {
            Layout::default()
                .direction(Direction::Vertical)
                .constraints([Constraint::Min(1)])
                .split(f.area())
        };
        let chunks = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Percentage(50), Constraint::Percentage(50)])
            .split(outer[0]);
        (outer, chunks)
    }

    fn draw_picker(&self, f: &mut Frame) {
        let (outer, chunks) = self.build_picker_layout(f);

        let source_items: Vec<ListItem> = self
            .entries
            .iter()
            .map(|e| {
                let cat = theme::categorize(e);
                let ico = theme::icon(cat, self.config.nerd_font);
                let c = self.file_color(cat);
                ListItem::new(Line::from(vec![
                    Span::styled(ico, Style::default().fg(c)),
                    Span::styled(" ", Style::default()),
                    Span::styled(&e.name, Style::default().fg(c)),
                ]))
            })
            .collect();

        let mut source_state = ListState::default();
        if !self.entries.is_empty() {
            source_state.select(Some(self.selected.min(self.entries.len() - 1)));
        }
        let source_list = List::new(source_items)
            .block(
                self.styled_block()
                    .title(format!(" Source: {} ", self.current_path_display()))
                    .title_style(Style::default().fg(Color::DarkGray))
                    .border_style(Style::default().fg(Color::DarkGray)),
            )
            .highlight_style(Style::default().fg(Color::DarkGray))
            .highlight_symbol("  ");
        f.render_stateful_widget(source_list, chunks[0], &mut source_state);

        let (is_move, source_entry, picker) = match &self.input {
            InputMode::MovePicker { source, picker } => (true, source, picker),
            InputMode::CopyPicker { source, picker } => (false, source, picker),
            _ => return,
        };

        let op = if is_move { "Move" } else { "Copy" };
        self.draw_picker_right_pane(f, chunks[1], picker, is_move);

        if self.config.show_help_bar {
            let pairs = self.help_pairs();
            let mut spans = vec![
                Span::styled(
                    format!(" {} '{}' ", op, source_entry.name),
                    Style::default()
                        .fg(Color::White)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled("│ ", Style::default().fg(Color::DarkGray)),
            ];
            spans.extend(Self::styled_help_spans(&pairs));
            let bar = Paragraph::new(Line::from(spans));
            f.render_widget(bar, outer[1]);
        }

        if self.show_help_sheet {
            self.draw_help_sheet(f);
        }
    }

    fn draw_cart_picker(&self, f: &mut Frame) {
        let (outer, chunks) = self.build_picker_layout(f);

        let cart_items: Vec<ListItem> = self
            .cart
            .iter()
            .map(|e| {
                let cat = theme::categorize(e);
                let ico = theme::icon(cat, self.config.nerd_font);
                let c = self.file_color(cat);
                ListItem::new(Line::from(vec![
                    Span::styled(ico, Style::default().fg(c)),
                    Span::styled(" ", Style::default()),
                    Span::styled(&e.name, Style::default().fg(c)),
                ]))
            })
            .collect();

        let total_size: u64 = self.cart.iter().map(|e| e.size).sum();
        let cart_title = format!(
            " Cart ({} items, {}) ",
            self.cart.len(),
            format_size(total_size)
        );
        let cart_list = List::new(cart_items)
            .block(
                self.styled_block()
                    .title(cart_title)
                    .title_style(Style::default().fg(Color::DarkGray))
                    .border_style(Style::default().fg(Color::DarkGray)),
            )
            .highlight_style(Style::default().fg(Color::DarkGray))
            .highlight_symbol("  ");
        let mut cart_state = ListState::default();
        f.render_stateful_widget(cart_list, chunks[0], &mut cart_state);

        let (is_move, picker) = match &self.input {
            InputMode::CartMovePicker { picker } => (true, picker),
            InputMode::CartCopyPicker { picker } => (false, picker),
            _ => return,
        };

        let op = if is_move { "Move" } else { "Copy" };
        self.draw_picker_right_pane(f, chunks[1], picker, is_move);

        if self.config.show_help_bar {
            let pairs = self.help_pairs();
            let mut spans = vec![
                Span::styled(
                    format!(" {} {} item(s) ", op, self.cart.len()),
                    Style::default()
                        .fg(Color::White)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled("│ ", Style::default().fg(Color::DarkGray)),
            ];
            spans.extend(Self::styled_help_spans(&pairs));
            let bar = Paragraph::new(Line::from(spans));
            f.render_widget(bar, outer[1]);
        }

        if self.show_help_sheet {
            self.draw_help_sheet(f);
        }
    }

    /// Shared right-pane renderer for both single-file and cart picker views.
    fn draw_picker_right_pane(
        &self,
        f: &mut Frame,
        area: Rect,
        picker: &PickerState,
        is_move: bool,
    ) {
        let op = if is_move { "Move" } else { "Copy" };
        let pp = Self::picker_path_display(picker);
        let title = if picker.loading {
            format!(" {} to: {} {} ", op, pp, SPINNER_FRAMES[self.spinner_idx])
        } else {
            format!(" {} to: {} ", op, pp)
        };

        let folders: Vec<&crate::pikpak::Entry> = picker
            .entries
            .iter()
            .filter(|e| e.kind == EntryKind::Folder)
            .collect();

        let picker_items: Vec<ListItem> = folders
            .iter()
            .map(|e| {
                let ico = theme::icon(theme::FileCategory::Folder, self.config.nerd_font);
                ListItem::new(Line::from(vec![
                    Span::styled(ico, Style::default().fg(Color::Blue)),
                    Span::styled(" ", Style::default()),
                    Span::styled(&e.name, Style::default().fg(Color::Blue)),
                ]))
            })
            .collect();

        let mut picker_state = ListState::default();
        if !folders.is_empty() {
            picker_state.select(Some(picker.selected.min(folders.len() - 1)));
        }

        let (pk_bc, pk_tc) = self.themed_colors(Color::Yellow);
        let plist = List::new(picker_items)
            .block(
                self.styled_block()
                    .title(title)
                    .title_style(Style::default().fg(pk_tc))
                    .border_style(Style::default().fg(pk_bc)),
            )
            .highlight_style(self.highlight_style())
            .highlight_symbol("› ");
        f.render_stateful_widget(plist, area, &mut picker_state);
    }

    pub(super) fn draw_help_sheet(&self, f: &mut Frame) {
        let term = f.area();

        let sheet_w = help_sheet_width(term.width);
        let inner_w = sheet_w.saturating_sub(2) as usize;
        let show_art = inner_w >= 70;

        type HelpSection<'a> = (&'a str, Vec<(&'a str, &'a str)>);

        let sections: Vec<HelpSection> = match &self.input {
            InputMode::MovePicker { .. } | InputMode::CopyPicker { .. } => vec![
                (
                    "Navigation",
                    vec![
                        ("j / \u{2193}", "Move down"),
                        ("k / \u{2191}", "Move up"),
                        ("Enter", "Open folder"),
                        ("Bksp", "Go back"),
                    ],
                ),
                (
                    "Actions",
                    vec![
                        ("Space", "Confirm destination"),
                        ("/", "Switch to text input"),
                        ("h", "Toggle help"),
                        ("Esc", "Cancel"),
                    ],
                ),
            ],
            _ => {
                let mut nav: Vec<(&str, &str)> = vec![
                    ("j / \u{2193}", "Move down"),
                    ("k / \u{2191}", "Move up"),
                    ("g / Home", "Jump to top"),
                    ("G / End", "Jump to bottom"),
                    ("PgDn/Up", "Page scroll"),
                    ("Enter", "Open / Play"),
                    ("Bksp", "Go to parent"),
                    ("r", "Refresh"),
                    ("S", "Cycle sort"),
                    ("R", "Reverse sort"),
                ];
                nav.push(("Space", "File info"));
                nav.push(("p", "Preview"));
                nav.push(("v", "Thumbnails"));
                nav.push(("[ / ]", "Thumbnail size"));
                nav.push(("w", "Watch (streams)"));

                vec![
                    ("Navigation", nav),
                    (
                        "Actions",
                        vec![
                            ("c", "Copy"),
                            ("m", "Move"),
                            ("n", "Rename"),
                            ("d", "Delete"),
                            ("f", "New folder"),
                            ("s", "Star / Unstar"),
                            ("y", "Copy link"),
                            ("Y", "Sharing status"),
                            ("a", "Add to cart"),
                        ],
                    ),
                    (
                        "Browser",
                        vec![
                            ("-", "Fewer columns"),
                            ("+ / =", "More columns"),
                            ("0", "Auto columns"),
                            ("Ctrl+F", "Find in folder"),
                            ("/", "Search drive"),
                            (":", "Go to path"),
                            ("F", "Starred files"),
                            ("H / P", "Recent / watched"),
                        ],
                    ),
                    (
                        "Panels",
                        vec![
                            ("D", "Downloads"),
                            ("A", "View cart"),
                            ("I", "Open share link"),
                            ("M", "My Shares"),
                            ("o", "Cloud download"),
                            ("O", "Offline tasks"),
                            ("t", "Trash"),
                            ("l", "Toggle logs"),
                            (",", "Settings"),
                            ("h", "Toggle help"),
                            ("?", "Actions menu"),
                            ("q", "Quit"),
                        ],
                    ),
                ]
            }
        };

        // Measure the widest key so no key overflows its column: `{:<w$}`
        // pads but never truncates, so one long key ("g / Home") would shift
        // the whole row and break vertical alignment.
        let key_w: usize = sections
            .iter()
            .flat_map(|(_, items)| items.iter())
            .map(|(key, _)| unicode_width::UnicodeWidthStr::width(*key))
            .max()
            .unwrap_or(8);

        type HelpGroupRef<'a> = (&'a str, &'a Vec<(&'a str, &'a str)>);

        // Keep enough room for both the key and a useful description. On
        // narrow terminals, stack sections instead of squeezing three
        // columns until their contents overlap or collapse to ellipses.
        let section_heights: Vec<usize> =
            sections.iter().map(|(_, items)| 1 + items.len()).collect();
        let col_count = help_column_count(inner_w, sections.len(), key_w);
        let assignments = balanced_help_columns(&section_heights, col_count);
        let columns: Vec<Vec<HelpGroupRef<'_>>> = assignments
            .iter()
            .map(|column| {
                column
                    .iter()
                    .map(|&section_idx| {
                        let (name, items) = &sections[section_idx];
                        (*name, items)
                    })
                    .collect()
            })
            .collect();
        let col_widths = help_column_widths(inner_w, col_count);

        let col_heights: Vec<usize> = columns
            .iter()
            .map(|groups| {
                let mut h = 0;
                for (i, (_, items)) in groups.iter().enumerate() {
                    if i > 0 {
                        h += 1;
                    } // blank separator between groups
                    h += 1; // title
                    h += items.len(); // items
                }
                h
            })
            .collect();
        let max_rows = col_heights.iter().copied().max().unwrap_or(0);

        let min_content_h = max_rows + 2 + 2; // items + hint/blank + borders
        let art_lines: usize = 7; // 5 art + 2 blank lines
        let show_art = show_art && (term.height as usize) >= min_content_h + art_lines;
        let art_h: usize = if show_art { art_lines } else { 1 }; // art or just 1 blank
        let content_h = art_h + max_rows + 2; // art + items + blank + hint
        let sheet_h = ((content_h + 2) as u16).min(term.height); // +2 borders

        let x = (term.width.saturating_sub(sheet_w)) / 2;
        let y = (term.height.saturating_sub(sheet_h)) / 2;
        let sheet_area = ratatui::layout::Rect::new(x, y, sheet_w, sheet_h);

        clear_overlay_area(f, sheet_area);

        let title_style = Style::default()
            .fg(Color::Cyan)
            .add_modifier(Modifier::BOLD);
        let key_style = Style::default().fg(Color::Yellow);
        let desc_style = Style::default().fg(Color::Reset);

        let mut lines: Vec<Line> = Vec::new();

        if show_art {
            let art = [
                r#"    dMMMMb  dMP dMP dMP dMMMMb  .aMMMb  dMP dMP dMMMMMMP dMP dMP dMP"#,
                r#"   dMP.dMP amr dMP.dMP dMP.dMP dMP"dMP dMP.dMP    dMP   dMP dMP amr "#,
                r#"  dMMMMP" dMP dMMMMK" dMMMMP" dMMMMMP dMMMMK"    dMP   dMP dMP dMP  "#,
                r#" dMP     dMP dMP"AMF dMP     dMP dMP dMP"AMF    dMP   dMP.aMP dMP   "#,
                r#"dMP     dMP dMP dMP dMP     dMP dMP dMP dMP    dMP    VMMMP" dMP    "#,
            ];
            let colors = [
                Color::LightCyan,
                Color::Cyan,
                Color::LightBlue,
                Color::Blue,
                Color::LightMagenta,
            ];

            lines.push(Line::from(""));
            for (text, &color) in art.iter().zip(colors.iter()) {
                let art_w = text.chars().count();
                let pad = inner_w.saturating_sub(art_w) / 2;
                lines.push(Line::from(Span::styled(
                    format!("{}{}", " ".repeat(pad), text),
                    Style::default().fg(color).add_modifier(Modifier::BOLD),
                )));
            }
            lines.push(Line::from(""));
        } else {
            lines.push(Line::from(""));
        }

        enum RowKind<'a> {
            Title(&'a str),
            Item(&'a str, &'a str),
            Blank,
        }
        let col_rows: Vec<Vec<RowKind>> = columns
            .iter()
            .map(|groups| {
                let mut rows = Vec::new();
                for (i, (name, items)) in groups.iter().enumerate() {
                    if i > 0 {
                        rows.push(RowKind::Blank);
                    }
                    rows.push(RowKind::Title(name));
                    for &(key, desc) in *items {
                        rows.push(RowKind::Item(key, desc));
                    }
                }
                rows
            })
            .collect();

        for row in 0..max_rows {
            let mut spans = Vec::new();
            for (ci, rows) in col_rows.iter().enumerate() {
                let col_w = col_widths[ci];
                let prefix = if ci == 0 { " " } else { "" };
                if row < rows.len() {
                    match &rows[row] {
                        RowKind::Title(name) => {
                            let prefix_w = unicode_width::UnicodeWidthStr::width(prefix).min(col_w);
                            let w = col_w.saturating_sub(prefix_w);
                            spans.push(Span::styled(
                                format!(
                                    "{}{}",
                                    pad_to_width(prefix, prefix_w),
                                    pad_to_width(name, w)
                                ),
                                title_style,
                            ));
                        }
                        RowKind::Item(key, desc) => {
                            let (key_part, desc_part) =
                                help_item_parts(prefix, key, desc, key_w, col_w);
                            spans.push(Span::styled(key_part, key_style));
                            spans.push(Span::styled(desc_part, desc_style));
                        }
                        RowKind::Blank => {
                            spans.push(Span::raw(" ".repeat(col_w)));
                        }
                    }
                } else {
                    spans.push(Span::raw(" ".repeat(col_w)));
                }
            }
            lines.push(Line::from(spans));
        }

        lines.push(Line::from(""));

        // The close hint owns the final interior row. The help body scrolls
        // independently above it, so a short terminal never clips the only
        // instruction that tells the user how to leave the overlay.
        let interior_height = sheet_h.saturating_sub(2) as usize;
        let body_height = interior_height.saturating_sub(1);
        let max_scroll = lines.len().saturating_sub(body_height);
        self.help_scroll_max.set(max_scroll);
        let scroll = self.help_scroll.min(max_scroll);
        let mut visible_lines: Vec<Line> =
            lines.into_iter().skip(scroll).take(body_height).collect();
        if interior_height > 0 {
            let hint = if max_scroll > 0 {
                " ↑/↓  Esc closes"
            } else {
                " Press any key to close"
            };
            visible_lines.push(Line::from(Span::styled(
                hint,
                Style::default().fg(Color::DarkGray),
            )));
        }

        let (hp_bc, hp_tc) = if self.is_vibrant() {
            (Color::LightMagenta, Color::LightMagenta)
        } else {
            (Color::Cyan, Color::Cyan)
        };
        let p = Paragraph::new(Text::from(visible_lines)).block(
            self.styled_block()
                .title(" Help ")
                .title_style(Style::default().fg(hp_tc).add_modifier(Modifier::BOLD))
                .border_style(Style::default().fg(hp_bc)),
        );
        f.render_widget(p, sheet_area);
    }

    fn draw_action_menu(&self, f: &mut Frame, selected: usize) {
        let area = centered_rect(68, 76, f.area());
        clear_overlay_area(f, area);
        let max_visible = area.height.saturating_sub(5).max(1) as usize;
        let offset = widgets::scroll_offset(selected, max_visible);
        let visible = NORMAL_ACTIONS.len().saturating_sub(offset).min(max_visible);
        self.set_mouse_list_rows(area, area.y.saturating_add(2), offset, visible);

        let mut lines = vec![Line::from("")];
        for (idx, action) in NORMAL_ACTIONS
            .iter()
            .enumerate()
            .skip(offset)
            .take(max_visible)
        {
            let is_selected = idx == selected;
            let style = if is_selected {
                Style::default()
                    .fg(Color::Cyan)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(Color::Reset)
            };
            lines.push(Line::from(vec![
                Span::styled(if is_selected { " \u{203a} " } else { "   " }, style),
                Span::styled(pad_to_width(action.shortcut, 8), style),
                Span::styled(action.label, style),
            ]));
        }
        widgets::push_remaining_indicator(&mut lines, NORMAL_ACTIONS.len(), offset, max_visible);
        lines.push(Line::from(""));
        lines.push(Self::hint_line(&[
            ("j/k", "navigate"),
            ("Enter", "run"),
            ("Esc/?", "close"),
        ]));

        let (bc, tc) = self.themed_colors(Color::Cyan);
        f.render_widget(
            Paragraph::new(Text::from(lines)).block(self.overlay_block("Actions", bc, tc)),
            area,
        );
    }

    fn draw_cart_overlay(&self, f: &mut Frame) {
        let total_size: u64 = self.cart.iter().map(|e| e.size).sum();
        let title = format!(
            "Cart ({} items, {}) · GCID verification {}",
            self.cart.len(),
            format_size(total_size),
            if self.download_state.verify_new {
                "on"
            } else {
                "off"
            }
        );

        let max_items = 12;
        let pct =
            widgets::dynamic_overlay_height(self.cart.len(), max_items, f.area().height, 25, 70);
        let area = centered_rect(65, pct, f.area());
        clear_overlay_area(f, area);

        let mut lines = vec![Line::from("")];

        if self.cart.is_empty() {
            lines.push(widgets::empty_state_line(
                "Cart is empty. Press 'a' on files or folders to add them.",
            ));
        } else {
            let cart_offset = widgets::scroll_offset(self.cart_selected, max_items);
            self.set_mouse_list_rows(
                area,
                area.y.saturating_add(2),
                cart_offset,
                self.cart.len().saturating_sub(cart_offset).min(max_items),
            );
            for (i, entry) in self
                .cart
                .iter()
                .enumerate()
                .skip(cart_offset)
                .take(max_items)
            {
                let is_sel = i == self.cart_selected;
                let prefix = if is_sel { " \u{203a} " } else { "   " };
                let style = if is_sel {
                    Style::default()
                        .fg(Color::Cyan)
                        .add_modifier(Modifier::BOLD)
                } else {
                    Style::default().fg(Color::Reset)
                };
                let size = format_size(entry.size);
                lines.push(Line::from(vec![
                    Span::styled(prefix, style),
                    Span::styled(&entry.name, style),
                    Span::styled(format!("  {}", size), Style::default().fg(Color::DarkGray)),
                ]));
            }
            widgets::push_remaining_indicator(&mut lines, self.cart.len(), cart_offset, max_items);
        }

        lines.push(Line::from(""));
        lines.push(Self::hint_line(&[
            ("j/k", "nav"),
            ("x", "remove"),
            ("C", "clear"),
            ("v", "verify GCID"),
            ("Enter", "download"),
            ("m", "move"),
            ("c", "copy"),
            ("t", "trash"),
            ("s", "share"),
            ("Esc", "close"),
        ]));

        let (ct_bc, ct_tc) = if self.is_vibrant() {
            (Color::LightMagenta, Color::LightMagenta)
        } else {
            (Color::Yellow, Color::Yellow)
        };
        f.render_widget(
            Paragraph::new(Text::from(lines)).block(self.overlay_block(&title, ct_bc, ct_tc)),
            area,
        );
    }

    /// Appends a blank separator line followed by a sliding-window candidate list to `lines`.
    /// Does nothing if `candidates` is empty.
    fn draw_candidate_list(
        &self,
        lines: &mut Vec<Line<'static>>,
        candidates: &[(String, bool)],
        selected_idx: Option<usize>,
    ) {
        if candidates.is_empty() {
            return;
        }
        lines.push(Line::from(""));
        let total = candidates.len();
        const MAX_VIS: usize = 8;
        let sel = selected_idx.unwrap_or(0);
        // Sliding window: keep selected item visible, reserving 1 row for "above" indicator.
        let has_above_row = sel >= MAX_VIS;
        let item_slots = if has_above_row { MAX_VIS - 1 } else { MAX_VIS };
        let window_start = (sel + 1).saturating_sub(item_slots);
        let window_end = (window_start + item_slots).min(total);
        if has_above_row {
            lines.push(Line::from(Span::styled(
                format!("    ↑ {} more above", window_start),
                Style::default().fg(Color::DarkGray),
            )));
        }
        for (i, (name, is_dir)) in candidates
            .iter()
            .enumerate()
            .skip(window_start)
            .take(window_end - window_start)
        {
            let is_sel = selected_idx == Some(i);
            let row_prefix = if is_sel { "  > " } else { "    " };
            let style = if is_sel {
                Style::default()
                    .fg(Color::Yellow)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(Color::Blue)
            };
            let suffix = if *is_dir { "/" } else { "" };
            lines.push(Line::from(Span::styled(
                format!("{}{}{}", row_prefix, name, suffix),
                style,
            )));
        }
        if window_end < total {
            lines.push(Line::from(Span::styled(
                format!("    ... and {} more", total - window_end),
                Style::default().fg(Color::DarkGray),
            )));
        }
    }

    fn draw_download_input_overlay(&self, f: &mut Frame, input: &LocalPathInput, _cur: &str) {
        let candidate_lines = input
            .candidates
            .len()
            .min(8)
            .max(usize::from(input.completion_loading()));
        let base_height = 6;
        let total_lines = base_height
            + if candidate_lines > 0 {
                candidate_lines + 1
            } else {
                0
            };
        let pct = ((total_lines as u16 * 100) / f.area().height.max(1)).clamp(20, 60);
        let area = centered_rect(70, pct, f.area());
        clear_overlay_area(f, area);
        let display = self.text_input_display(&input.value, area.width.saturating_sub(13) as usize);

        let mut lines = vec![
            Line::from(""),
            Line::from(vec![
                Span::styled("  Save to: ", Style::default().fg(Color::Cyan)),
                Span::styled(display, Style::default().fg(Color::Yellow)),
            ]),
        ];

        if input.completion_loading() {
            lines.push(Line::from("  Finding paths… Esc to cancel"));
        }
        self.draw_candidate_list(&mut lines, &input.candidates, input.candidate_idx);

        lines.push(Line::from(""));
        lines.push(Self::hint_line(&[
            ("Tab", "complete"),
            ("Enter", "confirm"),
            ("Esc", "cancel"),
        ]));

        let (dl_bc, dl_tc) = if self.is_vibrant() {
            (Color::LightGreen, Color::LightGreen)
        } else {
            (Color::Cyan, Color::Yellow)
        };
        let cart_count = self.cart.len();
        f.render_widget(
            Paragraph::new(Text::from(lines)).block(self.overlay_block(
                &format!("Download {} files", cart_count),
                dl_bc,
                dl_tc,
            )),
            area,
        );
    }

    fn draw_upload_input_overlay(&self, f: &mut Frame, input: &LocalPathInput, _cur: &str) {
        let candidate_lines = input
            .candidates
            .len()
            .min(8)
            .max(usize::from(input.completion_loading()));
        let base_height = 7;
        let total_lines = base_height
            + if candidate_lines > 0 {
                candidate_lines + 1
            } else {
                0
            };
        let pct = ((total_lines as u16 * 100) / f.area().height.max(1)).clamp(20, 60);
        let area = centered_rect(70, pct, f.area());
        clear_overlay_area(f, area);
        let display = self.text_input_display(&input.value, area.width.saturating_sub(15) as usize);

        let dest = self.current_path_display();
        let mut lines = vec![
            Line::from(""),
            Line::from(vec![
                Span::styled("  Upload to: ", Style::default().fg(Color::DarkGray)),
                Span::styled(dest, Style::default().fg(Color::Reset)),
            ]),
            Line::from(vec![
                Span::styled("  File:      ", Style::default().fg(Color::Cyan)),
                Span::styled(display, Style::default().fg(Color::Yellow)),
            ]),
        ];

        if input.completion_loading() {
            lines.push(Line::from("  Finding paths… Esc to cancel"));
        }
        self.draw_candidate_list(&mut lines, &input.candidates, input.candidate_idx);

        lines.push(Line::from(""));
        lines.push(Self::hint_line(&[
            ("Tab", "complete"),
            ("Enter", "upload"),
            ("Esc", "cancel"),
        ]));

        let (ul_bc, ul_tc) = self.themed_colors(Color::Yellow);
        f.render_widget(
            Paragraph::new(Text::from(lines)).block(
                self.styled_block()
                    .title(Span::styled(
                        " Upload File ",
                        Style::default().fg(ul_tc).add_modifier(Modifier::BOLD),
                    ))
                    .border_style(Style::default().fg(ul_bc)),
            ),
            area,
        );
    }

    fn draw_offline_input_overlay(&self, f: &mut Frame, value: &str, _cur: &str) {
        let area = self.prepare_overlay(f, 70, 25);
        let display = self.text_input_display(value, area.width.saturating_sub(9) as usize);
        let (bc, tc) = if self.is_vibrant() {
            (Color::LightCyan, Color::LightCyan)
        } else {
            (Color::Cyan, Color::Yellow)
        };
        f.render_widget(
            Paragraph::new(vec![
                Line::from(""),
                Line::from(Span::styled(
                    "  Paste URL or magnet links, separated by spaces or lines:",
                    Style::default().fg(Color::Reset),
                )),
                Line::from(""),
                Line::from(vec![
                    Span::styled("  URL: ", Style::default().fg(Color::Cyan)),
                    Span::styled(display, Style::default().fg(Color::Yellow)),
                ]),
                Line::from(""),
                Self::hint_line(&[("Enter", "preview"), ("Esc", "cancel")]),
            ])
            .block(self.overlay_block("Offline Download", bc, tc)),
            area,
        );
    }

    fn draw_offline_tasks_overlay(
        &self,
        f: &mut Frame,
        tasks: &[crate::pikpak::OfflineTask],
        selected: usize,
    ) {
        let pct = widgets::dynamic_overlay_height(tasks.len(), 15, f.area().height, 25, 75);
        let area = centered_rect(75, pct, f.area());
        clear_overlay_area(f, area);

        let title = format!("Offline Tasks ({})", tasks.len());

        let (ot_bc, ot_tc) = if self.is_vibrant() {
            (Color::LightBlue, Color::LightBlue)
        } else {
            (Color::Cyan, Color::Green)
        };

        if tasks.is_empty() {
            let hints = self.help_pairs();
            let lines = vec![
                Line::from(""),
                widgets::empty_state_line("No offline tasks. Press 'o' to add a URL."),
                Line::from(""),
                Self::hint_line(&hints),
            ];
            f.render_widget(
                Paragraph::new(Text::from(lines)).block(self.overlay_block(&title, ot_bc, ot_tc)),
                area,
            );
        } else {
            let mut lines = vec![Line::from("")];

            let max_visible = 15;
            let task_offset = widgets::scroll_offset(selected, max_visible);
            self.set_mouse_list_rows(
                area,
                area.y.saturating_add(2),
                task_offset,
                tasks.len().saturating_sub(task_offset).min(max_visible),
            );
            for (i, task) in tasks.iter().enumerate().skip(task_offset).take(max_visible) {
                let is_sel = i == selected;
                let prefix = if is_sel { " \u{203a} " } else { "   " };

                let (icon, color) = match task.phase.as_str() {
                    "PHASE_TYPE_COMPLETE" => ("\u{2713}", Color::Green),
                    "PHASE_TYPE_RUNNING" => ("\u{2193}", Color::Cyan),
                    "PHASE_TYPE_PENDING" => ("\u{2026}", Color::DarkGray),
                    "PHASE_TYPE_ERROR" => ("\u{2717}", Color::Red),
                    "PHASE_TYPE_PAUSED" => ("Ⅱ", Color::Yellow),
                    "PHASE_TYPE_UNKNOW" => ("?", Color::DarkGray),
                    _ => ("?", Color::Yellow),
                };

                let size = task
                    .file_size
                    .as_deref()
                    .and_then(|s| s.parse::<u64>().ok())
                    .map(format_size)
                    .unwrap_or_default();

                let name_style = if is_sel {
                    Style::default()
                        .fg(Color::Cyan)
                        .add_modifier(Modifier::BOLD)
                } else {
                    Style::default().fg(Color::Reset)
                };

                let mut spans = vec![
                    Span::styled(prefix, name_style),
                    Span::styled(format!("{} ", icon), Style::default().fg(color)),
                    Span::styled(pad_to_width(&task.name, 35), name_style),
                    Span::styled(
                        format!("  {:>3}%", task.progress),
                        Style::default().fg(Color::Reset),
                    ),
                    Span::styled(
                        format!("  {:>9}", size),
                        Style::default().fg(Color::DarkGray),
                    ),
                ];
                if task.phase == "PHASE_TYPE_ERROR"
                    && let Some(msg) = &task.message
                {
                    spans.push(Span::styled(
                        format!("  {}", truncate_name(msg, 20)),
                        Style::default().fg(Color::Red),
                    ));
                }

                lines.push(Line::from(spans));
            }

            widgets::push_remaining_indicator(&mut lines, tasks.len(), task_offset, max_visible);

            lines.push(Line::from(""));
            let hints = self.help_pairs();
            lines.push(Self::hint_line(&hints));
            f.render_widget(
                Paragraph::new(Text::from(lines)).block(self.overlay_block(&title, ot_bc, ot_tc)),
                area,
            );
        }
    }
    fn draw_info_loading_overlay(&self, f: &mut Frame) {
        let area = self.prepare_overlay(f, 45, 20);

        let spinner = SPINNER_FRAMES[self.spinner_idx];
        let (in_bc, in_tc) = self.themed_colors(Color::Cyan);

        let label = self.loading_label.as_deref().unwrap_or("Loading...");
        let title = self
            .loading_label
            .as_ref()
            .map(|l| format!(" {} ", l))
            .unwrap_or_else(|| " \u{2139} Info ".to_string());
        let p = Paragraph::new(Text::from(vec![
            Line::from(""),
            Line::from(Span::styled(
                format!("  {} {}", spinner, label),
                Style::default().fg(Color::Cyan),
            )),
            Line::from(""),
            Line::from(Span::styled(
                "  Esc to cancel",
                Style::default().fg(Color::DarkGray),
            )),
        ]))
        .block(
            self.styled_block()
                .title(title)
                .title_style(Style::default().fg(in_tc).add_modifier(Modifier::BOLD))
                .border_style(Style::default().fg(in_bc)),
        );
        f.render_widget(p, area);
    }

    fn draw_info_overlay(
        &self,
        f: &mut Frame,
        info: &crate::pikpak::FileInfoResponse,
        image: Option<&std::sync::Arc<image::DynamicImage>>,
        has_thumbnail: bool,
    ) {
        let has_thumb = has_thumbnail;
        let area = if has_thumb {
            centered_rect(80, 55, f.area())
        } else {
            centered_rect(65, 40, f.area())
        };
        clear_overlay_area(f, area);

        let inner_w = area.width.saturating_sub(2);
        // Reserve ~40% of width for thumbnail column; text wraps within the left 60%.
        let thumb_col_w: u16 = if has_thumb {
            (inner_w * 2 / 5).max(10)
        } else {
            0
        };
        let wrap_w = inner_w.saturating_sub(thumb_col_w) as usize;
        let footer_wrap_w = inner_w as usize;

        let mut meta_lines = vec![Line::from("")];

        if let Some(id) = &info.id {
            meta_lines.extend(wrap_labeled_field(
                "  ID:    ",
                id,
                Style::default().fg(Color::Cyan),
                Style::default().fg(Color::DarkGray),
                wrap_w,
            ));
        }

        meta_lines.extend(wrap_labeled_field(
            "  Name:  ",
            &info.name,
            Style::default().fg(Color::Cyan),
            Style::default().fg(Color::Reset),
            wrap_w,
        ));

        if let Some(kind) = &info.kind {
            meta_lines.push(Line::from(vec![
                Span::styled("  Type:  ", Style::default().fg(Color::Cyan)),
                Span::styled(kind.as_str(), Style::default().fg(Color::Reset)),
            ]));
        }

        if let Some(size) = &info.size {
            let size_n: u64 = size.parse().unwrap_or(0);
            meta_lines.push(Line::from(vec![
                Span::styled("  Size:  ", Style::default().fg(Color::Cyan)),
                Span::styled(
                    format!("{} ({})", format_size(size_n), size),
                    Style::default().fg(Color::Reset),
                ),
            ]));
        }

        if let Some(ct) = &info.created_time {
            let date = crate::cmd::format_date(ct);
            meta_lines.push(Line::from(vec![
                Span::styled("  Created:", Style::default().fg(Color::Cyan)),
                Span::styled(date, Style::default().fg(Color::Reset)),
            ]));
        }
        if let Some(mt) = &info.modified_time {
            let date = crate::cmd::format_date(mt);
            meta_lines.push(Line::from(vec![
                Span::styled("  Modified:", Style::default().fg(Color::Cyan)),
                Span::styled(date, Style::default().fg(Color::Reset)),
            ]));
        }

        if let Some(mime) = &info.mime_type {
            meta_lines.push(Line::from(vec![
                Span::styled("  MIME:  ", Style::default().fg(Color::Cyan)),
                Span::styled(mime.as_str(), Style::default().fg(Color::Reset)),
            ]));
        }

        if let Some(hash) = &info.hash {
            meta_lines.extend(wrap_labeled_field(
                "  Hash:  ",
                hash,
                Style::default().fg(Color::Cyan),
                Style::default().fg(Color::DarkGray),
                wrap_w,
            ));
        }

        // The info popup can be opened from other views (e.g. trash); only
        // show the browser's star/cart markers when they describe this file.
        if let Some(entry) = self
            .entries
            .get(self.selected)
            .filter(|e| info.id.as_deref() == Some(e.id.as_str()))
        {
            let mut markers = Vec::new();
            if entry.starred {
                markers.push(Span::styled(
                    "\u{2605} Starred",
                    Style::default().fg(Color::Yellow),
                ));
            }
            if self.cart_ids.contains(&entry.id) {
                if !markers.is_empty() {
                    markers.push(Span::raw("  "));
                }
                markers.push(Span::styled(
                    "\u{2606} In cart",
                    Style::default()
                        .fg(Color::Yellow)
                        .add_modifier(Modifier::DIM),
                ));
            }
            if !markers.is_empty() {
                let mut line = vec![Span::styled("  ", Style::default())];
                line.extend(markers);
                meta_lines.push(Line::from(line));
            }
        }

        let mut footer_lines = Vec::new();

        if let Some(link) = &info.web_content_link {
            footer_lines.extend(wrap_labeled_field(
                "  Link:  ",
                link,
                Style::default().fg(Color::Cyan),
                Style::default().fg(Color::Blue),
                footer_wrap_w,
            ));
        }

        footer_lines.push(Line::from(""));
        footer_lines.push(Line::from(Span::styled(
            "  Press any key to close",
            Style::default().fg(Color::DarkGray),
        )));

        let (in_bc, in_tc) = self.themed_colors(Color::Cyan);

        let title = format!(" \u{2139} Info: {} ", truncate_name(&info.name, 30));
        let title_style = Style::default()
            .fg(in_tc)
            .bg(Color::DarkGray)
            .add_modifier(Modifier::BOLD);
        let border_style = Style::default().fg(in_bc);

        if has_thumb {
            use crate::config::ThumbnailRenderMode;
            use ratatui_image::picker::Picker;

            let inner_h = area.height.saturating_sub(2);
            let footer_h = footer_lines.len() as u16;
            let top_h = inner_h.saturating_sub(footer_h);
            let render_mode = self.config.thumbnail_mode.should_use_color();

            // Picker is queried once at startup and cached; reuse it for both the
            // height calculation and rendering (never re-query during draw).
            let auto_picker: Option<Picker> = if matches!(render_mode, ThumbnailRenderMode::Auto) {
                self.configured_image_picker()
            } else {
                None
            };

            let image_rows: u16 = if let Some(img) = image {
                match render_mode {
                    ThumbnailRenderMode::Auto => {
                        let (cw, ch) = auto_picker
                            .as_ref()
                            .map(|p| {
                                let f = p.font_size();
                                (f.0 as u32, f.1 as u32)
                            })
                            .unwrap_or((10, 20));
                        if cw > 0 && ch > 0 && img.width() > 0 {
                            let rows =
                                (img.height() * thumb_col_w as u32 * cw).div_ceil(img.width() * ch);
                            (rows as u16).min(top_h)
                        } else {
                            top_h
                        }
                    }
                    ThumbnailRenderMode::ColoredHalf | ThumbnailRenderMode::Grayscale => {
                        if img.width() > 0 {
                            let rows = img.height() * thumb_col_w as u32 / (img.width() * 2);
                            (rows as u16).max(1).min(top_h)
                        } else {
                            top_h
                        }
                    }
                    ThumbnailRenderMode::Off => 0,
                }
            } else {
                1
            };

            let inner = ratatui::layout::Rect {
                x: area.x + 1,
                y: area.y + 1,
                width: inner_w,
                height: inner_h,
            };

            let v_chunks = Layout::default()
                .direction(Direction::Vertical)
                .constraints([Constraint::Length(top_h), Constraint::Min(0)])
                .split(inner);

            let h_chunks = Layout::default()
                .direction(Direction::Horizontal)
                .constraints([Constraint::Min(0), Constraint::Length(thumb_col_w)])
                .split(v_chunks[0]);

            f.render_widget(Paragraph::new(Text::from(meta_lines)), h_chunks[0]);
            f.render_widget(Paragraph::new(Text::from(footer_lines)), v_chunks[1]);

            let thumb_area = h_chunks[1];
            if let Some(img) = image {
                let img_rect = if image_rows < thumb_area.height {
                    let y_offset = (thumb_area.height - image_rows) / 2;
                    ratatui::layout::Rect {
                        x: thumb_area.x,
                        y: thumb_area.y + y_offset,
                        width: thumb_col_w,
                        height: image_rows,
                    }
                } else {
                    thumb_area
                };
                let key = match &self.input {
                    InputMode::InfoView {
                        request_id,
                        target_id,
                        ..
                    } => format!("info:{request_id}:{target_id}"),
                    _ => format!("info:{}", info.id.as_deref().unwrap_or_default()),
                };
                match render_mode {
                    ThumbnailRenderMode::Auto => {
                        if let Some(picker) = auto_picker {
                            self.draw_prepared_image(
                                f,
                                center_image_rect(img, img_rect),
                                &key,
                                img,
                                ImageMode::Native(picker),
                                3,
                            );
                        } else {
                            self.draw_prepared_image(f, img_rect, &key, img, ImageMode::Colored, 3);
                        }
                    }
                    ThumbnailRenderMode::ColoredHalf => {
                        self.draw_prepared_image(f, img_rect, &key, img, ImageMode::Colored, 3)
                    }
                    ThumbnailRenderMode::Grayscale => {
                        self.draw_prepared_image(f, img_rect, &key, img, ImageMode::Grayscale, 3)
                    }
                    ThumbnailRenderMode::Off => {}
                }
            } else {
                let spinner_y = thumb_area.y + thumb_area.height / 2;
                let frame = SPINNER_FRAMES[self.spinner_idx];
                f.render_widget(
                    Paragraph::new(Line::from(Span::styled(
                        format!(" {} Loading...", frame),
                        Style::default().fg(Color::DarkGray),
                    ))),
                    ratatui::layout::Rect {
                        x: thumb_area.x,
                        y: spinner_y,
                        width: thumb_col_w,
                        height: 1,
                    },
                );
            }

            let block = self
                .styled_block()
                .title(title)
                .title_style(title_style)
                .border_style(border_style);
            f.render_widget(block, area);
        } else {
            let all_lines: Vec<_> = meta_lines.into_iter().chain(footer_lines).collect();
            let p = Paragraph::new(Text::from(all_lines)).block(
                self.styled_block()
                    .title(title)
                    .title_style(title_style)
                    .border_style(border_style),
            );
            f.render_widget(p, area);
        }
    }

    fn draw_text_preview_overlay(
        &self,
        f: &mut Frame,
        name: &str,
        highlighted: &[Line],
        truncated: bool,
        scroll: usize,
    ) {
        let area = self.prepare_overlay(f, 85, 85);

        let inner_height = area.height.saturating_sub(2) as usize;
        let max_lines = inner_height.saturating_sub(if truncated { 2 } else { 1 });
        self.text_preview_page.set(max_lines.max(1));
        let scroll = scroll.min(highlighted.len().saturating_sub(max_lines.max(1)));
        let mut lines: Vec<Line> = highlighted
            .iter()
            .skip(scroll)
            .take(max_lines)
            .cloned()
            .collect();

        if truncated {
            lines.push(Line::from(Span::styled(
                format!(
                    " ... truncated at {} ",
                    format_size(self.config.preview_max_size)
                ),
                Style::default().fg(Color::DarkGray),
            )));
        }

        lines.push(Line::from(Span::styled(
            format!(
                "  {}/{} · j/k · Esc",
                (scroll + max_lines).min(highlighted.len()),
                highlighted.len()
            ),
            Style::default().fg(Color::DarkGray),
        )));

        let (in_bc, in_tc) = self.themed_colors(Color::Cyan);
        let p = Paragraph::new(Text::from(lines)).block(
            self.styled_block()
                .title(format!(" {} ", truncate_name(name, 40)))
                .title_style(Style::default().fg(in_tc).add_modifier(Modifier::BOLD))
                .border_style(Style::default().fg(in_bc)),
        );
        f.render_widget(p, area);
    }

    fn incomplete_folder_stats_label(&self, id: &str, active: bool) -> &'static str {
        if self.folder_stats.failed(id) {
            "failed"
        } else if !active {
            ""
        } else if self.main_listing_error.is_some() {
            "unavailable"
        } else {
            "pending"
        }
    }

    fn draw_info_folder_overlay(&self, f: &mut Frame, name: &str, entries: &[Entry]) {
        let visible = entries.len().min(20);
        let folder = self.current_entry().filter(|e| {
            self.config.folder_stats && Some(e.id.as_str()) == self.preview_target_id.as_deref()
        });
        let total_lines = 2 + visible + 2 + usize::from(folder.is_some()) * 4;
        let pct = ((total_lines as u16 * 100) / f.area().height.max(1)).clamp(25, 70);
        let area = centered_rect(60, pct, f.area());
        clear_overlay_area(f, area);

        let mut lines = vec![Line::from("")];

        if let Some(folder) = folder {
            let modified = if folder.modified_time.is_empty() {
                "unknown"
            } else {
                &folder.modified_time
            };
            lines.push(Line::from(format!("  Folder modified: {modified}")));
            if let Some(stats) = self.folder_stats.completed(&folder.id) {
                let size = format_size(stats.total_size_bytes);
                let empty = if stats.is_empty { " (empty)" } else { "" };
                let cached = if self.folder_stats.is_cached(&folder.id) {
                    " (cached)"
                } else {
                    ""
                };
                lines.push(Line::from(format!("  Total size: {size}{empty}{cached}")));
                lines.push(Line::from(format!(
                    "  Content modified: {}",
                    stats
                        .latest_modified_time
                        .as_deref()
                        .unwrap_or("no valid time")
                )));
            } else {
                let status = self.incomplete_folder_stats_label(&folder.id, true);
                lines.push(Line::from(format!("  Folder statistics: {status}")));
            }
            lines.push(Line::from(""));
        }

        if entries.is_empty() {
            lines.push(Line::from(Span::styled(
                "  (empty folder)",
                Style::default().fg(Color::DarkGray),
            )));
        } else {
            for e in entries.iter().take(20) {
                let cat = theme::categorize(e);
                let ico = theme::icon(cat, self.config.nerd_font);
                let c = self.file_color(cat);
                lines.push(Line::from(vec![
                    Span::styled("  ", Style::default()),
                    Span::styled(ico, Style::default().fg(c)),
                    Span::styled(" ", Style::default()),
                    Span::styled(&e.name, Style::default().fg(c)),
                ]));
            }
            if entries.len() > 20 {
                lines.push(Line::from(Span::styled(
                    format!("  ... and {} more", entries.len() - 20),
                    Style::default().fg(Color::DarkGray),
                )));
            }
        }

        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled(
            "  Press any key to close",
            Style::default().fg(Color::DarkGray),
        )));

        let (in_bc, in_tc) = self.themed_colors(Color::Cyan);
        let title = format!(" {} ({}) ", truncate_name(name, 25), entries.len());
        let p = Paragraph::new(Text::from(lines)).block(
            self.styled_block()
                .title(title)
                .title_style(Style::default().fg(in_tc).add_modifier(Modifier::BOLD))
                .border_style(Style::default().fg(in_bc)),
        );
        f.render_widget(p, area);
    }

    /// The Settings layout — the single source of truth for category names,
    /// the items in each (label, description, current-value string), and their
    /// global order. `draw_settings_overlay` renders it and `handle_mouse_click`
    /// derives its hit-test layout from it, so adding/reordering a setting only
    /// happens here (the per-index edit logic in `handle_settings_key` and the
    /// click toggle still mirror this order — see SETTINGS_LAST_INDEX).
    /// A value of `[✓]`/`[ ]` marks a boolean toggle.
    pub(super) fn settings_items(draft: &crate::config::TuiConfig) -> Vec<SettingsCategory> {
        vec![
            (
                "UI Settings",
                vec![
                    (
                        "Nerd Font Icons".to_string(),
                        "Use Nerd Font icons in TUI".to_string(),
                        if draft.nerd_font { "[✓]" } else { "[ ]" }.to_string(),
                    ),
                    (
                        "Border Style".to_string(),
                        "Window border appearance".to_string(),
                        draft.border_style.as_str().to_string(),
                    ),
                    (
                        "Color Scheme".to_string(),
                        "UI color theme".to_string(),
                        draft.color_scheme.as_str().to_string(),
                    ),
                    (
                        "Show Help Bar".to_string(),
                        "Display keyboard shortcuts".to_string(),
                        if draft.show_help_bar { "[✓]" } else { "[ ]" }.to_string(),
                    ),
                    (
                        "Quota Bar Style".to_string(),
                        "Storage usage display style".to_string(),
                        draft.quota_bar_style.as_str().to_string(),
                    ),
                ],
            ),
            (
                "Preview Settings",
                vec![
                    (
                        "Show Preview Pane".to_string(),
                        "Expand selected path beside active directory".to_string(),
                        if draft.show_preview { "[✓]" } else { "[ ]" }.to_string(),
                    ),
                    (
                        "Lazy Preview".to_string(),
                        "Auto-load text and file details after delay".to_string(),
                        if draft.lazy_preview { "[✓]" } else { "[ ]" }.to_string(),
                    ),
                    (
                        "Preview Max Size".to_string(),
                        "Maximum bytes for text preview".to_string(),
                        format!("{} KB", draft.preview_max_size / 1024),
                    ),
                    (
                        "Thumbnail Mode".to_string(),
                        "Preview thumbnail rendering".to_string(),
                        draft.thumbnail_mode.display_name().to_string(),
                    ),
                    (
                        "Image Protocol".to_string(),
                        "Terminal image rendering protocol".to_string(),
                        ">".to_string(),
                    ),
                ],
            ),
            (
                "Sort Settings",
                vec![
                    (
                        "Sort Field".to_string(),
                        "Field to sort entries by".to_string(),
                        draft.sort_field.as_str().to_string(),
                    ),
                    (
                        "Reverse Order".to_string(),
                        "Reverse sort direction".to_string(),
                        if draft.sort_reverse {
                            "[\u{2713}]"
                        } else {
                            "[ ]"
                        }
                        .to_string(),
                    ),
                ],
            ),
            (
                "Interface Settings",
                vec![
                    (
                        "Move Mode".to_string(),
                        "Interface for move/copy operations".to_string(),
                        draft.move_mode.as_str().to_string(),
                    ),
                    (
                        "CLI Nerd Font".to_string(),
                        "Use icons in CLI output".to_string(),
                        if draft.cli_nerd_font {
                            "[\u{2713}]"
                        } else {
                            "[ ]"
                        }
                        .to_string(),
                    ),
                ],
            ),
            (
                "Playback Settings",
                vec![
                    (
                        "Player Command".to_string(),
                        "External player for video playback".to_string(),
                        draft.player.as_deref().unwrap_or("(none)").to_string(),
                    ),
                    (
                        "Default Playback Quality".into(),
                        "Original or preferred resolution; per-file override in Play Video".into(),
                        draft.playback_quality.as_str().into(),
                    ),
                ],
            ),
            (
                "Download Settings",
                vec![(
                    "Concurrent Downloads".to_string(),
                    "Simultaneous cart downloads (1 = sequential)".to_string(),
                    draft.download_jobs.to_string(),
                )],
            ),
            (
                "Update Settings",
                vec![(
                    "Update Check".to_string(),
                    draft.update_check.description().to_string(),
                    draft.update_check.as_str().to_string(),
                )],
            ),
            (
                "Browser Settings",
                vec![
                    (
                        "Columns".into(),
                        "a auto (max 3) · digits fixed · ←/→ adjust".into(),
                        match draft.columns {
                            crate::config::ColumnCount::Auto => "Auto".into(),
                            crate::config::ColumnCount::Fixed(n) => n.to_string(),
                        },
                    ),
                    (
                        "Minimum Column Width".into(),
                        "Fixed ≥16 cells · auto ≥40 · digits or +/-".into(),
                        draft.column_min_width.max(16).to_string(),
                    ),
                    (
                        "Inline Thumbnails".into(),
                        "Small media preview before filename; shortcut: v".into(),
                        if draft.inline_thumbnails {
                            "[✓]"
                        } else {
                            "[ ]"
                        }
                        .into(),
                    ),
                    (
                        "Inline Thumbnail Size".into(),
                        "Width x height in terminal cells; shortcuts: [ / ]".into(),
                        draft.inline_thumbnail_size.label().into(),
                    ),
                    (
                        "Thumbnail Placeholders".into(),
                        "Keep image slots while waiting or unavailable".into(),
                        if draft.thumbnail_placeholders {
                            "[✓]"
                        } else {
                            "[ ]"
                        }
                        .into(),
                    ),
                    (
                        "Thumbnail Source Size".into(),
                        "Server image resolution; refreshes after saving".into(),
                        draft.thumbnail_size.as_str().into(),
                    ),
                    (
                        "Folder Statistics".into(),
                        "Scan folders for total size and latest file modification".into(),
                        if draft.folder_stats { "[✓]" } else { "[ ]" }.into(),
                    ),
                ],
            ),
        ]
    }

    fn draw_settings_overlay(
        &self,
        f: &mut Frame,
        selected: usize,
        editing: bool,
        draft: &crate::config::TuiConfig,
        modified: bool,
    ) {
        let area = centered_rect(70, 65, f.area());
        self.settings_area.set(area);
        clear_overlay_area(f, area);

        let categories = Self::settings_items(draft);

        let item_counts: Vec<usize> = categories.iter().map(|(_, items)| items.len()).collect();
        let item_line_map = widgets::settings_item_line_map(&item_counts);

        let inner_height = area.height.saturating_sub(4) as usize; // -2 borders, -2 for blank+help
        let scroll_offset = widgets::settings_scroll_offset(&item_line_map, selected, inner_height);

        let mut lines = vec![Line::from("")];
        let mut global_idx = 0;

        for (cat_name, items) in &categories {
            lines.push(Line::from(Span::styled(
                format!(" {}", cat_name),
                Style::default()
                    .fg(Color::Cyan)
                    .add_modifier(Modifier::BOLD | Modifier::UNDERLINED),
            )));

            for (name, desc, value) in items {
                let is_selected = global_idx == selected;
                let prefix = if is_selected { " › " } else { "   " };

                let name_style = if is_selected && editing {
                    Style::default()
                        .fg(Color::Yellow)
                        .add_modifier(Modifier::BOLD)
                } else if is_selected {
                    Style::default()
                        .fg(Color::Cyan)
                        .add_modifier(Modifier::BOLD)
                } else {
                    Style::default().fg(Color::Reset)
                };

                let value_style = if is_selected && editing {
                    Style::default()
                        .fg(Color::Yellow)
                        .add_modifier(Modifier::BOLD)
                } else {
                    Style::default().fg(Color::Green)
                };

                let is_text_input_item = name == "Player Command";

                let mut name_value_spans = vec![
                    Span::styled(prefix, name_style),
                    Span::styled(name.clone(), name_style),
                ];

                if is_text_input_item && is_selected && editing {
                    name_value_spans.push(Span::styled(": ", Style::default().fg(Color::DarkGray)));
                    let display_val = draft.player.as_deref().unwrap_or("");
                    let max_width = (area.width as usize)
                        .saturating_sub(unicode_width::UnicodeWidthStr::width(name.as_str()) + 9);
                    name_value_spans.push(Span::styled(
                        self.text_input_display(display_val, max_width),
                        Style::default().fg(Color::Yellow),
                    ));
                } else {
                    use unicode_width::UnicodeWidthStr;
                    let terminal_width = area.width.saturating_sub(4) as usize;
                    // Display width, not bytes: "[✓]" is 5 bytes but 3 cells,
                    // so byte-based padding shifts checked rows out of column.
                    let name_len =
                        UnicodeWidthStr::width(prefix) + UnicodeWidthStr::width(name.as_str());
                    let value_len = UnicodeWidthStr::width(value.as_str());
                    let padding = terminal_width.saturating_sub(name_len + value_len + 1);

                    name_value_spans.push(Span::raw(" ".repeat(padding)));
                    name_value_spans.push(Span::styled(value.clone(), value_style));
                }

                lines.push(Line::from(name_value_spans));
                lines.push(Line::from(Span::styled(
                    format!("     {}", desc),
                    Style::default().fg(Color::DarkGray),
                )));

                global_idx += 1;
            }
        }

        lines.push(Line::from(""));

        let hints = if editing {
            vec![
                ("Left/Right", "change"),
                ("Space", "toggle"),
                ("Enter", "confirm"),
                ("Esc", "cancel"),
            ]
        } else {
            vec![
                ("j/k", "nav"),
                ("Space/Enter", "edit"),
                ("s", "save"),
                ("Esc", "close"),
            ]
        };
        lines.push(Self::hint_line(&hints));

        let visible_lines: Vec<Line> = lines
            .into_iter()
            .skip(scroll_offset)
            .take(inner_height + 2) // +2 for blank and help
            .collect();

        let (st_bc, st_tc) = if self.is_vibrant() {
            (Color::LightMagenta, Color::LightMagenta)
        } else {
            (Color::Cyan, Color::Yellow)
        };

        let title = if modified { "Settings *" } else { "Settings" };
        f.render_widget(
            Paragraph::new(Text::from(visible_lines))
                .block(self.overlay_block(title, st_bc, st_tc)),
            area,
        );
    }

    fn draw_image_protocol_overlay(
        &self,
        f: &mut Frame,
        selected: usize,
        draft: &crate::config::TuiConfig,
        modified: bool,
        current_terminal: &str,
        terminals: &[String],
    ) {
        let area = centered_rect(70, 60, f.area());
        self.settings_area.set(area);
        clear_overlay_area(f, area);
        self.set_mouse_list_rows(
            area,
            area.y.saturating_add(4),
            0,
            terminals.len().min(area.height.saturating_sub(6) as usize),
        );

        let mut lines = vec![
            Line::from(""),
            Line::from(vec![
                Span::styled("  Current terminal: ", Style::default().fg(Color::DarkGray)),
                Span::styled(
                    current_terminal,
                    Style::default()
                        .fg(Color::Cyan)
                        .add_modifier(Modifier::BOLD),
                ),
            ]),
            Line::from(""),
        ];

        for (i, term) in terminals.iter().enumerate() {
            let is_selected = i == selected;
            let is_current = term == current_terminal;
            let prefix = if is_selected { " \u{203a} " } else { "   " };
            let marker = if is_current { " *" } else { "" };

            let proto = draft
                .image_protocols
                .get(term)
                .copied()
                .unwrap_or(crate::config::ImageProtocol::Auto);

            let name_style = if is_selected {
                Style::default()
                    .fg(Color::Cyan)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(Color::Reset)
            };

            let value_str = format!("< {} >", proto.display_name());
            let value_style = if is_selected {
                Style::default()
                    .fg(Color::Yellow)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(Color::Green)
            };

            let terminal_width = area.width.saturating_sub(4) as usize;
            let name_with_marker = format!("{}{}{}", prefix, term, marker);
            let name_len = name_with_marker.len();
            let value_len = value_str.len();
            let padding = terminal_width.saturating_sub(name_len + value_len + 1);

            lines.push(Line::from(vec![
                Span::styled(prefix, name_style),
                Span::styled(term.as_str(), name_style),
                Span::styled(marker, Style::default().fg(Color::Yellow)),
                Span::raw(" ".repeat(padding)),
                Span::styled(value_str, value_style),
            ]));
        }

        lines.push(Line::from(""));
        lines.push(Self::hint_line(&[
            ("j/k", "nav"),
            ("Left/Right", "protocol"),
            ("s", "save"),
            ("Esc", "back"),
        ]));

        let (st_bc, st_tc) = if self.is_vibrant() {
            (Color::LightMagenta, Color::LightMagenta)
        } else {
            (Color::Cyan, Color::Yellow)
        };

        let title = if modified {
            "Image Protocol *"
        } else {
            "Image Protocol"
        };
        f.render_widget(
            Paragraph::new(Text::from(lines)).block(self.overlay_block(title, st_bc, st_tc)),
            area,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_custom_color_overlay(
        &self,
        f: &mut Frame,
        selected: usize,
        draft: &crate::config::TuiConfig,
        modified: bool,
        editing_rgb: bool,
        rgb_input: &str,
        rgb_component: usize,
    ) {
        let area = centered_rect(70, 70, f.area());
        self.settings_area.set(area);
        clear_overlay_area(f, area);
        self.set_mouse_list_rows(
            area,
            area.y.saturating_add(2),
            0,
            8usize.min(area.height.saturating_sub(4) as usize),
        );

        let colors = [
            ("Folder", draft.custom_colors.folder),
            ("Archive", draft.custom_colors.archive),
            ("Image", draft.custom_colors.image),
            ("Video", draft.custom_colors.video),
            ("Audio", draft.custom_colors.audio),
            ("Document", draft.custom_colors.document),
            ("Code", draft.custom_colors.code),
            ("Default", draft.custom_colors.default),
        ];

        let mut lines = vec![Line::from("")];

        for (i, (name, (r, g, b))) in colors.iter().enumerate() {
            let is_selected = i == selected;
            let prefix = if is_selected { " › " } else { "   " };

            let name_style = if is_selected {
                Style::default()
                    .fg(Color::Cyan)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(Color::Reset)
            };

            let color_preview = "███";
            let rgb_text = format!("R:{:3} G:{:3} B:{:3}", r, g, b);

            let mut spans = vec![
                Span::styled(prefix, name_style),
                Span::styled(format!("{:<12}", name), name_style),
                Span::styled(color_preview, Style::default().fg(Color::Rgb(*r, *g, *b))),
                Span::raw("  "),
                Span::styled(rgb_text, Style::default().fg(Color::DarkGray)),
            ];

            if is_selected && editing_rgb {
                let component_name = match rgb_component {
                    0 => "R",
                    1 => "G",
                    2 => "B",
                    _ => "?",
                };
                spans.push(Span::raw("  "));
                spans.push(Span::styled(
                    format!("  Editing {}: {}_", component_name, rgb_input),
                    Style::default()
                        .fg(Color::Yellow)
                        .add_modifier(Modifier::BOLD),
                ));
            }

            lines.push(Line::from(spans));
        }

        lines.push(Line::from(""));

        let hints: &[(&str, &str)] = if editing_rgb {
            &[("0-9", "input"), ("Enter", "confirm"), ("Esc", "cancel")]
        } else {
            &[
                ("j/k", "nav"),
                ("r/g/b", "edit RGB"),
                ("s", "save"),
                ("Esc", "back"),
            ]
        };
        lines.push(Self::hint_line(hints));

        let (st_bc, st_tc) = if self.is_vibrant() {
            (Color::LightMagenta, Color::LightMagenta)
        } else {
            (Color::Cyan, Color::Yellow)
        };

        let title = if modified {
            "Custom Colors *"
        } else {
            "Custom Colors"
        };
        f.render_widget(
            Paragraph::new(Text::from(lines)).block(self.overlay_block(title, st_bc, st_tc)),
            area,
        );
    }

    fn draw_share_prompt_overlay(&self, f: &mut Frame, grouped: bool, days: &str) {
        let area = self.prepare_overlay(f, 75, 35);
        let (bc, tc) = if self.is_vibrant() {
            (Color::LightCyan, Color::LightCyan)
        } else {
            (Color::Cyan, Color::LightBlue)
        };
        let lines = vec![
            Line::from(""),
            Line::from(Span::styled(
                format!(
                    "  {} • {}",
                    if grouped {
                        "One link for the entire cart"
                    } else {
                        "One link per cart item"
                    },
                    if days.is_empty() {
                        "permanent".to_owned()
                    } else {
                        format!("expires in {days} days")
                    }
                ),
                Style::default().fg(Color::Reset),
            )),
            Line::from(""),
            Self::hint_line(&[
                ("g", "toggle grouping"),
                ("0–9/Backspace", "expiry days"),
                ("i", "file status"),
            ]),
            Self::hint_line(&[
                ("p", "public share"),
                ("P", "with password"),
                ("Esc", "cancel"),
            ]),
        ];
        f.render_widget(
            Paragraph::new(Text::from(lines)).block(self.overlay_block("Create Share", bc, tc)),
            area,
        );
    }

    fn draw_share_created_view(&self, f: &mut Frame, shares: &[(String, String, String)]) {
        if shares.is_empty() {
            return;
        }
        let (bc_top, tc_top) = if self.is_vibrant() {
            (Color::LightCyan, Color::LightCyan)
        } else {
            (Color::Cyan, Color::LightBlue)
        };
        let frame = f.area();
        let card_w = (frame.width * 65 / 100)
            .max(30)
            .min(frame.width.saturating_sub(4));
        let card_h = 8u16;

        for (i, (title, url, pass_code)) in shares.iter().enumerate() {
            let ox = (i as u16) * 3;
            let oy = i as u16;
            let area = Rect {
                x: 2 + ox,
                y: 1 + oy,
                width: card_w.min(frame.width.saturating_sub(2 + ox)),
                height: card_h,
            };
            clear_overlay_area(f, area);

            let is_top = i == shares.len() - 1;
            let (bc, tc) = if is_top {
                (bc_top, tc_top)
            } else {
                (Color::DarkGray, Color::DarkGray)
            };

            let name_max = area.width.saturating_sub(4) as usize;
            let mut lines = vec![Line::from("")];
            lines.push(Line::from(vec![
                Span::raw("  "),
                Span::styled(
                    truncate_name(url, name_max),
                    Style::default().fg(if is_top {
                        Color::Reset
                    } else {
                        Color::DarkGray
                    }),
                ),
            ]));
            if !pass_code.is_empty() {
                lines.push(Line::from(vec![
                    Span::raw("  Password: "),
                    Span::styled(
                        pass_code.clone(),
                        Style::default().fg(if is_top {
                            Color::Yellow
                        } else {
                            Color::DarkGray
                        }),
                    ),
                ]));
            } else {
                lines.push(Line::from(""));
            }
            lines.push(Line::from(""));
            if is_top {
                lines.push(Self::hint_line(&[
                    ("y", "copy URL"),
                    ("Esc", "close"),
                    ("Ctrl+Esc", "close all"),
                ]));
            }

            let card_title = format!("Share: {}", truncate_name(title, 30));
            f.render_widget(
                Paragraph::new(Text::from(lines)).block(self.overlay_block(&card_title, bc, tc)),
                area,
            );
        }
    }

    fn draw_my_shares_view(
        &self,
        f: &mut Frame,
        shares: &[crate::pikpak::MyShare],
        selected: usize,
        confirm_delete: Option<&str>,
    ) {
        let (bc, tc) = if self.is_vibrant() {
            (Color::LightCyan, Color::LightCyan)
        } else {
            (Color::Cyan, Color::LightBlue)
        };

        let (main_area, help_bar_area) = self.layout_with_help_bar(f.area());

        if shares.is_empty() {
            let lines = vec![
                Line::from(""),
                widgets::empty_state_line("No shares found."),
                Line::from(""),
                Self::hint_line(&[("r", "refresh"), ("Esc", "back")]),
            ];
            f.render_widget(
                Paragraph::new(Text::from(lines)).block(
                    self.styled_block()
                        .title(Span::styled(" My Shares ", Style::default().fg(tc)))
                        .border_style(Style::default().fg(bc)),
                ),
                main_area,
            );
        } else {
            let panes = Layout::default()
                .direction(Direction::Horizontal)
                .constraints([Constraint::Percentage(38), Constraint::Percentage(62)])
                .split(main_area);
            let list_area = panes[0];
            let detail_area = panes[1];

            let list_title = format!(" My Shares ({}) ", shares.len());
            const BADGE_W: u16 = 20;
            const PREFIX_W: u16 = 3;
            let name_col = list_area.width.saturating_sub(PREFIX_W + BADGE_W + 2) as usize;
            let usable = list_area.height.saturating_sub(3) as usize;
            let scroll_offset = widgets::scroll_offset(selected, usable);
            self.set_mouse_list_rows(
                list_area,
                list_area.y.saturating_add(2),
                scroll_offset,
                shares.len().saturating_sub(scroll_offset).min(usable),
            );

            let mut list_lines = vec![Line::from("")];
            for (i, share) in shares.iter().enumerate().skip(scroll_offset).take(usable) {
                let is_sel = i == selected;
                let prefix = if is_sel { " \u{203a} " } else { "   " };
                let name_style = if is_sel {
                    Style::default()
                        .fg(Color::Cyan)
                        .add_modifier(Modifier::BOLD)
                } else {
                    Style::default().fg(Color::Reset)
                };
                let is_pw = share_is_password(share);
                let (type_str, type_color) = if is_pw {
                    ("private  ", Color::Yellow)
                } else {
                    ("public   ", Color::Green)
                };
                let expiry_str = share_expiry_label(&share.expiration_days);
                let expiry_color = share_expiry_color(&share.expiration_days);

                let title = truncate_name(&share.title, name_col);
                let pad = " ".repeat(
                    name_col.saturating_sub(unicode_width::UnicodeWidthStr::width(title.as_str()))
                        + 2,
                );

                list_lines.push(Line::from(vec![
                    Span::styled(prefix, name_style),
                    Span::styled(title, name_style),
                    Span::styled(pad, Style::default()),
                    Span::styled(type_str, Style::default().fg(type_color)),
                    Span::styled(expiry_str, Style::default().fg(expiry_color)),
                ]));
            }

            if shares.len() > scroll_offset + usable {
                let n = shares.len() - scroll_offset - usable;
                list_lines.push(Line::from(Span::styled(
                    format!("  +{} more", n),
                    Style::default().fg(Color::DarkGray),
                )));
            }

            if confirm_delete.is_some() {
                list_lines.push(Line::from(""));
                list_lines.push(Line::from(vec![
                    Span::styled(
                        "  Delete? ",
                        Style::default().fg(Color::Red).add_modifier(Modifier::BOLD),
                    ),
                    Span::styled(
                        "y",
                        Style::default()
                            .fg(Color::White)
                            .add_modifier(Modifier::BOLD),
                    ),
                    Span::styled(" yes  ", Style::default().fg(Color::DarkGray)),
                    Span::styled(
                        "n",
                        Style::default()
                            .fg(Color::White)
                            .add_modifier(Modifier::BOLD),
                    ),
                    Span::styled("/Esc no", Style::default().fg(Color::DarkGray)),
                ]));
            }

            f.render_widget(
                Paragraph::new(Text::from(list_lines)).block(
                    self.styled_block()
                        .title(Span::styled(list_title, Style::default().fg(tc)))
                        .border_style(Style::default().fg(bc)),
                ),
                list_area,
            );

            let detail_lines = if let Some(share) = shares.get(selected) {
                share_detail_lines(share, detail_area.width)
            } else {
                vec![Line::from("")]
            };
            f.render_widget(
                Paragraph::new(Text::from(detail_lines)).block(
                    self.styled_block()
                        .title(Span::styled(
                            " Detail ",
                            Style::default().fg(Color::DarkGray),
                        ))
                        .border_style(Style::default().fg(Color::DarkGray)),
                ),
                detail_area,
            );
        }

        if let Some(bar_area) = help_bar_area {
            let pairs = self.help_pairs();
            let mut spans = vec![Span::raw(" ")];
            spans.extend(Self::styled_help_spans(&pairs));
            f.render_widget(Paragraph::new(Line::from(spans)), bar_area);
        }
    }
}

fn share_is_password(share: &crate::pikpak::MyShare) -> bool {
    !share.pass_code.is_empty() || share.share_to.contains("encrypted")
}

fn share_expiry_label(days: &str) -> String {
    match days {
        "" | "-1" | "0" => "permanent".to_string(),
        d => {
            let n = d.parse::<i64>().unwrap_or(0);
            format!("{} days", n)
        }
    }
}

fn share_expiry_color(days: &str) -> Color {
    match days {
        "" | "-1" | "0" => Color::Green,
        d => match d.parse::<i64>().unwrap_or(99) {
            n if n <= 3 => Color::Red,
            n if n <= 7 => Color::Yellow,
            _ => Color::DarkGray,
        },
    }
}

fn share_detail_lines(share: &crate::pikpak::MyShare, width: u16) -> Vec<Line<'static>> {
    let label = Style::default().fg(Color::DarkGray);
    let value = Style::default().fg(Color::Reset);
    let url_max = width.saturating_sub(14) as usize;

    let is_pw = share_is_password(share);
    let type_str = if is_pw { "private" } else { "public" }.to_string();
    let type_color = if is_pw { Color::Yellow } else { Color::Green };

    let expiry_str = share_expiry_label(&share.expiration_days);
    let expiry_color = share_expiry_color(&share.expiration_days);

    let date = share
        .create_time
        .get(..10)
        .unwrap_or(share.create_time.as_str())
        .to_string();
    let views = share.view_count.parse::<u64>().unwrap_or(0);
    let saves = share.restore_count.parse::<u64>().unwrap_or(0);
    let files = share.file_num.parse::<u64>().unwrap_or(0);

    let mut lines: Vec<Line<'static>> = vec![Line::from("")];

    lines.push(Line::from(vec![
        Span::styled("  Title   ", label),
        Span::styled(share.title.clone(), value.add_modifier(Modifier::BOLD)),
    ]));
    lines.push(Line::from(""));

    lines.push(Line::from(vec![
        Span::styled("  URL     ", label),
        Span::styled(
            truncate_name(&share.share_url, url_max),
            Style::default().fg(Color::Cyan),
        ),
    ]));
    lines.push(Line::from(""));

    lines.push(Line::from(vec![
        Span::styled("  Type    ", label),
        Span::styled(type_str, Style::default().fg(type_color)),
        Span::styled("   Expiry  ", label),
        Span::styled(expiry_str, Style::default().fg(expiry_color)),
    ]));

    if is_pw && !share.pass_code.is_empty() {
        lines.push(Line::from(vec![
            Span::styled("  Pass    ", label),
            Span::styled(
                share.pass_code.clone(),
                Style::default()
                    .fg(Color::Yellow)
                    .add_modifier(Modifier::BOLD),
            ),
        ]));
    }

    lines.push(Line::from(vec![
        Span::styled("  Created ", label),
        Span::styled(date, Style::default().fg(Color::Blue)),
    ]));
    lines.push(Line::from(""));

    let stats = format!("{}   saves {}   files {}", views, saves, files);
    lines.push(Line::from(vec![
        Span::styled("  Views   ", label),
        Span::styled(stats, value),
    ]));
    lines.push(Line::from(""));

    lines.push(Line::from(vec![
        Span::styled("  ID      ", label),
        Span::styled(share.share_id.clone(), Style::default().fg(Color::DarkGray)),
    ]));

    lines
}

/// Width of the help overlay, capped by the actual terminal. The previous
/// minimum of 44 columns could produce a rectangle wider than a small terminal.
fn help_sheet_width(terminal_width: u16) -> u16 {
    terminal_width
        .saturating_sub(4)
        .clamp(44, 132)
        .min(terminal_width)
}

/// Number of help columns that can preserve the key plus a readable
/// description. Short terminals can scroll, so readability wins over forcing
/// more columns into the viewport.
fn help_column_count(inner_width: usize, section_count: usize, key_width: usize) -> usize {
    if section_count == 0 {
        return 0;
    }
    let min_column_width = key_width + 2 + if inner_width >= 56 { 18 } else { 12 };
    (inner_width / min_column_width).max(1).min(section_count)
}

fn help_column_widths(inner_width: usize, column_count: usize) -> Vec<usize> {
    if column_count == 0 {
        return Vec::new();
    }
    let base = inner_width / column_count;
    let remainder = inner_width % column_count;
    (0..column_count)
        .map(|idx| base + usize::from(idx < remainder))
        .collect()
}

/// Greedily put each section into the currently shortest column. Sections
/// remain ordered within each column, while stacked layouts stay compact.
fn balanced_help_columns(section_heights: &[usize], column_count: usize) -> Vec<Vec<usize>> {
    if section_heights.is_empty() || column_count == 0 {
        return Vec::new();
    }
    let column_count = column_count.min(section_heights.len());
    let mut columns = vec![Vec::new(); column_count];
    let mut heights = vec![0usize; column_count];

    for (section_idx, &height) in section_heights.iter().enumerate() {
        let column_idx = heights
            .iter()
            .enumerate()
            .min_by_key(|(idx, height)| (**height, *idx))
            .map(|(idx, _)| idx)
            .unwrap_or(0);
        if !columns[column_idx].is_empty() {
            heights[column_idx] += 1;
        }
        columns[column_idx].push(section_idx);
        heights[column_idx] += height;
    }
    columns
}

/// Format one help item as two styled parts whose concatenation occupies
/// exactly `column_width` display cells, including Unicode-wide text and very
/// narrow fallback layouts.
fn help_item_parts(
    prefix: &str,
    key: &str,
    description: &str,
    key_width: usize,
    column_width: usize,
) -> (String, String) {
    use unicode_width::UnicodeWidthStr;

    let prefix_width = UnicodeWidthStr::width(prefix).min(column_width);
    let mut key_part = pad_to_width(prefix, prefix_width);
    let remaining = column_width.saturating_sub(prefix_width);
    let key_area_width = (key_width + 1).min(remaining);
    if key_area_width > 0 {
        key_part.push_str(&pad_to_width(key, key_area_width.saturating_sub(1)));
        key_part.push(' ');
    }

    let used = UnicodeWidthStr::width(key_part.as_str()).min(column_width);
    let description_area_width = column_width.saturating_sub(used);
    let description_part = if description_area_width == 0 {
        String::new()
    } else {
        format!(
            "{} ",
            pad_to_width(description, description_area_width.saturating_sub(1))
        )
    };

    (key_part, description_part)
}

pub(super) fn clear_overlay_area(f: &mut Frame, area: ratatui::layout::Rect) {
    let full = f.area();
    let extended = ratatui::layout::Rect {
        x: area.x.saturating_sub(1),
        y: area.y,
        width: area.width + if area.x > 0 { 2 } else { 1 },
        height: area.height,
    };
    f.render_widget(Clear, extended.intersection(full));
}

fn wrap_labeled_field<'a>(
    label: &'a str,
    value: &'a str,
    label_style: Style,
    value_style: Style,
    total_width: usize,
) -> Vec<Line<'a>> {
    use unicode_width::UnicodeWidthChar;

    let label_w: usize = label
        .chars()
        .map(|c| UnicodeWidthChar::width(c).unwrap_or(0))
        .sum();
    let first_line_budget = total_width.saturating_sub(label_w);
    if first_line_budget == 0 {
        return vec![Line::from(vec![
            Span::styled(label, label_style),
            Span::styled(value, value_style),
        ])];
    }

    let cont_budget = total_width.saturating_sub(label_w);
    let mut segments: Vec<String> = Vec::new();
    let mut current = String::new();
    let mut current_w: usize = 0;
    let mut first = true;
    let mut last_break: Option<(usize, usize)> = None;

    for ch in value.chars() {
        let ch_w = UnicodeWidthChar::width(ch).unwrap_or(0);
        let budget = if first {
            first_line_budget
        } else {
            cont_budget
        };

        if current_w + ch_w > budget && !current.is_empty() {
            if let Some((brk_byte, _)) = last_break {
                if brk_byte < current.len() {
                    let remainder = current[brk_byte..].to_string();
                    current.truncate(brk_byte);
                    segments.push(current.trim_end().to_string());
                    current = remainder.trim_start().to_string();
                    current_w = current
                        .chars()
                        .map(|c| UnicodeWidthChar::width(c).unwrap_or(0))
                        .sum();
                } else {
                    segments.push(std::mem::take(&mut current));
                    current_w = 0;
                }
            } else {
                segments.push(std::mem::take(&mut current));
                current_w = 0;
            }
            last_break = None;
            if first {
                first = false;
            }
            let new_budget = if first {
                first_line_budget
            } else {
                cont_budget
            };
            if current_w + ch_w > new_budget && !current.is_empty() {
                segments.push(std::mem::take(&mut current));
                current_w = 0;
                last_break = None;
            }
        }

        if ch == ' ' {
            current.push(ch);
            current_w += ch_w;
            last_break = Some((current.len(), current_w));
        } else if ch_w >= 2 {
            last_break = Some((current.len(), current_w));
            current.push(ch);
            current_w += ch_w;
        } else {
            current.push(ch);
            current_w += ch_w;
        }
    }
    if !current.is_empty() {
        segments.push(current);
    }

    let indent: String = " ".repeat(label_w);
    let mut result = Vec::with_capacity(segments.len());
    for (i, seg) in segments.into_iter().enumerate() {
        if i == 0 {
            result.push(Line::from(vec![
                Span::styled(label, label_style),
                Span::styled(seg, value_style),
            ]));
        } else {
            result.push(Line::from(vec![
                Span::raw(indent.clone()),
                Span::styled(seg, value_style),
            ]));
        }
    }
    if result.is_empty() {
        result.push(Line::from(Span::styled(label, label_style)));
    }
    result
}

/// Build a large ⚠ warning triangle using block characters.
///
/// Design (█=yellow, inner=black-on-yellow):
/// ```text
///          ▄▄               row 0  tip
///         ▄██▄              row 1
///        ▄█  █▄             row 2  inner 2
///       ▄█ ██ █▄            row 3  inner 4  "!" bar
///      ▄█  ██  █▄           row 4  inner 6  "!" bar
///     ▄█   ██   █▄          row 5  inner 8  "!" bar
///    ▄█          █▄         row 6  inner 10  gap
///   ▄█     ██     █▄        row 7  inner 12  dot
///   ████████████████        row 8  base
/// ```
fn warn_triangle_lines() -> Vec<Line<'static>> {
    let w = Style::default()
        .fg(Color::Yellow)
        .add_modifier(Modifier::BOLD);
    let bg = Style::default().fg(Color::Black).bg(Color::Yellow);

    let row = |pad: usize, inner: Vec<Span<'static>>| -> Line<'static> {
        let mut spans = vec![Span::styled(" ".repeat(pad), Style::default())];
        spans.push(Span::styled("\u{2584}\u{2588}", w)); // ▄█
        spans.extend(inner);
        spans.push(Span::styled("\u{2588}\u{2584}", w)); // █▄
        Line::from(spans)
    };

    let bang = |width: usize| -> Vec<Span<'static>> {
        let side = (width - 2) / 2;
        vec![Span::styled(
            format!("{}\u{2588}\u{2588}{}", " ".repeat(side), " ".repeat(side)),
            bg,
        )]
    };

    let gap = |width: usize| -> Vec<Span<'static>> { vec![Span::styled(" ".repeat(width), bg)] };

    vec![
        Line::from(Span::styled(
            format!("{}\u{2584}\u{2584}", " ".repeat(10)),
            w,
        )),
        Line::from(Span::styled(
            format!("{}\u{2584}\u{2588}\u{2588}\u{2584}", " ".repeat(9)),
            w,
        )),
        row(8, gap(2)),
        row(7, bang(4)),
        row(6, bang(6)),
        row(5, bang(8)),
        row(4, gap(10)),
        row(3, bang(12)),
        Line::from(Span::styled(
            format!("{}{}", " ".repeat(3), "\u{2588}".repeat(16)),
            w,
        )),
    ]
}

/// Map a base color to its vibrant (light) variant.
fn vibrant(c: Color) -> Color {
    match c {
        Color::Red => Color::LightRed,
        Color::Green => Color::LightGreen,
        Color::Yellow => Color::LightYellow,
        Color::Blue => Color::LightBlue,
        Color::Cyan => Color::LightCyan,
        Color::Magenta => Color::LightMagenta,
        other => other,
    }
}

#[cfg(test)]
mod help_layout_tests {
    use super::{
        App, InputMode, balanced_help_columns, help_column_count, help_column_widths,
        help_item_parts, help_sheet_width,
    };
    use crate::{config::TuiConfig, pikpak::PikPak};
    use crossterm::event::{KeyCode, KeyModifiers};
    use ratatui::{Terminal, backend::TestBackend};
    use unicode_width::UnicodeWidthStr;

    fn rendered_help(width: u16, height: u16) -> String {
        let mut app = App::new_login(PikPak::new().unwrap(), None, TuiConfig::default());
        app.show_help_sheet = true;
        let backend = TestBackend::new(width, height);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal.draw(|frame| app.draw_help_sheet(frame)).unwrap();
        terminal
            .backend()
            .buffer()
            .content
            .iter()
            .map(|cell| cell.symbol())
            .collect()
    }

    #[test]
    fn help_sheet_never_exceeds_a_narrow_terminal() {
        for terminal_width in [0, 1, 20, 40, 44, 100] {
            assert!(help_sheet_width(terminal_width) <= terminal_width);
        }
        assert_eq!(help_sheet_width(40), 40);
        assert_eq!(help_sheet_width(100), 96);
    }

    #[test]
    fn narrow_help_uses_fewer_columns_before_descriptions_collapse() {
        assert_eq!(help_column_count(90, 3, 8), 3);
        assert_eq!(help_column_count(44, 3, 8), 2);
        assert_eq!(help_column_count(38, 3, 8), 1);
        assert_eq!(help_column_count(30, 3, 8), 1);
        assert_eq!(help_column_count(17, 3, 8), 1);
    }

    #[test]
    fn fifty_column_help_keeps_action_descriptions_readable() {
        let rendered = rendered_help(50, 16);
        assert!(rendered.contains("Move down"), "{rendered}");
        assert!(rendered.contains("Copy"), "{rendered}");
        assert!(rendered.contains("close"), "{rendered}");
    }

    #[test]
    fn recent_operation_status_is_visible_without_opening_logs() {
        let mut app = App::new_login(PikPak::new().unwrap(), None, TuiConfig::default());
        app.push_log("Upload failed: timeout".to_string());
        let backend = TestBackend::new(80, 24);
        let mut terminal = Terminal::new(backend).unwrap();

        terminal.draw(|frame| app.draw_main(frame)).unwrap();
        let rendered: String = terminal
            .backend()
            .buffer()
            .content
            .iter()
            .map(|cell| cell.symbol())
            .collect();

        assert!(rendered.contains("Upload failed: timeout"), "{rendered}");
        assert!(rendered.contains("Error"), "{rendered}");
    }

    #[test]
    fn action_menu_renders_discoverable_labels_and_shortcuts() {
        let mut app = App::new_login(PikPak::new().unwrap(), None, TuiConfig::default());
        app.input = InputMode::ActionMenu { selected: 0 };
        let backend = TestBackend::new(80, 28);
        let mut terminal = Terminal::new(backend).unwrap();

        terminal.draw(|frame| app.draw(frame)).unwrap();
        let rendered: String = terminal
            .backend()
            .buffer()
            .content
            .iter()
            .map(|cell| cell.symbol())
            .collect();

        assert!(rendered.contains("Actions"), "{rendered}");
        assert!(rendered.contains("Open folder / play video"), "{rendered}");
        assert!(rendered.contains("Enter"), "{rendered}");
    }

    #[test]
    fn help_columns_use_every_available_display_cell() {
        let widths = help_column_widths(89, 3);
        assert_eq!(widths.iter().sum::<usize>(), 89);
        assert!(widths.iter().max().unwrap() - widths.iter().min().unwrap() <= 1);
    }

    #[test]
    fn unicode_help_item_is_exactly_one_column_wide() {
        let (key, desc) = help_item_parts(" ", "快捷键", "移动到父目录", 8, 20);
        assert_eq!(UnicodeWidthStr::width(format!("{key}{desc}").as_str()), 20);

        let (key, desc) = help_item_parts(" ", "快捷键", "移动", 8, 6);
        assert_eq!(UnicodeWidthStr::width(format!("{key}{desc}").as_str()), 6);
    }

    #[test]
    fn stacked_sections_are_assigned_to_the_shortest_column() {
        assert_eq!(
            balanced_help_columns(&[15, 9, 11], 2),
            vec![vec![0], vec![1, 2]]
        );
    }

    #[test]
    fn short_narrow_help_keeps_the_close_hint_visible() {
        let rendered = rendered_help(20, 8);

        assert!(
            rendered.contains("close"),
            "close hint was clipped:\n{rendered}"
        );
    }

    #[test]
    fn short_help_can_scroll_to_the_last_action() {
        let mut app = App::new_login(PikPak::new().unwrap(), None, TuiConfig::default());
        app.show_help_sheet = true;
        let backend = TestBackend::new(20, 8);
        let mut terminal = Terminal::new(backend).unwrap();

        terminal.draw(|frame| app.draw_help_sheet(frame)).unwrap();
        assert!(app.help_scroll_max.get() > 0);
        app.handle_key(KeyCode::End, KeyModifiers::NONE).unwrap();
        terminal.draw(|frame| app.draw_help_sheet(frame)).unwrap();
        let rendered: String = terminal
            .backend()
            .buffer()
            .content
            .iter()
            .map(|cell| cell.symbol())
            .collect();

        assert!(
            rendered.contains("Quit"),
            "last action was unreachable:\n{rendered}"
        );
        assert!(
            rendered.contains("close"),
            "close hint disappeared:\n{rendered}"
        );
    }

    #[test]
    fn scroll_key_closes_help_when_the_sheet_does_not_need_scrolling() {
        let mut app = App::new_login(PikPak::new().unwrap(), None, TuiConfig::default());
        app.show_help_sheet = true;
        let backend = TestBackend::new(100, 40);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal.draw(|frame| app.draw_help_sheet(frame)).unwrap();
        assert_eq!(app.help_scroll_max.get(), 0);

        app.handle_key(KeyCode::Down, KeyModifiers::NONE).unwrap();

        assert!(!app.show_help_sheet);
    }
}
