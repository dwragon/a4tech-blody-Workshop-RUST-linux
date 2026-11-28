//! Painting of the shared view model with `ratatui`.
//!
//! [`draw`] is the only function the event loop needs; [`snapshot`] renders the
//! same frame into a string through `TestBackend`, which is how the TUI is
//! tested and how `--snapshot` produces documentation screenshots without a
//! terminal.

use ratatui::backend::TestBackend;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Clear, List, ListItem, ListState, Padding, Paragraph, Tabs, Wrap};
use ratatui::{Frame, Terminal};

use p91_ui::{App, Key, Level, Mode, Prompt, RowKind, Screen, ScreenView, Status};

/// Status colours.
const ERROR: Color = Color::LightRed;
const OK: Color = Color::LightGreen;
const BUSY: Color = Color::Yellow;

/// Draw one frame of `app`.
pub fn draw(app: &App, frame: &mut Frame) {
    let view = app.view();
    let area = frame.area();
    let chunks = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Min(6),
        Constraint::Length(2),
    ])
    .split(area);

    draw_tabs(app, frame, chunks[0]);
    draw_subtitle(app, &view, frame, chunks[1]);

    let body = if area.width >= 96 {
        Layout::horizontal([Constraint::Percentage(58), Constraint::Percentage(42)])
            .split(chunks[2])
    } else {
        Layout::vertical([Constraint::Percentage(58), Constraint::Percentage(42)]).split(chunks[2])
    };
    draw_rows(app, &view, frame, body[0]);
    draw_details(app, &view, frame, body[1]);
    draw_status(app, frame, chunks[3]);

    match &app.mode {
        Mode::Browse => {}
        Mode::Help => draw_help(app, frame, area),
        Mode::Prompt(prompt) => draw_prompt(prompt, frame, area),
    }
}

fn draw_tabs(app: &App, frame: &mut Frame, area: Rect) {
    let titles: Vec<Line> = Screen::ALL
        .iter()
        .map(|screen| Line::from(screen.title(app.lang)))
        .collect();
    let tabs = Tabs::new(titles)
        .select(app.screen.index())
        .divider("│")
        .style(Style::new().fg(Color::Gray))
        .highlight_style(
            Style::new()
                .fg(Color::Black)
                .bg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        );
    frame.render_widget(tabs, area);
}

fn draw_subtitle(app: &App, view: &ScreenView, frame: &mut Frame, area: Rect) {
    let line = Line::from(vec![
        Span::styled(
            view.subtitle.clone(),
            Style::new()
                .fg(Color::DarkGray)
                .add_modifier(Modifier::ITALIC),
        ),
        Span::raw("  "),
        Span::styled(app.diverged_badge(), Style::new().fg(badge_color(app))),
    ]);
    frame.render_widget(Paragraph::new(line), area);
}

fn badge_color(app: &App) -> Color {
    match app.diverged() {
        Some(true) => ERROR,
        Some(false) => OK,
        None => Color::DarkGray,
    }
}

fn draw_rows(app: &App, view: &ScreenView, frame: &mut Frame, area: Rect) {
    let rows = &view.rows;
    let label_width = rows
        .iter()
        .map(|row| row.label.chars().count())
        .max()
        .unwrap_or(8)
        .clamp(8, 28);
    let items: Vec<ListItem> = rows
        .iter()
        .map(|row| {
            let label_style = if row.enabled {
                Style::new()
            } else {
                Style::new().fg(Color::DarkGray)
            };
            let value = match &row.kind {
                RowKind::Number { .. } | RowKind::Choice { .. } | RowKind::Toggle { .. } => {
                    format!("‹ {} ›", row.value)
                }
                RowKind::Action { enabled } => {
                    if row.value.is_empty() {
                        if *enabled {
                            String::from("↵")
                        } else {
                            String::from("×")
                        }
                    } else {
                        row.value.clone()
                    }
                }
                RowKind::Info => row.value.clone(),
            };
            let value_style = match &row.kind {
                RowKind::Number { .. } => Style::new().fg(Color::LightCyan),
                RowKind::Choice { .. } => Style::new().fg(Color::LightGreen),
                RowKind::Toggle { .. } => Style::new().fg(Color::LightYellow),
                RowKind::Action { .. } => Style::new().fg(Color::Cyan),
                RowKind::Info => Style::new().fg(Color::Gray),
            };
            ListItem::new(Line::from(vec![
                Span::styled(pad(&row.label, label_width), label_style),
                Span::raw("  "),
                Span::styled(value, value_style),
            ]))
        })
        .collect();

    let title = format!(" {} {}/{} ", view.title, app.cursor + 1, rows.len());
    let list = List::new(items)
        .block(Block::bordered().title(title))
        .highlight_symbol("▶ ")
        .highlight_style(
            Style::new()
                .add_modifier(Modifier::REVERSED)
                .add_modifier(Modifier::BOLD),
        );
    let mut state = ListState::default();
    if !rows.is_empty() {
        state.select(Some(app.cursor.min(rows.len() - 1)));
    }
    frame.render_stateful_widget(list, area, &mut state);
}

fn pad(text: &str, width: usize) -> String {
    let mut out: String = text.chars().take(width).collect();
    while out.chars().count() < width {
        out.push(' ');
    }
    out
}

fn draw_details(app: &App, view: &ScreenView, frame: &mut Frame, area: Rect) {
    let mut lines: Vec<Line> = Vec::new();
    match view.row(app.cursor) {
        Some(row) => {
            lines.push(Line::from(vec![
                Span::styled(
                    format!("{}: ", row.label),
                    Style::new().add_modifier(Modifier::BOLD),
                ),
                Span::styled(row.value.clone(), Style::new().fg(Color::LightCyan)),
            ]));
            if !row.detail.is_empty() {
                for text in row.detail.lines() {
                    lines.push(Line::from(Span::styled(
                        text.to_owned(),
                        Style::new().fg(Color::Gray),
                    )));
                }
            }
        }
        None => lines.push(Line::from(Key::NoneYet.text(app.lang))),
    }

    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        format!(
            "draft: {} dpi · mode {} · profile {}",
            app.draft.state.sensitivity.dpi,
            app.draft.state.sensitivity.mode,
            app.draft.state.active_profile
        ),
        Style::new().fg(Color::Gray),
    )));
    if let Some(expected) = &app.expected_magic {
        let device = app
            .device_magic
            .clone()
            .unwrap_or_else(|| Key::Unknown.text(app.lang).to_owned());
        lines.push(Line::from(Span::styled(
            format!("magic (draft): {expected}"),
            Style::new().fg(Color::DarkGray),
        )));
        lines.push(Line::from(Span::styled(
            format!("magic (mouse): {device}"),
            Style::new().fg(Color::DarkGray),
        )));
    }

    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        Key::ActivityTitle.text(app.lang).to_owned(),
        Style::new().add_modifier(Modifier::BOLD),
    )));
    if app.log.is_empty() {
        lines.push(Line::from(Span::styled(
            Key::NoneYet.text(app.lang),
            Style::new().fg(Color::DarkGray),
        )));
    }
    for entry in app.log_tail(6) {
        let (marker, color) = match entry.level {
            Level::Info => ("·", Color::Gray),
            Level::Ok => ("✓", OK),
            Level::Error => ("✗", ERROR),
        };
        lines.push(Line::from(Span::styled(
            format!("{marker} {}", entry.text),
            Style::new().fg(color),
        )));
    }

    let paragraph = Paragraph::new(lines)
        .block(
            Block::bordered()
                .padding(Padding::horizontal(1))
                .title(format!(" {} ", Key::DetailsTitle.text(app.lang))),
        )
        .wrap(Wrap { trim: false });
    frame.render_widget(paragraph, area);
}

fn draw_status(app: &App, frame: &mut Frame, area: Rect) {
    let chunks = Layout::vertical([Constraint::Length(1), Constraint::Length(1)]).split(area);
    let connection = if app.offline {
        Key::OfflineBadge
    } else if app.card.is_some() {
        Key::ConnectedBadge
    } else {
        Key::Unknown
    };
    let status_style = match &app.status {
        Status::Error(_) => Style::new().fg(ERROR).add_modifier(Modifier::BOLD),
        Status::Busy => Style::new().fg(BUSY),
        Status::Ok(_) => Style::new().fg(OK),
        Status::Ready => Style::new().fg(Color::Gray),
    };
    let line = Line::from(vec![
        Span::styled(
            format!(" {} ", connection.text(app.lang)),
            Style::new().fg(Color::Black).bg(Color::Gray),
        ),
        Span::raw(" "),
        Span::styled(
            format!(" {} ", app.diverged_badge()),
            Style::new().fg(badge_color(app)),
        ),
        Span::raw("  "),
        Span::styled(app.status.text(app.lang), status_style),
    ]);
    frame.render_widget(Paragraph::new(line), chunks[0]);

    let hint = if matches!(app.mode, Mode::Prompt(_)) {
        Key::HintPrompt
    } else if app.screen == Screen::Log {
        Key::HintLog
    } else if area.width < 120 {
        Key::HintBrowseShort
    } else {
        Key::HintBrowse
    };
    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(
            hint.text(app.lang),
            Style::new().fg(Color::DarkGray),
        ))),
        chunks[1],
    );
}

fn draw_help(app: &App, frame: &mut Frame, area: Rect) {
    let box_area = centered(area, 68, 20);
    frame.render_widget(Clear, box_area);
    let paragraph = Paragraph::new(Key::HelpBody.text(app.lang))
        .block(
            Block::bordered()
                .padding(Padding::horizontal(1))
                .title(format!(" {} ", Key::HelpTitle.text(app.lang)))
                .title_bottom(Line::from(Key::HintHelp.text(app.lang)).centered()),
        )
        .wrap(Wrap { trim: false });
    frame.render_widget(paragraph, box_area);
}

fn draw_prompt(prompt: &Prompt, frame: &mut Frame, area: Rect) {
    let box_area = centered(area, 64, 7);
    frame.render_widget(Clear, box_area);
    let lines = vec![
        Line::from(vec![
            Span::raw(prompt.buffer.clone()),
            Span::styled("▏", Style::new().add_modifier(Modifier::SLOW_BLINK)),
        ]),
        Line::from(Span::styled(
            prompt.hint.clone(),
            Style::new().fg(Color::DarkGray),
        )),
    ];
    let paragraph = Paragraph::new(lines).block(
        Block::bordered()
            .padding(Padding::horizontal(1))
            .title(format!(" {} ", prompt.title)),
    );
    frame.render_widget(paragraph, box_area);
}

fn centered(area: Rect, width: u16, height: u16) -> Rect {
    let width = width.min(area.width);
    let height = height.min(area.height);
    Rect::new(
        area.x + (area.width - width) / 2,
        area.y + (area.height - height) / 2,
        width,
        height,
    )
}

/// Render one frame into a string (used by `--snapshot` and the tests).
pub fn snapshot(app: &App, width: u16, height: u16) -> String {
    let backend = TestBackend::new(width, height);
    let mut terminal = Terminal::new(backend).expect("in-memory terminal");
    terminal
        .draw(|frame| draw(app, frame))
        .expect("one frame is always drawable");
    let buffer = terminal.backend().buffer();
    let mut out = String::new();
    for row in buffer.content().chunks(width as usize) {
        for cell in row {
            out.push_str(cell.symbol());
        }
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use p91_ui::{Action, Lang, OfflineBackend, RowId};

    fn sample(lang: Lang) -> (App, OfflineBackend) {
        let mut backend = OfflineBackend::new();
        let app = App::start(lang, 1.0, &mut backend);
        (app, backend)
    }

    #[test]
    fn the_device_screen_shows_the_card_and_the_actions() {
        let (app, _backend) = sample(Lang::En);
        let text = snapshot(&app, 100, 30);
        for needle in [
            "Device",
            "Bloody P91",
            "B97B588E",
            "DPI",
            "Apply to mouse",
            "offline preview",
            "draft = mouse",
        ] {
            assert!(text.contains(needle), "{needle:?} is missing from:\n{text}");
        }
    }

    #[test]
    fn russian_tabs_and_hints_are_rendered() {
        let (app, _backend) = sample(Lang::Ru);
        let text = snapshot(&app, 110, 30);
        assert!(text.contains("Устройство"), "{text}");
        assert!(text.contains("Применить к мыши"), "{text}");
    }

    #[test]
    fn the_help_overlay_lists_the_keys() {
        let (mut app, mut backend) = sample(Lang::En);
        app.dispatch(Action::ToggleHelp, &mut backend);
        let text = snapshot(&app, 90, 30);
        assert!(text.contains("Keys"), "{text}");
        assert!(text.contains("apply the draft"), "{text}");
    }

    #[test]
    fn the_profile_prompt_is_drawn() {
        let (mut app, mut backend) = sample(Lang::En);
        app.dispatch(Action::Goto(p91_ui::Screen::Profiles), &mut backend);
        let save = app
            .rows()
            .iter()
            .position(|row| row.id == RowId::ProfileSave)
            .expect("save row");
        app.dispatch(Action::Select(save), &mut backend);
        app.dispatch(Action::Activate, &mut backend);
        let text = snapshot(&app, 90, 24);
        assert!(text.contains("Profile name"), "{text}");
        assert!(text.contains("session"), "{text}");
    }

    #[test]
    fn a_tiny_terminal_renders_without_panicking() {
        let (app, _backend) = sample(Lang::En);
        let text = snapshot(&app, 40, 12);
        assert_eq!(text.lines().count(), 12);
        assert!(text.lines().all(|line| line.chars().count() == 40));
    }
}
