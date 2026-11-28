//! UI-agnostic core shared by `p91mouse-tui` and `p91mouse-gui`.
//!
//! The crate owns the screens, the rows, the actions and the state machine;
//! the frontends only translate keys/clicks into [`state::Action`] and paint
//! [`state::App::view`]. Adding functionality therefore means touching this
//! crate once — both interfaces get it.
//!
//! ```no_run
//! use p91_ui::{Action, App, Lang, LiveBackend, UiPrefs};
//! use p91_app::Paths;
//!
//! let prefs = UiPrefs::default();
//! let mut backend = LiveBackend::new(Paths::resolve(), None);
//! let mut app = App::start(Lang::Ru, prefs.zoom, &mut backend);
//! app.dispatch(Action::Goto(p91_ui::Screen::Sensitivity), &mut backend);
//! println!("{}", app.view().rows.len());
//! ```
#![warn(missing_docs)]

pub mod backend;
pub mod i18n;
pub mod model;
pub mod prefs;
pub mod state;

pub use backend::{
    read_profiles, sanitize_profile_name, Backend, LiveBackend, MergerCommand, OfflineBackend,
    UiError, DEFAULT_BLOCK, MERGER_UNIT,
};
pub use i18n::{tr, Key, Lang};
pub use model::{
    brightness_choices, brightness_from_choice, brightness_selected, MergerState, MergerStatus,
    ProfileSummary, Row, RowId, RowKind, Screen, ScreenView, DPI_MODES,
};
pub use prefs::{clamp_zoom, UiPrefs, MAX_ZOOM, MIN_ZOOM, ZOOM_STEP};
pub use state::{Action, App, Level, LogLine, Mode, Prompt, PromptTarget, Status, MAX_LOG};

/// Version of the shared core, shown in `--version` and the About box.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
