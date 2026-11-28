//! The egui frontend: chrome around the shared screens.
//!
//! Everything that decides *what* happens lives in [`p91_ui`]; this module maps
//! rows to widgets, keys/menus to [`Action`]s and persists the window prefs.

use eframe::egui;

use p91_app::Paths;
use p91_ui::{
    clamp_zoom, tr, Action, App, Backend, Key, Level, Mode, RowId, RowKind, Screen, Status,
    UiPrefs, ZOOM_STEP,
};

/// Success colour.
const OK: egui::Color32 = egui::Color32::from_rgb(126, 200, 120);
/// Failure colour.
const ERROR: egui::Color32 = egui::Color32::from_rgb(232, 120, 120);
/// "Working…" colour.
const BUSY: egui::Color32 = egui::Color32::from_rgb(226, 200, 96);
/// The accent used for values.
const ACCENT: egui::Color32 = egui::Color32::from_rgb(120, 200, 225);

/// Window state.
pub struct GuiApp {
    app: App,
    backend: Box<dyn Backend>,
    prefs: UiPrefs,
    paths: Paths,
    zoom: f32,
    about: bool,
}

impl GuiApp {
    /// Build the window state and load the draft, card, presets and service.
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        backend: Box<dyn Backend>,
        mut prefs: UiPrefs,
        paths: Paths,
        lang: p91_ui::Lang,
    ) -> Self {
        cc.egui_ctx.set_visuals(egui::Visuals::dark());
        cc.egui_ctx.style_mut(|style| {
            style.spacing.item_spacing = egui::vec2(8.0, 5.0);
            style.spacing.button_padding = egui::vec2(8.0, 4.0);
        });
        prefs.lang = lang;
        let mut backend = backend;
        let app = App::start(lang, prefs.zoom, backend.as_mut());
        Self {
            app,
            backend,
            zoom: prefs.zoom,
            prefs,
            paths,
            about: false,
        }
    }

    fn dispatch(&mut self, action: Action) {
        self.app.dispatch(action, self.backend.as_mut());
    }

    fn zoom_in(&mut self) {
        self.zoom = clamp_zoom(self.zoom + ZOOM_STEP);
    }

    fn zoom_out(&mut self) {
        self.zoom = clamp_zoom(self.zoom - ZOOM_STEP);
    }

    fn zoom_reset(&mut self) {
        self.zoom = 1.0;
    }

    fn sync_prefs(&mut self) {
        let zoom = clamp_zoom(self.zoom);
        if self.prefs.lang != self.app.lang
            || self.prefs.screen != self.app.screen
            || (self.prefs.zoom - zoom).abs() > f32::EPSILON
        {
            self.prefs.lang = self.app.lang;
            self.prefs.screen = self.app.screen;
            self.prefs.zoom = zoom;
            let _ = self.prefs.save(&self.paths);
        }
    }

    fn shortcuts(&mut self, ctx: &egui::Context) {
        if !matches!(self.app.mode, Mode::Browse) {
            return;
        }
        let (reload, apply, quit, help, language) = ctx.input(|input| {
            (
                input.key_pressed(egui::Key::F5),
                input.modifiers.command && input.key_pressed(egui::Key::S),
                input.modifiers.command && input.key_pressed(egui::Key::Q),
                input.key_pressed(egui::Key::F1),
                input.modifiers.command && input.key_pressed(egui::Key::L),
            )
        });
        if reload {
            self.dispatch(Action::Reload);
        }
        if apply {
            self.dispatch(Action::Apply);
        }
        if help {
            self.dispatch(Action::ToggleHelp);
        }
        if language {
            self.dispatch(Action::ToggleLanguage);
        }
        if quit {
            self.app.quit = true;
        }
    }

    fn toolbar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("toolbar").show(ctx, |ui| {
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.strong(tr(self.app.lang, Key::AppTitle));
                ui.separator();
                if ui
                    .button(format!("⟳ {}", tr(self.app.lang, Key::MenuReload)))
                    .clicked()
                {
                    self.dispatch(Action::Reload);
                }
                if ui.button(tr(self.app.lang, Key::MenuApply)).clicked() {
                    self.dispatch(Action::Apply);
                }
                if ui.button(tr(self.app.lang, Key::MenuBackup)).clicked() {
                    self.dispatch(Action::Backup);
                }
                if ui.button(tr(self.app.lang, Key::MenuRestore)).clicked() {
                    self.dispatch(Action::Restore);
                }
                if ui.button(tr(self.app.lang, Key::MenuSaveDraft)).clicked() {
                    self.dispatch(Action::SaveDraft);
                }
                if ui.button(tr(self.app.lang, Key::MenuRevertDraft)).clicked() {
                    self.dispatch(Action::Revert);
                }
            });
            ui.add_space(3.0);
            ui.horizontal(|ui| {
                let connection = if self.app.offline {
                    Key::OfflineBadge
                } else if self.app.card.is_some() {
                    Key::ConnectedBadge
                } else {
                    Key::Unknown
                };
                badge(ui, connection.text(self.app.lang), egui::Color32::GRAY);
                badge(ui, &self.app.diverged_badge(), diverged_color(&self.app));

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .small_button("−")
                        .on_hover_text(tr(self.app.lang, Key::MenuZoomOut))
                        .clicked()
                    {
                        self.zoom_out();
                    }
                    ui.label(format!("{:.0}%", self.zoom * 100.0));
                    if ui
                        .small_button("+")
                        .on_hover_text(tr(self.app.lang, Key::MenuZoomIn))
                        .clicked()
                    {
                        self.zoom_in();
                    }
                    if ui
                        .small_button("⟲")
                        .on_hover_text(tr(self.app.lang, Key::MenuZoomReset))
                        .clicked()
                    {
                        self.zoom_reset();
                    }
                    ui.separator();
                    let current = self.app.lang;
                    egui::ComboBox::from_id_salt("language")
                        .selected_text(current.native())
                        .width(110.0)
                        .show_ui(ui, |ui| {
                            for (index, lang) in p91_ui::Lang::ALL.iter().enumerate() {
                                if ui
                                    .selectable_label(*lang == current, lang.native())
                                    .clicked()
                                {
                                    self.dispatch(Action::SetChoice {
                                        id: RowId::Language,
                                        selected: index,
                                    });
                                }
                            }
                        });
                    if ui.button(tr(self.app.lang, Key::MenuAbout)).clicked() {
                        self.about = true;
                    }
                });
            });
            ui.add_space(4.0);
        });
    }

    fn tabs(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("tabs").show(ctx, |ui| {
            ui.horizontal_wrapped(|ui| {
                for screen in Screen::ALL {
                    if ui
                        .selectable_label(self.app.screen == screen, screen.title(self.app.lang))
                        .clicked()
                    {
                        self.app.set_screen(screen, self.backend.as_mut());
                    }
                }
            });
            ui.add_space(2.0);
        });
    }

    fn side_panel(&mut self, ctx: &egui::Context) {
        let rows = self.app.rows();
        let cursor = self.app.cursor;
        let mut pending: Option<(usize, Action)> = None;

        egui::SidePanel::left("rows")
            .resizable(true)
            .default_width(440.0)
            .min_width(340.0)
            .show(ctx, |ui| {
                ui.add_space(4.0);
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        for (index, row) in rows.iter().enumerate() {
                            if let Some(action) = row_widgets(ui, index, row, index == cursor) {
                                pending = Some((index, action));
                            }
                            ui.add_space(1.0);
                        }
                    });
            });

        if let Some((index, action)) = pending {
            match action {
                Action::Select(_) => self.dispatch(action),
                other => {
                    if self.app.cursor != index {
                        self.dispatch(Action::Select(index));
                    }
                    self.dispatch(other);
                }
            }
        }
    }

    fn central_panel(&mut self, ctx: &egui::Context) {
        egui::CentralPanel::default().show(ctx, |ui| {
            let view = self.app.view();
            ui.heading(view.title.clone());
            ui.label(egui::RichText::new(view.subtitle.clone()).italics().weak());
            ui.separator();

            if let Some(row) = view.row(self.app.cursor) {
                ui.horizontal(|ui| {
                    ui.strong(format!("{}:", row.label));
                    ui.label(egui::RichText::new(&row.value).color(ACCENT));
                });
                if !row.detail.is_empty() {
                    ui.add_space(4.0);
                    ui.label(row.detail.clone());
                }
            }

            ui.add_space(10.0);
            ui.label(
                egui::RichText::new(format!(
                    "draft: {} dpi · mode {} · profile {} · {}",
                    self.app.draft.state.sensitivity.dpi,
                    self.app.draft.state.sensitivity.mode,
                    self.app.draft.state.active_profile,
                    self.app.diverged_badge()
                ))
                .weak(),
            );
            if let Some(expected) = &self.app.expected_magic {
                let device = self
                    .app
                    .device_magic
                    .clone()
                    .unwrap_or_else(|| tr(self.app.lang, Key::Unknown).to_owned());
                ui.label(
                    egui::RichText::new(format!("magic (draft): {expected}"))
                        .weak()
                        .small(),
                );
                ui.label(
                    egui::RichText::new(format!("magic (mouse): {device}"))
                        .weak()
                        .small(),
                );
            }

            ui.separator();
            ui.strong(tr(self.app.lang, Key::ActivityTitle));
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .stick_to_bottom(true)
                .show(ui, |ui| {
                    if self.app.log.is_empty() {
                        ui.label(egui::RichText::new(tr(self.app.lang, Key::NoneYet)).weak());
                    }
                    for entry in &self.app.log {
                        ui.colored_label(level_color(entry.level), &entry.text);
                    }
                });
        });
    }

    fn bottom_panel(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::bottom("status").show(ctx, |ui| {
            ui.add_space(2.0);
            ui.horizontal(|ui| {
                let (text, color) = status_style(&self.app);
                ui.colored_label(color, text);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        egui::RichText::new(tr(self.app.lang, Key::HintGui))
                            .weak()
                            .small(),
                    );
                });
            });
            ui.add_space(2.0);
        });
    }

    fn overlays(&mut self, ctx: &egui::Context) {
        let lang = self.app.lang;

        if self.about {
            let mut open = self.about;
            egui::Window::new(tr(lang, Key::MenuAbout))
                .open(&mut open)
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .show(ctx, |ui| {
                    ui.label(tr(lang, Key::AboutText));
                    ui.add_space(6.0);
                    ui.label(egui::RichText::new(format!("p91-ui {}", p91_ui::VERSION)).weak());
                });
            self.about = open;
        }

        let mut action: Option<Action> = None;
        match self.app.mode.clone() {
            Mode::Browse => {}
            Mode::Help => {
                egui::Window::new(tr(lang, Key::HelpTitle))
                    .collapsible(false)
                    .resizable(false)
                    .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                    .show(ctx, |ui| {
                        ui.label(egui::RichText::new(tr(lang, Key::HelpBody)).monospace());
                        ui.add_space(6.0);
                        if ui.button("OK").clicked() {
                            action = Some(Action::ToggleHelp);
                        }
                    });
                if ctx.input(|input| input.key_pressed(egui::Key::Escape)) {
                    action = Some(Action::ToggleHelp);
                }
            }
            Mode::Prompt(prompt) => {
                let hint = prompt.hint.clone();
                let mut submit = false;
                let mut cancel = false;
                egui::Window::new(prompt.title.clone())
                    .collapsible(false)
                    .resizable(false)
                    .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                    .show(ctx, |ui| {
                        if let Some(buffer) = self.app.prompt_buffer_mut() {
                            let response =
                                ui.add(egui::TextEdit::singleline(buffer).desired_width(320.0));
                            response.request_focus();
                            if response.lost_focus()
                                && ui.input(|input| input.key_pressed(egui::Key::Enter))
                            {
                                submit = true;
                            }
                        }
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            if ui.button("OK").clicked() {
                                submit = true;
                            }
                            if ui.button("Cancel").clicked() {
                                cancel = true;
                            }
                            ui.label(egui::RichText::new(hint).weak());
                        });
                    });
                if submit || ctx.input(|input| input.key_pressed(egui::Key::Enter)) {
                    action = Some(Action::PromptSubmit);
                }
                if cancel || ctx.input(|input| input.key_pressed(egui::Key::Escape)) {
                    action = Some(Action::PromptCancel);
                }
            }
        }
        if let Some(action) = action {
            self.dispatch(action);
        }
    }
}

impl eframe::App for GuiApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        ctx.set_zoom_factor(self.zoom);
        self.shortcuts(ctx);
        self.toolbar(ctx);
        self.tabs(ctx);
        self.side_panel(ctx);
        self.bottom_panel(ctx);
        self.central_panel(ctx);
        self.overlays(ctx);
        if self.app.quit {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        self.sync_prefs();
    }
}

/// Status text and colour for the header and the footer.
fn status_style(app: &App) -> (String, egui::Color32) {
    let color = match &app.status {
        Status::Ready => egui::Color32::GRAY,
        Status::Busy => BUSY,
        Status::Ok(_) => OK,
        Status::Error(_) => ERROR,
    };
    (app.status.text(app.lang), color)
}

/// A compact coloured badge.
fn badge(ui: &mut egui::Ui, text: &str, color: egui::Color32) {
    ui.label(
        egui::RichText::new(format!(" {text} "))
            .color(color)
            .background_color(color.gamma_multiply(0.16)),
    );
}

fn diverged_color(app: &App) -> egui::Color32 {
    match app.diverged() {
        Some(true) => ERROR,
        Some(false) => OK,
        None => egui::Color32::GRAY,
    }
}

fn level_color(level: Level) -> egui::Color32 {
    match level {
        Level::Info => egui::Color32::GRAY,
        Level::Ok => OK,
        Level::Error => ERROR,
    }
}

/// One row: a clickable label plus the value widget.
///
/// Returns the action the click produced, if any. Keeping this outside the
/// panel method keeps the borrow checker happy and makes the widget mapping
/// easy to extend when a new [`RowKind`] appears.
fn row_widgets(
    ui: &mut egui::Ui,
    index: usize,
    row: &p91_ui::Row,
    selected: bool,
) -> Option<Action> {
    let mut action: Option<Action> = None;
    ui.horizontal(|ui| {
        let label = egui::RichText::new(&row.label);
        let label = if row.enabled { label } else { label.weak() };
        if ui.selectable_label(selected, label).clicked() {
            action = Some(Action::Select(index));
        }
        ui.with_layout(
            egui::Layout::right_to_left(egui::Align::Center),
            |ui| match &row.kind {
                RowKind::Info => {
                    ui.label(egui::RichText::new(&row.value).color(egui::Color32::GRAY));
                }
                RowKind::Action { enabled } => {
                    if !row.value.is_empty() {
                        ui.label(egui::RichText::new(&row.value).weak());
                    }
                    if ui.add_enabled(*enabled, egui::Button::new("›")).clicked() {
                        action = Some(Action::Activate);
                    }
                }
                RowKind::Choice { options, selected } => {
                    let mut current = *selected;
                    egui::ComboBox::from_id_salt(("choice", index))
                        .selected_text(options.get(current).cloned().unwrap_or_default())
                        .width(170.0)
                        .show_ui(ui, |ui| {
                            for (option_index, option) in options.iter().enumerate() {
                                ui.selectable_value(&mut current, option_index, option);
                            }
                        });
                    if current != *selected {
                        action = Some(Action::SetChoice {
                            id: row.id,
                            selected: current,
                        });
                    }
                }
                RowKind::Number {
                    value,
                    min,
                    max,
                    step,
                } => {
                    let mut current = *value;
                    let response = ui.add(
                        egui::DragValue::new(&mut current)
                            .range(*min..=*max)
                            .speed(*step as f64)
                            .max_decimals(0),
                    );
                    if response.changed() {
                        action = Some(Action::SetValue {
                            id: row.id,
                            value: current,
                        });
                    }
                }
                RowKind::Toggle { on } => {
                    let mut flag = *on;
                    if ui.checkbox(&mut flag, "").changed() {
                        action = Some(Action::SetValue {
                            id: row.id,
                            value: if flag { 1 } else { 0 },
                        });
                    }
                }
            },
        );
    });
    action
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_are_distinct_and_status_is_always_visible() {
        assert_ne!(OK, ERROR);
        assert_ne!(ERROR, BUSY);
        let mut app = App::new(p91_ui::Lang::En, 1.0);
        app.status = Status::Error(String::from("boom"));
        let (text, color) = status_style(&app);
        assert_eq!(text, "boom");
        assert_eq!(color, ERROR);
    }
}
