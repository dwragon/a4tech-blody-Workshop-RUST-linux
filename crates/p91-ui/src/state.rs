//! The UI state machine shared by the TUI and the GUI.
//!
//! Rendering never decides anything: a key or a click becomes an [`Action`],
//! [`App::dispatch`] applies it through a [`Backend`] and the frontends simply
//! redraw [`App::view`]. That is what keeps the two frontends in sync and makes
//! a new screen a local change.

use p91_app::{Draft, InfoReport, TransactionReport};
use p91_device::LAST_PROFILE;
use p91_protocol::dpi::{DPI_STEP, MAX_DPI, MIN_DPI};

use crate::backend::{sanitize_profile_name, Backend, MergerCommand, UiError, DEFAULT_BLOCK};
use crate::i18n::{Key, Lang};
use crate::model::{
    brightness_choices, brightness_from_choice, brightness_selected, MergerStatus, ProfileSummary,
    Row, RowId, RowKind, Screen, ScreenView, DPI_MODES,
};

/// Severity of one log line.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Level {
    /// Neutral information.
    Info,
    /// Something succeeded.
    Ok,
    /// Something failed.
    Error,
}

/// One line of the in-memory activity log.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct LogLine {
    /// Severity.
    pub level: Level,
    /// Already-localised text.
    pub text: String,
}

/// What the status bar shows.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Status {
    /// Nothing happened yet.
    Ready,
    /// A device operation is running.
    Busy,
    /// The last operation succeeded.
    Ok(String),
    /// The last operation failed.
    Error(String),
}

impl Status {
    /// True for [`Status::Error`].
    pub fn is_error(&self) -> bool {
        matches!(self, Status::Error(_))
    }

    /// Text to paint, localised where needed.
    pub fn text(&self, lang: Lang) -> String {
        match self {
            Status::Ready => Key::StatusReady.text(lang).to_owned(),
            Status::Busy => Key::StatusBusy.text(lang).to_owned(),
            Status::Ok(text) | Status::Error(text) => text.clone(),
        }
    }
}

/// What a text prompt will do with its buffer.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PromptTarget {
    /// Save the draft under the typed name.
    SaveProfile,
}

/// A one-line text prompt (the only kind of input a terminal does well).
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Prompt {
    /// Dialog title.
    pub title: String,
    /// Hint under the buffer.
    pub hint: String,
    /// What the user has typed so far.
    pub buffer: String,
    /// What Enter will do.
    pub target: PromptTarget,
}

/// Which layer is on top of the screen.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Mode {
    /// Normal navigation.
    Browse,
    /// Help overlay; any key closes it.
    Help,
    /// Text prompt.
    Prompt(Prompt),
}

/// Everything a key, a button or a menu item can ask for.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Action {
    /// Next tab.
    NextScreen,
    /// Previous tab.
    PrevScreen,
    /// Jump to a tab.
    Goto(Screen),
    /// Move the selection up.
    Up,
    /// Move the selection down.
    Down,
    /// Select a row by index.
    Select(usize),
    /// Increment the selected value (`→`).
    Increase,
    /// Decrement the selected value (`←`).
    Decrease,
    /// Set a numeric row to an exact value (drag widgets, page keys).
    SetValue {
        /// Which row.
        id: RowId,
        /// Requested value; the state machine clamps and steps it.
        value: i64,
    },
    /// Select an exact choice index (combo boxes).
    SetChoice {
        /// Which row.
        id: RowId,
        /// Requested index.
        selected: usize,
    },
    /// Enter / Space / click on a row.
    Activate,
    /// Send the draft to the mouse.
    Apply,
    /// Snapshot the mouse.
    Backup,
    /// Restore the newest snapshot.
    Restore,
    /// Re-read files and the device.
    Reload,
    /// Write `draft.toml`.
    SaveDraft,
    /// Re-read `draft.toml`, dropping unsaved edits.
    Revert,
    /// `systemctl --user start p91mouse-input`.
    MergerStart,
    /// `systemctl --user stop p91mouse-input`.
    MergerStop,
    /// `systemctl --user restart p91mouse-input`.
    MergerRestart,
    /// English ⇄ Russian.
    ToggleLanguage,
    /// Open/close the help overlay.
    ToggleHelp,
    /// Clear the in-memory log.
    ClearLog,
    /// Append a character to the open prompt.
    PromptChar(char),
    /// Delete the last character of the open prompt.
    PromptBackspace,
    /// Run the open prompt.
    PromptSubmit,
    /// Close the open prompt without doing anything.
    PromptCancel,
    /// Leave the application.
    Quit,
}

/// How many log lines are kept in memory.
pub const MAX_LOG: usize = 200;

/// The whole shared application state.
pub struct App {
    /// Interface language.
    pub lang: Lang,
    /// Active tab.
    pub screen: Screen,
    /// Selected row of the active tab.
    pub cursor: usize,
    /// GUI zoom factor (1.0 = 100 %); the TUI ignores it.
    pub zoom: f32,
    /// The pending settings (`draft.toml`).
    pub draft: Draft,
    /// Last device card, `None` until a read succeeds.
    pub card: Option<InfoReport>,
    /// True when the backend is the offline preview.
    pub offline: bool,
    /// Status bar.
    pub status: Status,
    /// In-memory activity log, oldest first.
    pub log: Vec<LogLine>,
    /// Help/prompt overlay.
    pub mode: Mode,
    /// Set by [`Action::Quit`]; frontends stop when it is true.
    pub quit: bool,
    /// Presets on disk.
    pub profiles: Vec<ProfileSummary>,
    /// State of the native merger.
    pub merger: MergerStatus,
    /// Magic the draft would produce, hex.
    pub expected_magic: Option<String>,
    /// Magic the mouse reports, hex.
    pub device_magic: Option<String>,
}

impl Default for App {
    fn default() -> Self {
        Self {
            lang: Lang::En,
            screen: Screen::Device,
            cursor: 0,
            zoom: 1.0,
            draft: Draft::default(),
            card: None,
            offline: false,
            status: Status::Ready,
            log: Vec::new(),
            mode: Mode::Browse,
            quit: false,
            profiles: Vec::new(),
            merger: MergerStatus::default(),
            expected_magic: None,
            device_magic: None,
        }
    }
}

impl App {
    /// Empty application; call [`App::reload`] (or [`App::start`]) afterwards.
    pub fn new(lang: Lang, zoom: f32) -> Self {
        Self {
            lang,
            zoom,
            ..Self::default()
        }
    }

    /// Build the state and load the draft, the card, presets and the service.
    pub fn start(lang: Lang, zoom: f32, backend: &mut dyn Backend) -> Self {
        let mut app = Self::new(lang, zoom);
        app.reload(backend);
        app
    }

    /// Read `draft.toml`, the device card, presets and the merger state.
    pub fn reload(&mut self, backend: &mut dyn Backend) {
        match backend.load_draft() {
            Ok(draft) => self.draft = draft,
            Err(error) => {
                self.fail(error);
                return;
            }
        }
        self.refresh_card(backend);
        self.refresh_profiles(backend);
        self.refresh_merger(backend);
        if !self.status.is_error() {
            let text = if self.offline {
                Key::StatusOffline.text(self.lang).to_owned()
            } else {
                Key::StatusLoaded.text(self.lang).to_owned()
            };
            self.status = Status::Ok(text.clone());
            self.push_log(Level::Info, text);
        }
        self.clamp_cursor();
    }

    /// Re-read the device card and recompute the magic comparison.
    pub fn refresh_card(&mut self, backend: &mut dyn Backend) {
        match backend.card(&self.draft) {
            Ok(card) => {
                self.card = Some(card);
                self.offline = !backend.online();
                self.recompute_magic();
            }
            Err(error) => {
                self.card = None;
                self.fail(error);
            }
        }
    }

    /// Re-read the presets directory.
    pub fn refresh_profiles(&mut self, backend: &mut dyn Backend) {
        self.profiles = backend.profiles();
        self.clamp_cursor();
    }

    /// Re-read the merger service state.
    pub fn refresh_merger(&mut self, backend: &mut dyn Backend) {
        self.merger = backend.merger();
    }

    /// Switch tabs, refreshing whatever that tab displays.
    pub fn set_screen(&mut self, screen: Screen, backend: &mut dyn Backend) {
        self.screen = screen;
        self.cursor = 0;
        match screen {
            Screen::Profiles => self.refresh_profiles(backend),
            Screen::Input => self.refresh_merger(backend),
            _ => {}
        }
    }

    /// Does the draft differ from what the mouse reports?
    ///
    /// `None` means "cannot tell": no card and no magic to compare.
    pub fn diverged(&self) -> Option<bool> {
        if self.draft.dirty {
            return Some(true);
        }
        match (&self.device_magic, &self.expected_magic) {
            (Some(device), Some(expected)) => Some(!device.eq_ignore_ascii_case(expected)),
            _ => None,
        }
    }

    /// The open prompt, if any.
    pub fn prompt(&self) -> Option<&Prompt> {
        match &self.mode {
            Mode::Prompt(prompt) => Some(prompt),
            _ => None,
        }
    }

    /// Mutable access to the open prompt's buffer, for frontends with a real
    /// text field (the GUI). The TUI keeps using [`Action::PromptChar`].
    pub fn prompt_buffer_mut(&mut self) -> Option<&mut String> {
        match &mut self.mode {
            Mode::Prompt(prompt) => Some(&mut prompt.buffer),
            _ => None,
        }
    }

    /// Selected row of the active screen.
    pub fn selected_row(&self) -> Option<Row> {
        self.rows().into_iter().nth(self.cursor)
    }

    /// Last `limit` log lines, oldest first.
    pub fn log_tail(&self, limit: usize) -> &[LogLine] {
        let skip = self.log.len().saturating_sub(limit);
        &self.log[skip..]
    }

    fn clamp_cursor(&mut self) {
        let len = self.rows().len();
        if len == 0 {
            self.cursor = 0;
        } else {
            self.cursor = self.cursor.min(len - 1);
        }
    }

    fn push_log(&mut self, level: Level, text: impl Into<String>) {
        self.log.push(LogLine {
            level,
            text: text.into(),
        });
        if self.log.len() > MAX_LOG {
            let excess = self.log.len() - MAX_LOG;
            self.log.drain(..excess);
        }
    }

    fn note(&mut self, text: impl Into<String>) {
        let text = text.into();
        self.push_log(Level::Ok, text.clone());
        self.status = Status::Ok(text);
    }

    fn fail(&mut self, error: UiError) {
        let text = error.to_string();
        self.push_log(Level::Error, text.clone());
        self.status = Status::Error(text);
    }

    fn recompute_magic(&mut self) {
        self.device_magic = self
            .card
            .as_ref()
            .and_then(|card| card.magic_sensitivity.clone());
        let block = self
            .card
            .as_ref()
            .map(|card| card.sensitivity_block)
            .unwrap_or(DEFAULT_BLOCK);
        self.expected_magic = TransactionReport::dry_run(&self.draft.state, block)
            .ok()
            .map(|report| report.expected_magic);
    }

    /// Apply one action. This is the only entry point frontends need.
    pub fn dispatch(&mut self, action: Action, backend: &mut dyn Backend) {
        match action {
            Action::NextScreen => {
                let next = (self.screen.index() + 1) % Screen::ALL.len();
                self.set_screen(Screen::ALL[next], backend);
            }
            Action::PrevScreen => {
                let prev = (self.screen.index() + Screen::ALL.len() - 1) % Screen::ALL.len();
                self.set_screen(Screen::ALL[prev], backend);
            }
            Action::Goto(screen) => self.set_screen(screen, backend),
            Action::Up => self.move_cursor(-1),
            Action::Down => self.move_cursor(1),
            Action::Select(index) => {
                let len = self.rows().len();
                if len > 0 {
                    self.cursor = index.min(len - 1);
                }
            }
            Action::Increase => self.nudge(backend, 1),
            Action::Decrease => self.nudge(backend, -1),
            Action::SetValue { id, value } => self.set_number(backend, id, value),
            Action::SetChoice { id, selected } => self.set_choice(backend, id, selected),
            Action::Activate => self.activate(backend),
            Action::Apply => self.apply(backend),
            Action::Backup => self.backup(backend),
            Action::Restore => self.restore(backend),
            Action::Reload => self.reload(backend),
            Action::SaveDraft => self.save_draft(backend),
            Action::Revert => self.revert(backend),
            Action::MergerStart => self.merger_command(backend, MergerCommand::Start),
            Action::MergerStop => self.merger_command(backend, MergerCommand::Stop),
            Action::MergerRestart => self.merger_command(backend, MergerCommand::Restart),
            Action::ToggleLanguage => {
                self.lang = self.lang.toggle();
                self.note(Key::StatusLanguage.text(self.lang));
            }
            Action::ToggleHelp => {
                self.mode = match self.mode {
                    Mode::Help => Mode::Browse,
                    _ => Mode::Help,
                };
            }
            Action::ClearLog => {
                self.log.clear();
                self.status = Status::Ok(Key::StatusCleared.text(self.lang).to_owned());
            }
            Action::PromptChar(ch) => {
                if let Mode::Prompt(prompt) = &mut self.mode {
                    if !ch.is_control() {
                        prompt.buffer.push(ch);
                    }
                }
            }
            Action::PromptBackspace => {
                if let Mode::Prompt(prompt) = &mut self.mode {
                    prompt.buffer.pop();
                }
            }
            Action::PromptSubmit => self.submit_prompt(backend),
            Action::PromptCancel => self.mode = Mode::Browse,
            Action::Quit => self.quit = true,
        }
    }

    fn move_cursor(&mut self, delta: i64) {
        let len = self.rows().len();
        if len == 0 {
            self.cursor = 0;
            return;
        }
        self.cursor = (self.cursor as i64 + delta).clamp(0, len as i64 - 1) as usize;
    }

    fn nudge(&mut self, backend: &mut dyn Backend, delta: i64) {
        let Some(row) = self.selected_row() else {
            return;
        };
        match row.kind {
            RowKind::Number {
                value,
                min,
                max,
                step,
                ..
            } => {
                let next = (value + delta * step).clamp(min, max);
                self.set_number(backend, row.id, next);
            }
            RowKind::Choice { selected, options } => {
                let len = options.len() as i64;
                if len == 0 {
                    return;
                }
                let next = (selected as i64 + delta).clamp(0, len - 1) as usize;
                self.set_choice(backend, row.id, next);
            }
            RowKind::Toggle { on } => self.set_choice(backend, row.id, usize::from(!on)),
            _ => {}
        }
    }

    fn set_number(&mut self, backend: &mut dyn Backend, id: RowId, value: i64) {
        match id {
            RowId::Dpi => {
                let dpi = clamp_step(value, MIN_DPI as i64, MAX_DPI as i64, DPI_STEP as i64) as u16;
                if self.draft.state.sensitivity.dpi == dpi {
                    return;
                }
                self.draft.state.sensitivity.dpi = dpi;
            }
            RowId::DpiMode => {
                let mode = value.clamp(0, DPI_MODES as i64 - 1) as u8;
                if self.draft.state.sensitivity.mode == mode {
                    return;
                }
                self.draft.state.sensitivity.mode = mode;
            }
            RowId::ProfileSlot => {
                let slot = value.clamp(0, LAST_PROFILE as i64) as u8;
                if self.draft.state.active_profile == slot {
                    return;
                }
                self.draft.state.active_profile = slot;
            }
            _ => return,
        }
        self.touch(backend);
    }

    fn set_choice(&mut self, backend: &mut dyn Backend, id: RowId, selected: usize) {
        match id {
            RowId::Brightness => {
                let level = brightness_from_choice(selected);
                if self.draft.state.brightness == level {
                    return;
                }
                self.draft.state.brightness = level;
                self.touch(backend);
            }
            RowId::Language => {
                let lang = Lang::ALL.get(selected).copied().unwrap_or(Lang::En);
                if lang != self.lang {
                    self.lang = lang;
                    self.note(Key::StatusLanguage.text(lang));
                }
            }
            _ => {}
        }
    }

    fn touch(&mut self, backend: &mut dyn Backend) {
        self.draft.dirty = true;
        if let Err(error) = backend.save_draft(&self.draft) {
            self.fail(error);
            return;
        }
        self.recompute_magic();
        self.status = Status::Ok(Key::StatusDraftSaved.text(self.lang).to_owned());
    }

    fn activate(&mut self, backend: &mut dyn Backend) {
        let Some(row) = self.selected_row() else {
            return;
        };
        match row.id {
            RowId::Reload => self.reload(backend),
            RowId::Help => self.mode = Mode::Help,
            RowId::Apply => self.apply(backend),
            RowId::Backup => self.backup(backend),
            RowId::Restore => self.restore(backend),
            RowId::SaveDraft => self.save_draft(backend),
            RowId::Revert => self.revert(backend),
            RowId::Language => {
                self.lang = self.lang.toggle();
                self.note(Key::StatusLanguage.text(self.lang));
            }
            RowId::ProfileSave => self.open_profile_prompt(),
            RowId::Profile(index) => self.load_profile(backend, index),
            RowId::ProfileSelect => self.select_profile(backend),
            RowId::MergerStart => self.merger_command(backend, MergerCommand::Start),
            RowId::MergerStop => self.merger_command(backend, MergerCommand::Stop),
            RowId::MergerRestart => self.merger_command(backend, MergerCommand::Restart),
            RowId::LogClear => {
                self.log.clear();
                self.status = Status::Ok(Key::StatusCleared.text(self.lang).to_owned());
            }
            _ => {}
        }
    }

    fn apply(&mut self, backend: &mut dyn Backend) {
        self.status = Status::Busy;
        match backend.apply(&self.draft.state) {
            Ok(report) => {
                self.after_apply();
                if let Err(error) = backend.save_draft(&self.draft) {
                    self.fail(error);
                    return;
                }
                self.refresh_card(backend);
                let mut text = format!(
                    "{}: dpi={} magic={} verified={}",
                    Key::StatusApplied.text(self.lang),
                    report.dpi,
                    report.magic.clone().unwrap_or_else(|| String::from("-")),
                    report.verified
                );
                if let Some(level) = report.brightness {
                    text.push_str(&format!(" brightness={level}"));
                }
                self.note(text);
            }
            Err(error) => self.fail(error),
        }
    }

    fn after_apply(&mut self) {
        self.draft.dirty = false;
        if self.draft.device.is_none() {
            self.draft.device = self.card.as_ref().map(|card| card.mouse_id.clone());
        }
    }

    fn backup(&mut self, backend: &mut dyn Backend) {
        self.status = Status::Busy;
        match backend.backup(&self.draft.state) {
            Ok(path) => {
                let text = format!("{}: {path}", Key::StatusBackup.text(self.lang));
                self.note(text);
            }
            Err(error) => self.fail(error),
        }
    }

    fn restore(&mut self, backend: &mut dyn Backend) {
        self.status = Status::Busy;
        match backend.restore_latest() {
            Ok(draft) => {
                self.draft = draft;
                self.recompute_magic();
                self.refresh_card(backend);
                let dpi = self.draft.state.sensitivity.dpi;
                self.note(format!(
                    "{}: dpi={dpi}",
                    Key::StatusRestored.text(self.lang)
                ));
            }
            Err(error) => self.fail(error),
        }
    }

    fn save_draft(&mut self, backend: &mut dyn Backend) {
        match backend.save_draft(&self.draft) {
            Ok(()) => self.note(Key::StatusDraftSaved.text(self.lang)),
            Err(error) => self.fail(error),
        }
    }

    fn revert(&mut self, backend: &mut dyn Backend) {
        match backend.load_draft() {
            Ok(draft) => {
                self.draft = draft;
                self.recompute_magic();
                self.note(Key::StatusReverted.text(self.lang));
            }
            Err(error) => self.fail(error),
        }
    }

    fn select_profile(&mut self, backend: &mut dyn Backend) {
        let index = self.draft.state.active_profile;
        match backend.select_profile(index) {
            Ok(()) => self.note(format!(
                "{}: {index}",
                Key::StatusProfileSelected.text(self.lang)
            )),
            Err(error) => self.fail(error),
        }
    }

    fn load_profile(&mut self, backend: &mut dyn Backend, index: usize) {
        let Some(summary) = self.profiles.get(index).cloned() else {
            return;
        };
        match backend.load_profile(&summary.name) {
            Ok(draft) => {
                self.draft = draft;
                self.recompute_magic();
                self.note(format!(
                    "{}: {}",
                    Key::StatusProfileLoaded.text(self.lang),
                    summary.name
                ));
            }
            Err(error) => self.fail(error),
        }
    }

    fn merger_command(&mut self, backend: &mut dyn Backend, command: MergerCommand) {
        match backend.merger_command(command) {
            Ok(()) => {
                self.refresh_merger(backend);
                let state = self.merger.state.label(self.lang);
                self.note(format!(
                    "{} {}: {state}",
                    Key::StatusMerger.text(self.lang),
                    command.verb()
                ));
            }
            Err(error) => self.fail(error),
        }
    }

    fn open_profile_prompt(&mut self) {
        self.mode = Mode::Prompt(Prompt {
            title: Key::PromptProfileTitle.text(self.lang).to_owned(),
            hint: Key::PromptHint.text(self.lang).to_owned(),
            buffer: String::from("session"),
            target: PromptTarget::SaveProfile,
        });
    }

    fn submit_prompt(&mut self, backend: &mut dyn Backend) {
        let (raw, target) = match &self.mode {
            Mode::Prompt(prompt) => (prompt.buffer.clone(), prompt.target),
            _ => return,
        };
        match target {
            PromptTarget::SaveProfile => {
                let Some(name) = sanitize_profile_name(&raw) else {
                    self.status = Status::Error(Key::PromptEmpty.text(self.lang).to_owned());
                    return;
                };
                match backend.save_profile(&name, &self.draft) {
                    Ok(()) => {
                        self.mode = Mode::Browse;
                        self.refresh_profiles(backend);
                        self.note(format!(
                            "{}: {name}",
                            Key::StatusProfileSaved.text(self.lang)
                        ));
                    }
                    Err(error) => self.fail(error),
                }
            }
        }
    }
}

/// Round `value` to the nearest multiple of `step`, then clamp.
fn clamp_step(value: i64, min: i64, max: i64, step: i64) -> i64 {
    let step = step.max(1);
    let rounded = ((value + step / 2) / step) * step;
    rounded.clamp(min, max)
}

mod rows;

#[cfg(test)]
mod tests;
