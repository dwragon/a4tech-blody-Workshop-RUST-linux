//! Tests of the shared state machine, driven through the offline backend.

use super::*;
use crate::backend::OfflineBackend;
use crate::model::MergerState;
use p91_app::ApplyReport;
use p91_device::MouseState;

fn sample() -> (App, OfflineBackend) {
    let mut backend = OfflineBackend::new();
    let app = App::start(Lang::En, 1.0, &mut backend);
    (app, backend)
}

fn index_of(app: &App, id: RowId) -> usize {
    app.rows()
        .iter()
        .position(|row| row.id == id)
        .unwrap_or_else(|| panic!("row {id:?} is missing"))
}

#[test]
fn start_loads_the_sample_card_and_presets() {
    let (app, _backend) = sample();
    assert!(app.card.is_some());
    assert!(app.offline);
    assert_eq!(app.draft.state.sensitivity.dpi, 1600);
    assert_eq!(app.profiles.len(), 2);
    assert_eq!(app.diverged(), Some(false));
    assert!(matches!(app.status, Status::Ok(_)));
}

#[test]
fn every_screen_has_a_subtitle_and_rows_in_both_languages() {
    let (mut app, mut backend) = sample();
    for lang in Lang::ALL {
        app.lang = lang;
        for screen in Screen::ALL {
            app.set_screen(screen, &mut backend);
            let view = app.view();
            assert!(!view.subtitle.is_empty(), "{screen:?} has no subtitle");
            assert!(!view.rows.is_empty(), "{screen:?} has no rows");
            assert!(
                view.rows.iter().all(|row| !row.label.is_empty()),
                "{screen:?} has an unlabelled row"
            );
        }
    }
}

#[test]
fn dpi_edits_are_stepped_clamped_and_persisted() {
    let (mut app, mut backend) = sample();
    app.dispatch(Action::Goto(Screen::Sensitivity), &mut backend);
    let dpi = index_of(&app, RowId::Dpi);
    app.dispatch(Action::Select(dpi), &mut backend);

    app.dispatch(Action::Increase, &mut backend);
    assert_eq!(app.draft.state.sensitivity.dpi, 1700);
    assert!(app.draft.dirty);
    assert_eq!(
        backend.load_draft().unwrap().state.sensitivity.dpi,
        1700,
        "the draft must be written on every edit"
    );

    app.dispatch(
        Action::SetValue {
            id: RowId::Dpi,
            value: 1450,
        },
        &mut backend,
    );
    assert_eq!(app.draft.state.sensitivity.dpi, 1500);

    app.dispatch(
        Action::SetValue {
            id: RowId::Dpi,
            value: 75,
        },
        &mut backend,
    );
    assert_eq!(app.draft.state.sensitivity.dpi, MIN_DPI);

    app.dispatch(
        Action::SetValue {
            id: RowId::Dpi,
            value: 99_999,
        },
        &mut backend,
    );
    assert_eq!(app.draft.state.sensitivity.dpi, MAX_DPI);
}

#[test]
fn apply_clears_the_dirty_flag_and_the_mismatch() {
    let (mut app, mut backend) = sample();
    app.dispatch(Action::Goto(Screen::Sensitivity), &mut backend);
    app.dispatch(
        Action::SetValue {
            id: RowId::Dpi,
            value: 3200,
        },
        &mut backend,
    );
    assert_eq!(app.diverged(), Some(true));

    app.dispatch(Action::Apply, &mut backend);
    assert!(!app.draft.dirty);
    assert_eq!(app.diverged(), Some(false));
    assert_eq!(
        backend.load_draft().unwrap().state.sensitivity.dpi,
        3200,
        "apply must persist the draft"
    );
    assert!(matches!(app.status, Status::Ok(_)));
}

#[test]
fn apply_status_reports_the_brightness_that_was_written() {
    // Hardware stage 8: `applied: dpi=… magic=… verified=true` said nothing
    // about the LED, so a lit mouse with level 0 looked like success.
    let (mut app, mut backend) = sample();
    app.dispatch(Action::Goto(Screen::Lighting), &mut backend);
    app.dispatch(
        Action::SetChoice {
            id: RowId::Brightness,
            selected: 1,
        },
        &mut backend,
    );
    assert_eq!(app.draft.state.brightness, Some(0));

    app.dispatch(Action::Apply, &mut backend);
    match &app.status {
        Status::Ok(text) => assert!(text.contains("brightness=0"), "{text}"),
        other => panic!("expected an ok status, got {other:?}"),
    }
}

#[test]
fn revert_drops_in_memory_edits() {
    let (mut app, mut backend) = sample();
    app.draft.state.sensitivity.dpi = 4800;
    app.draft.dirty = true;
    app.dispatch(Action::Revert, &mut backend);
    assert_eq!(app.draft.state.sensitivity.dpi, 1600);
    assert!(!app.draft.dirty);
}

#[test]
fn profiles_are_saved_through_the_prompt() {
    let (mut app, mut backend) = sample();
    app.dispatch(Action::Goto(Screen::Profiles), &mut backend);
    let save = index_of(&app, RowId::ProfileSave);
    app.dispatch(Action::Select(save), &mut backend);
    app.dispatch(Action::Activate, &mut backend);
    assert!(matches!(app.mode, Mode::Prompt(_)));

    for _ in 0..32 {
        app.dispatch(Action::PromptBackspace, &mut backend);
    }
    for ch in "night mode".chars() {
        app.dispatch(Action::PromptChar(ch), &mut backend);
    }
    app.dispatch(Action::PromptSubmit, &mut backend);

    assert!(matches!(app.mode, Mode::Browse));
    assert!(app
        .profiles
        .iter()
        .any(|profile| profile.name == "night-mode" && profile.dpi == 1600));
}

#[test]
fn an_empty_profile_name_keeps_the_prompt_open() {
    let (mut app, mut backend) = sample();
    app.dispatch(Action::Goto(Screen::Profiles), &mut backend);
    let save = index_of(&app, RowId::ProfileSave);
    app.dispatch(Action::Select(save), &mut backend);
    app.dispatch(Action::Activate, &mut backend);
    for _ in 0..32 {
        app.dispatch(Action::PromptBackspace, &mut backend);
    }
    app.dispatch(Action::PromptSubmit, &mut backend);
    assert!(matches!(app.mode, Mode::Prompt(_)));
    assert!(matches!(app.status, Status::Error(_)));
}

#[test]
fn language_toggle_reaches_the_tabs() {
    let (mut app, mut backend) = sample();
    let english = Screen::Profiles.title(app.lang).to_owned();
    app.dispatch(Action::ToggleLanguage, &mut backend);
    assert_eq!(app.lang, Lang::Ru);
    assert_ne!(Screen::Profiles.title(app.lang), english);
    app.dispatch(Action::ToggleLanguage, &mut backend);
    assert_eq!(app.lang, Lang::En);
}

#[test]
fn navigation_wraps_and_the_cursor_stays_inside() {
    let (mut app, mut backend) = sample();
    app.dispatch(Action::PrevScreen, &mut backend);
    assert_eq!(app.screen, Screen::Log);
    app.dispatch(Action::NextScreen, &mut backend);
    assert_eq!(app.screen, Screen::Device);

    app.dispatch(Action::Select(usize::MAX), &mut backend);
    let last = app.rows().len() - 1;
    assert_eq!(app.cursor, last);
    app.dispatch(Action::Down, &mut backend);
    assert_eq!(app.cursor, last);
    app.dispatch(Action::Up, &mut backend);
    assert_eq!(app.cursor, last - 1);
}

#[test]
fn the_profile_slot_is_switched_by_its_own_row() {
    let (mut app, mut backend) = sample();
    app.dispatch(Action::Goto(Screen::Sensitivity), &mut backend);
    app.dispatch(
        Action::SetValue {
            id: RowId::ProfileSlot,
            value: 1,
        },
        &mut backend,
    );
    let switch = index_of(&app, RowId::ProfileSelect);
    app.dispatch(Action::Select(switch), &mut backend);
    app.dispatch(Action::Activate, &mut backend);

    assert_eq!(backend.selected_profile(), 1);
    assert!(matches!(app.status, Status::Ok(_)));
    assert_eq!(app.draft.state.active_profile, 1);
}

#[test]
fn merger_actions_change_the_service_row() {
    let (mut app, mut backend) = sample();
    app.dispatch(Action::Goto(Screen::Input), &mut backend);
    let start = index_of(&app, RowId::MergerStart);
    app.dispatch(Action::Select(start), &mut backend);
    app.dispatch(Action::Activate, &mut backend);
    assert_eq!(app.merger.state, MergerState::Active);
    let service = index_of(&app, RowId::MergerService);
    assert_eq!(app.rows()[service].value, Key::StateActive.text(Lang::En));
}

#[test]
fn a_failed_draft_write_keeps_the_edit_and_reports_it() {
    let mut app = App::new(Lang::En, 1.0);
    app.draft.state.sensitivity.dpi = 800;
    let mut backend = FailingSaves;
    app.dispatch(
        Action::SetValue {
            id: RowId::Dpi,
            value: 1200,
        },
        &mut backend,
    );
    assert_eq!(app.draft.state.sensitivity.dpi, 1200);
    assert!(app.draft.dirty);
    assert!(matches!(app.status, Status::Error(_)));
}

/// A backend whose disk is always full, to exercise the failure paths.
struct FailingSaves;

impl Backend for FailingSaves {
    fn online(&self) -> bool {
        true
    }
    fn card(&mut self, _draft: &Draft) -> Result<InfoReport, UiError> {
        Err(UiError::message("no device"))
    }
    fn apply(&mut self, _state: &MouseState) -> Result<ApplyReport, UiError> {
        Err(UiError::message("no device"))
    }
    fn backup(&mut self, _state: &MouseState) -> Result<String, UiError> {
        Err(UiError::message("no device"))
    }
    fn restore_latest(&mut self) -> Result<Draft, UiError> {
        Err(UiError::message("no device"))
    }
    fn load_draft(&mut self) -> Result<Draft, UiError> {
        Ok(Draft::default())
    }
    fn save_draft(&mut self, _draft: &Draft) -> Result<(), UiError> {
        Err(UiError::message("disk is full"))
    }
    fn profiles(&mut self) -> Vec<ProfileSummary> {
        Vec::new()
    }
    fn load_profile(&mut self, _name: &str) -> Result<Draft, UiError> {
        Err(UiError::message("no device"))
    }
    fn save_profile(&mut self, _name: &str, _draft: &Draft) -> Result<(), UiError> {
        Err(UiError::message("disk is full"))
    }
    fn select_profile(&mut self, _index: u8) -> Result<(), UiError> {
        Err(UiError::message("no device"))
    }
    fn merger(&mut self) -> MergerStatus {
        MergerStatus::default()
    }
    fn merger_command(&mut self, _command: MergerCommand) -> Result<(), UiError> {
        Err(UiError::message("no systemd"))
    }
}
