//! Screens, rows and the small value types both frontends render.
//!
//! The model is deliberately textual: a frontend only needs `label`, `value`
//! and [`RowKind`] to draw a widget, so a new field or screen is added here and
//! appears in the TUI and the GUI without touching either renderer.

use serde::{Deserialize, Serialize};

use crate::i18n::{Key, Lang};

/// Number of DPI steps a P91 profile stores (mode `0..=4`).
pub const DPI_MODES: u8 = 5;

/// Tabs of the application, in display order.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Screen {
    /// Device card and the draft summary.
    Device,
    /// DPI, mode and profile slot.
    Sensitivity,
    /// Backlight; RGB effects are still blocked.
    Lighting,
    /// Named presets on disk.
    Profiles,
    /// Button remapping (blocked by the protocol).
    Buttons,
    /// Macros (blocked by the protocol).
    Macros,
    /// The native double-cursor merger service.
    Input,
    /// In-memory activity log.
    Log,
}

impl Screen {
    /// Every screen, in tab order.
    pub const ALL: [Screen; 8] = [
        Screen::Device,
        Screen::Sensitivity,
        Screen::Lighting,
        Screen::Profiles,
        Screen::Buttons,
        Screen::Macros,
        Screen::Input,
        Screen::Log,
    ];

    /// Position in [`Screen::ALL`], also the `1..=8` shortcut minus one.
    pub fn index(self) -> usize {
        Screen::ALL
            .iter()
            .position(|screen| *screen == self)
            .unwrap_or(0)
    }

    /// Tab title.
    pub fn title(self, lang: Lang) -> &'static str {
        let key = match self {
            Screen::Device => Key::TabDevice,
            Screen::Sensitivity => Key::TabSensitivity,
            Screen::Lighting => Key::TabLighting,
            Screen::Profiles => Key::TabProfiles,
            Screen::Buttons => Key::TabButtons,
            Screen::Macros => Key::TabMacros,
            Screen::Input => Key::TabInput,
            Screen::Log => Key::TabLog,
        };
        key.text(lang)
    }

    /// One-line explanation under the tabs.
    pub fn subtitle(self, lang: Lang) -> &'static str {
        let key = match self {
            Screen::Device => Key::DeviceSubtitle,
            Screen::Sensitivity => Key::SensitivitySubtitle,
            Screen::Lighting => Key::LightingSubtitle,
            Screen::Profiles => Key::ProfilesSubtitle,
            Screen::Buttons => Key::ButtonsSubtitle,
            Screen::Macros => Key::MacrosSubtitle,
            Screen::Input => Key::InputSubtitle,
            Screen::Log => Key::LogSubtitle,
        };
        key.text(lang)
    }

    /// Parse `device`, `sensitivity`, … (also accepts `info`, `rgb`, `fix`).
    pub fn from_name(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "device" | "info" => Some(Screen::Device),
            "sensitivity" | "dpi" => Some(Screen::Sensitivity),
            "lighting" | "rgb" | "backlight" => Some(Screen::Lighting),
            "profiles" | "profile" => Some(Screen::Profiles),
            "buttons" | "button" => Some(Screen::Buttons),
            "macros" | "macro" => Some(Screen::Macros),
            "input" | "input fix" | "fix" | "fix-input" | "merger" => Some(Screen::Input),
            "log" => Some(Screen::Log),
            _ => None,
        }
    }
}

/// Identity of one interactive row.
///
/// Frontends map keys/clicks back through this enum, so the state machine — not
/// the renderer — decides what an edit means.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum RowId {
    /// Live device or offline preview.
    Connection,
    /// Model name.
    Model,
    /// Mouse ID from the passport.
    MouseId,
    /// `bcdDevice` from sysfs.
    Firmware,
    /// Poll rate from the passport.
    PollRate,
    /// Is the passport initialised?
    Initialized,
    /// Backlight read from the device.
    Backlight,
    /// Magic of the sensitivity block reported by the device.
    MagicSensitivity,
    /// Magic of the profile block reported by the device.
    MagicProfile,
    /// DPI stored in the draft.
    DraftDpi,
    /// DPI mode stored in the draft.
    DraftMode,
    /// Profile slot stored in the draft.
    DraftProfile,
    /// Draft vs mouse (magic comparison).
    DraftState,
    /// Interface language.
    Language,
    /// Reload everything.
    Reload,
    /// Open the help overlay.
    Help,
    /// Send the draft to the mouse.
    Apply,
    /// Snapshot the mouse.
    Backup,
    /// Restore the newest snapshot.
    Restore,
    /// Write the draft to disk.
    SaveDraft,
    /// Re-read the draft from disk.
    Revert,
    /// DPI editor.
    Dpi,
    /// DPI mode editor.
    DpiMode,
    /// Profile slot editor.
    ProfileSlot,
    /// Switch the draft's profile slot on the mouse (`070c`).
    ProfileSelect,
    /// Unknown axis A, read-only.
    AxisA,
    /// Unknown axis B, read-only.
    AxisB,
    /// Backlight editor.
    Brightness,
    /// RGB effects placeholder.
    RgbPlanned,
    /// The draft summary shown on the Profiles screen.
    ProfileName,
    /// One saved preset; carries its index in [`crate::state::App::profiles`].
    Profile(usize),
    /// Save the draft as a named preset.
    ProfileSave,
    /// Button remapping placeholder.
    ButtonsPlanned,
    /// Macro placeholder.
    MacrosPlanned,
    /// Merger service state.
    MergerService,
    /// Start the merger.
    MergerStart,
    /// Stop the merger.
    MergerStop,
    /// Restart the merger.
    MergerRestart,
    /// How to install the merger.
    MergerHint,
    /// One line of the in-memory log.
    LogEntry,
    /// Clear the in-memory log.
    LogClear,
}

impl RowId {
    /// Is this row an editor with a numeric value?
    pub fn is_number(self) -> bool {
        matches!(self, RowId::Dpi | RowId::DpiMode | RowId::ProfileSlot)
    }
}

/// How a frontend should draw the value of a row.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum RowKind {
    /// Plain text; Enter does nothing.
    Info,
    /// A number inside `min..=max` with `step`.
    Number {
        /// Current value.
        value: i64,
        /// Lowest accepted value.
        min: i64,
        /// Highest accepted value.
        max: i64,
        /// Increment used by `←`/`→` and the drag widget.
        step: i64,
    },
    /// One of several labels; the index is the value.
    Choice {
        /// Labels, in value order.
        options: Vec<String>,
        /// Selected index.
        selected: usize,
    },
    /// A boolean.
    Toggle {
        /// Current state.
        on: bool,
    },
    /// A button; Enter or a click runs the action.
    Action {
        /// False renders the button greyed out.
        enabled: bool,
    },
}

impl RowKind {
    /// Can `←`/`→` change it?
    pub fn is_editable(&self) -> bool {
        matches!(
            self,
            RowKind::Number { .. } | RowKind::Choice { .. } | RowKind::Toggle { .. }
        )
    }
}

/// One line of a screen.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Row {
    /// Stable identity used by actions.
    pub id: RowId,
    /// Left column.
    pub label: String,
    /// Right column / widget text.
    pub value: String,
    /// Widget type and bounds.
    pub kind: RowKind,
    /// Help shown for the selected row.
    pub detail: String,
    /// False greys the row out.
    pub enabled: bool,
}

impl Row {
    /// Build a row; most callers start from [`RowKind::Info`].
    pub fn new(
        id: RowId,
        label: impl Into<String>,
        value: impl Into<String>,
        kind: RowKind,
    ) -> Self {
        Self {
            id,
            label: label.into(),
            value: value.into(),
            kind,
            detail: String::new(),
            enabled: true,
        }
    }

    /// Attach the help text.
    pub fn with_detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = detail.into();
        self
    }

    /// Grey the row out.
    pub fn disabled(mut self) -> Self {
        self.enabled = false;
        self
    }
}

/// Everything a frontend needs to draw one screen.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct ScreenView {
    /// Which screen this is.
    pub screen: Screen,
    /// Title shown above the rows.
    pub title: String,
    /// One-line explanation.
    pub subtitle: String,
    /// The rows, in order.
    pub rows: Vec<Row>,
}

impl ScreenView {
    /// Row at `index`, if any.
    pub fn row(&self, index: usize) -> Option<&Row> {
        self.rows.get(index)
    }
}

/// A preset on disk, flattened for the Profiles screen.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct ProfileSummary {
    /// File stem, also the preset name.
    pub name: String,
    /// DPI stored in the preset.
    pub dpi: u16,
    /// DPI mode stored in the preset.
    pub mode: u8,
    /// Profile slot stored in the preset.
    pub profile: u8,
    /// Pinned brightness, if the preset pins one.
    pub brightness: Option<u8>,
}

/// State of the `p91mouse-input` user service.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct MergerStatus {
    /// systemd's `ActiveState` (or a local equivalent).
    pub state: MergerState,
    /// Raw `systemctl` answer or an error message.
    pub detail: String,
}

impl MergerStatus {
    /// Status of a machine without a usable `systemctl`.
    pub fn unknown(detail: impl Into<String>) -> Self {
        Self {
            state: MergerState::Unknown,
            detail: detail.into(),
        }
    }
}

/// The part of systemd's `ActiveState` the UI cares about.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum MergerState {
    /// `active`.
    Active,
    /// `inactive`.
    Inactive,
    /// `failed`.
    Failed,
    /// Anything else, or no answer.
    #[default]
    Unknown,
}

impl MergerState {
    /// Parse `systemctl is-active` output.
    pub fn parse(raw: &str) -> Self {
        match raw.trim() {
            "active" | "reloading" | "activating" => MergerState::Active,
            "inactive" | "deactivating" => MergerState::Inactive,
            "failed" => MergerState::Failed,
            _ => MergerState::Unknown,
        }
    }

    /// Localised label.
    pub fn label(self, lang: Lang) -> &'static str {
        let key = match self {
            MergerState::Active => Key::StateActive,
            MergerState::Inactive => Key::StateInactive,
            MergerState::Failed => Key::StateFailed,
            MergerState::Unknown => Key::StateUnknown,
        };
        key.text(lang)
    }
}

/// Brightness choices: index 0 means "not pinned", 1..=4 mean level 0..=3.
pub fn brightness_choices(lang: Lang) -> Vec<String> {
    let mut options = vec![Key::NotPinned.text(lang).to_owned()];
    for level in 0..=p91_protocol::consts::backlight::MAX_LEVEL {
        options.push(level.to_string());
    }
    options
}

/// Choice index for a pinned level, `0` for "not pinned".
pub fn brightness_selected(level: Option<u8>) -> usize {
    level.map(|level| level as usize + 1).unwrap_or(0)
}

/// The level a choice index pins, `None` for "not pinned".
pub fn brightness_from_choice(selected: usize) -> Option<u8> {
    match selected {
        0 => None,
        other => Some((other - 1).min(p91_protocol::consts::backlight::MAX_LEVEL as usize) as u8),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn screens_round_trip_and_keep_stable_order() {
        for screen in Screen::ALL {
            assert_eq!(Screen::from_name(screen.title(Lang::En)), Some(screen));
            assert_eq!(Screen::ALL[screen.index()], screen);
        }
        assert_eq!(Screen::from_name("info"), Some(Screen::Device));
        assert_eq!(Screen::from_name("dpi"), Some(Screen::Sensitivity));
        assert_eq!(Screen::from_name("rgb"), Some(Screen::Lighting));
        assert_eq!(Screen::from_name("nonsense"), None);
    }

    #[test]
    fn brightness_choices_map_both_ways() {
        let choices = brightness_choices(Lang::En);
        assert_eq!(choices.len(), 5);
        assert_eq!(choices[0], "not pinned");
        assert_eq!(brightness_selected(None), 0);
        assert_eq!(brightness_selected(Some(0)), 1);
        assert_eq!(brightness_selected(Some(3)), 4);
        assert_eq!(brightness_from_choice(0), None);
        assert_eq!(brightness_from_choice(1), Some(0));
        assert_eq!(brightness_from_choice(4), Some(3));
        // Out-of-bounds indices are clamped rather than panicking.
        assert_eq!(brightness_from_choice(99), Some(3));
    }
}
