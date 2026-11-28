//! Workflow tests: draft → dry-run → apply → backup → restore, all against the
//! in-memory device and a temporary config directory.

use std::path::PathBuf;

use p91_app::{profile::Draft, Profile, TransactionReport};
use p91_device::{ApplyOptions, Mouse, MouseState, Sensitivity};
use p91_protocol::mock::MockTransport;

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("p91mouse-test-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    dir
}

#[test]
fn draft_roundtrips_through_toml() {
    let dir = temp_dir("draft");
    let path = dir.join("draft.toml");

    let mut draft = Draft::default();
    draft.state.sensitivity = Sensitivity::with_dpi(1600);
    draft.state.brightness = Some(2);
    draft.dirty = true;
    draft.save(&path).expect("save");

    let loaded = Draft::load(&path).expect("load").expect("present");
    assert_eq!(loaded.state.sensitivity.dpi, 1600);
    assert_eq!(loaded.state.brightness, Some(2));
    assert!(loaded.dirty);

    // A draft that never touched the backlight must not invent a level: `apply`
    // leaves the device value alone when the field is absent.
    let untouched = Draft::default();
    assert_eq!(untouched.state.brightness, None);

    let missing = Draft::load(&dir.join("nope.toml")).expect("missing is not an error");
    assert!(missing.is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn profile_roundtrips_and_survives_hand_editing() {
    let dir = temp_dir("profile");
    let path = dir.join("gaming.toml");

    let state = MouseState {
        sensitivity: Sensitivity::with_dpi(3200),
        brightness: Some(3),
        active_profile: 1,
    };
    let profile = Profile::from_state("gaming", &state);
    profile.save(&path).expect("save");

    let text = std::fs::read_to_string(&path).expect("read");
    assert!(text.contains("dpi = 3200"), "{text}");
    assert!(text.contains("brightness = 3"), "{text}");

    let loaded = Profile::load(&path).expect("load");
    assert_eq!(loaded.to_state(), state);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn dry_run_plan_never_touches_the_device() {
    let state = MouseState {
        sensitivity: Sensitivity::with_dpi(400),
        brightness: Some(2),
        active_profile: 0,
    };
    let report = TransactionReport::dry_run(&state, 0x24).expect("plan");
    assert_eq!(report.writes, 14);
    assert_eq!(report.reads, 3);
    assert_eq!(report.expected_magic, "c195711f");
    assert_eq!(report.pages.len(), 8);
    assert_eq!(report.steps.len(), 17);
}

#[test]
fn backup_and_restore_return_the_device_to_the_previous_state() {
    let mut mouse = Mouse::attach(MockTransport::new()).expect("attach");
    let before = MouseState {
        sensitivity: Sensitivity::with_dpi(400),
        brightness: Some(1),
        active_profile: 0,
    };
    mouse
        .apply(&before, &ApplyOptions::default())
        .expect("apply 400");
    let magic_before = mouse.transport().sensitivity_magic();

    let backup = p91_app::snapshot(&mut mouse, before).expect("snapshot");
    assert_eq!(backup.mouse_id, "B97B588E");
    assert_eq!(
        backup.magic_sensitivity,
        p91_protocol::hex::to_hex(&magic_before)
    );

    let json = backup.to_json().expect("json");
    let parsed = p91_app::Backup::from_json(&json).expect("parse");
    assert_eq!(parsed, backup);

    let after = MouseState {
        sensitivity: Sensitivity::with_dpi(3200),
        brightness: Some(3),
        active_profile: 1,
    };
    mouse
        .apply(&after, &ApplyOptions::default())
        .expect("apply 3200");
    assert_ne!(mouse.transport().sensitivity_magic(), magic_before);

    let report = p91_app::restore(&mut mouse, &parsed).expect("restore");
    assert_eq!(report.outcome, "applied");
    assert_eq!(mouse.transport().sensitivity_magic(), magic_before);
}

#[test]
fn a_draft_that_never_touched_the_backlight_leaves_it_alone() {
    // Regression from the first Linux run: the fresh draft carried the default
    // 0 and `apply` switched the backlight off on a mouse that was sitting on 2.
    let mut mouse = Mouse::attach(MockTransport::new()).expect("attach");
    mouse.set_brightness(2).expect("led on");

    let untouched = MouseState {
        sensitivity: Sensitivity::with_dpi(1600),
        brightness: None,
        active_profile: 0,
    };
    let backup = p91_app::snapshot(&mut mouse, untouched).expect("snapshot");
    assert_eq!(backup.brightness, 2, "the backup records the device level");
    assert_eq!(backup.state.brightness, Some(2));

    let report = p91_app::apply(&mut mouse, &untouched, &ApplyOptions::default()).expect("apply");
    assert_eq!(report.brightness, None);
    assert_eq!(
        mouse.transport().brightness,
        2,
        "apply must not write 0711 when the draft does not pin the level"
    );

    mouse.set_brightness(0).expect("led off");
    p91_app::restore(&mut mouse, &backup).expect("restore");
    assert_eq!(
        mouse.transport().brightness,
        2,
        "restore puts the backlight back as well"
    );
}

#[test]
fn brightness_is_written_after_the_page_transaction() {
    // Hardware stage 7: the commit/calibration reloads the LED level from the
    // profile, so a `0711` sent before the pages switched the light back on.
    // The write has to be the last SET of the whole operation, and the
    // read-back has to prove the device accepted it.
    let mut mouse = Mouse::attach(MockTransport::new()).expect("attach");
    mouse.set_brightness(2).expect("led on");
    let state = MouseState {
        sensitivity: Sensitivity::with_dpi(1600),
        brightness: Some(0),
        active_profile: 0,
    };

    let report = p91_app::apply(&mut mouse, &state, &ApplyOptions::default()).expect("apply");
    assert_eq!(report.brightness, Some(0));
    assert_eq!(mouse.transport().brightness, 0);

    let log = &mouse.transport().log;
    let backlight = log
        .iter()
        .rposition(|exchange| exchange.request.opcode() == p91_protocol::consts::op::BACKLIGHT)
        .expect("a 0711 write");
    let last_transaction = log
        .iter()
        .rposition(|exchange| {
            matches!(
                exchange.request.opcode(),
                p91_protocol::consts::op::MEMORY
                    | p91_protocol::consts::op::SESSION
                    | p91_protocol::consts::op::CALIBRATE
            )
        })
        .expect("the page transaction");
    assert!(
        backlight > last_transaction,
        "the backlight must come after the page transaction, not before it"
    );
}

#[test]
fn restore_with_pages_replays_the_bytes() {
    let mut mouse = Mouse::attach(MockTransport::new()).expect("attach");
    let state = MouseState {
        sensitivity: Sensitivity::with_dpi(800),
        brightness: Some(0),
        active_profile: 0,
    };
    let mut backup = p91_app::snapshot(&mut mouse, state).expect("snapshot");
    let pages = p91_protocol::page::PageSet::new(state.sensitivity.to_page00().unwrap());
    backup.pages = Some(
        pages
            .pages()
            .iter()
            .map(|(page, payload)| p91_app::PageDump {
                page: *page,
                data: p91_protocol::hex::to_hex(payload),
            })
            .collect(),
    );

    let report = p91_app::restore(&mut mouse, &backup).expect("restore pages");
    assert_eq!(report.outcome, "restored-pages");
    assert_eq!(mouse.transport().sensitivity_magic(), pages.page00.magic());
}

#[test]
fn newest_backup_is_found_by_name_and_load_errors_name_the_path() {
    let dir = temp_dir("backups");
    let paths = p91_app::Paths::with_root(&dir);
    std::fs::create_dir_all(paths.backups_dir()).expect("backups dir");

    // Nothing written yet: `restore` without an argument must say so instead of
    // guessing.
    assert!(paths.newest_backup().is_none());

    let mut mouse = Mouse::attach(MockTransport::new()).expect("attach");
    let state = MouseState {
        sensitivity: Sensitivity::with_dpi(800),
        brightness: Some(2),
        active_profile: 0,
    };
    let mut first = p91_app::snapshot(&mut mouse, state).expect("snapshot");
    first.unix_seconds = 1_700_000_060;
    first
        .save(&paths.backup_file(&first.file_name()))
        .expect("save");
    let mut second = first.clone();
    second.unix_seconds = 1_700_003_660;
    second
        .save(&paths.backup_file(&second.file_name()))
        .expect("save");

    let newest = paths.newest_backup().expect("newest");
    assert_eq!(newest, paths.backup_file(&second.file_name()));

    // The message must name the file: `io: No such file or directory` alone was
    // what the first Linux run printed when a Windows path was passed in.
    let error = p91_app::Backup::load(&dir.join("missing.json")).expect_err("missing");
    let text = error.to_string();
    assert!(text.contains("missing.json"), "{text}");
    assert!(text.contains("cannot read"), "{text}");

    let _ = std::fs::remove_dir_all(&dir);
}
