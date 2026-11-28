//! Everything that touches a device, a file or `systemctl`, behind one trait.
//!
//! The state machine in [`crate::state`] never opens a device itself, so the
//! same logic runs against real hardware, against [`OfflineBackend`] in tests
//! and against the `--snapshot` renderer.

use std::process::Command;

use p91_app::{AppError, ApplyReport, Backup, Draft, InfoReport, Paths, Profile};
use p91_device::{usb, ApplyOptions, DeviceError, Mouse, MouseState};
use p91_protocol::hid::HidTransport;

use crate::model::{MergerState, MergerStatus, ProfileSummary};

/// User unit that runs `p91mouse fix-input --native --wait`.
pub const MERGER_UNIT: &str = "p91mouse-input.service";
/// Sensitivity block used when the device card is unavailable.
pub const DEFAULT_BLOCK: u8 = 0x24;

/// Failure of a UI operation, already phrased for the status bar.
#[derive(Debug, thiserror::Error)]
pub enum UiError {
    /// Application-layer failure (files, TOML, device).
    #[error(transparent)]
    App(#[from] AppError),
    /// Device-layer failure.
    #[error(transparent)]
    Device(#[from] DeviceError),
    /// Something the UI itself detected.
    #[error("{0}")]
    Message(String),
}

impl UiError {
    /// Shortcut for [`UiError::Message`].
    pub fn message(text: impl Into<String>) -> Self {
        UiError::Message(text.into())
    }
}

/// A service operation requested from the Input screen.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MergerCommand {
    /// `systemctl --user start`.
    Start,
    /// `systemctl --user stop`.
    Stop,
    /// `systemctl --user restart`.
    Restart,
}

impl MergerCommand {
    /// `systemctl` verb.
    pub fn verb(self) -> &'static str {
        match self {
            MergerCommand::Start => "start",
            MergerCommand::Stop => "stop",
            MergerCommand::Restart => "restart",
        }
    }
}

/// The device/file/service surface the UI needs.
///
/// All methods are synchronous. Device transactions take tens of milliseconds
/// (a handful of 7 ms HID round-trips), so a frontend can call them from its
/// event loop and paint a "working…" status around the call. Keeping the trait
/// this small is what makes a worker thread a purely frontend-side change.
pub trait Backend {
    /// False for the preview backend that never touches hardware.
    fn online(&self) -> bool;

    /// Read the device card (passport, brightness, magics, draft summary).
    fn card(&mut self, draft: &Draft) -> Result<InfoReport, UiError>;

    /// Send `state` to the mouse in one transaction.
    fn apply(&mut self, state: &MouseState) -> Result<ApplyReport, UiError>;

    /// Snapshot the mouse; returns the path of the written backup.
    fn backup(&mut self, state: &MouseState) -> Result<String, UiError>;

    /// Restore the newest backup and return the updated draft.
    fn restore_latest(&mut self) -> Result<Draft, UiError>;

    /// Read `draft.toml` (defaults when it does not exist yet).
    fn load_draft(&mut self) -> Result<Draft, UiError>;

    /// Write `draft.toml`.
    fn save_draft(&mut self, draft: &Draft) -> Result<(), UiError>;

    /// Saved presets, sorted by name.
    fn profiles(&mut self) -> Vec<ProfileSummary>;

    /// Load a preset into the draft (marks it dirty).
    fn load_profile(&mut self, name: &str) -> Result<Draft, UiError>;

    /// Store the draft as a preset.
    fn save_profile(&mut self, name: &str, draft: &Draft) -> Result<(), UiError>;

    /// Switch the active profile slot on the mouse (`070c`), like
    /// `p91mouse profile select`.
    fn select_profile(&mut self, index: u8) -> Result<(), UiError>;

    /// Current state of the native merger.
    fn merger(&mut self) -> MergerStatus;

    /// Start, stop or restart the native merger.
    fn merger_command(&mut self, command: MergerCommand) -> Result<(), UiError>;
}

/// Turn free-form user input into a safe file stem.
///
/// Returns `None` when nothing usable is left (the UI then shows
/// [`crate::i18n::Key::PromptEmpty`] instead of writing a file called `-`).
pub fn sanitize_profile_name(raw: &str) -> Option<String> {
    let cleaned: String = raw
        .trim()
        .chars()
        .map(|ch| {
            if ch.is_alphanumeric() || matches!(ch, '-' | '_' | '.') {
                ch
            } else {
                '-'
            }
        })
        .collect();
    let cleaned = cleaned.trim_matches(['-', '.']).to_owned();
    if cleaned.is_empty() {
        None
    } else {
        Some(cleaned)
    }
}

/// Talks to the real mouse, the real config directory and the real service.
///
/// The HID handle is opened lazily and dropped after any failed transaction, so
/// a replug or a stale handle recovers on the next action instead of requiring
/// an application restart.
pub struct LiveBackend {
    paths: Paths,
    device: Option<String>,
    mouse: Option<Mouse<HidTransport>>,
}

impl LiveBackend {
    /// Use `paths` and, optionally, an explicit HID path.
    pub fn new(paths: Paths, device: Option<String>) -> Self {
        Self {
            paths,
            device,
            mouse: None,
        }
    }

    /// The config root, for frontends that need to show it.
    pub fn paths(&self) -> &Paths {
        &self.paths
    }

    fn mouse(&mut self) -> Result<&mut Mouse<HidTransport>, UiError> {
        if self.mouse.is_none() {
            let transport =
                p91_protocol::hid::open(self.device.as_deref()).map_err(DeviceError::from)?;
            self.mouse = Some(Mouse::attach(transport)?);
        }
        Ok(self.mouse.as_mut().expect("attached above"))
    }

    fn with_mouse<R>(
        &mut self,
        action: impl FnOnce(&mut Mouse<HidTransport>) -> Result<R, UiError>,
    ) -> Result<R, UiError> {
        let result = {
            let mouse = self.mouse()?;
            action(mouse)
        };
        if result.is_err() {
            // The next call re-opens and re-identifies: this is what makes a
            // replug work without restarting the UI.
            self.mouse = None;
        }
        result
    }

    fn read_draft(&self) -> Result<Draft, UiError> {
        Ok(Draft::load_or_default(&self.paths.draft_file())?)
    }

    fn write_draft(&self, draft: &Draft) -> Result<(), UiError> {
        draft.save(&self.paths.draft_file())?;
        Ok(())
    }
}

impl Backend for LiveBackend {
    fn online(&self) -> bool {
        true
    }

    fn card(&mut self, draft: &Draft) -> Result<InfoReport, UiError> {
        let draft = draft.clone();
        self.with_mouse(|mouse| {
            let firmware = usb::bcd_device(mouse.transport().path());
            Ok(p91_app::info(mouse, firmware, Some(&draft)))
        })
    }

    fn apply(&mut self, state: &MouseState) -> Result<ApplyReport, UiError> {
        let state = *state;
        self.with_mouse(|mouse| {
            // `p91_app::apply` owns the backlight: it sends `0711` after the
            // page transaction and reads it back. Doing it here would put the
            // write before the commit, which switches the LED back on.
            Ok(p91_app::apply(mouse, &state, &ApplyOptions::default())?)
        })
    }

    fn backup(&mut self, state: &MouseState) -> Result<String, UiError> {
        let state = *state;
        let paths = self.paths.clone();
        let path = self.with_mouse(|mouse| {
            let backup = p91_app::snapshot(mouse, state)?;
            let path = paths.backup_file(&backup.file_name());
            backup.save(&path)?;
            Ok(path)
        })?;
        Ok(path.display().to_string())
    }

    fn restore_latest(&mut self) -> Result<Draft, UiError> {
        let path = self.paths.newest_backup().ok_or_else(|| {
            UiError::message(format!(
                "no backups in {}; run Backup first",
                self.paths.backups_dir().display()
            ))
        })?;
        let backup = Backup::load(&path)?;
        self.with_mouse(|mouse| Ok(p91_app::restore(mouse, &backup)?))?;

        let mut draft = self.read_draft()?;
        draft.state = MouseState {
            sensitivity: backup.state.sensitivity,
            brightness: Some(backup.brightness),
            active_profile: backup.state.active_profile,
        };
        draft.dirty = false;
        draft.device = Some(backup.mouse_id.clone());
        self.write_draft(&draft)?;
        Ok(draft)
    }

    fn load_draft(&mut self) -> Result<Draft, UiError> {
        self.read_draft()
    }

    fn save_draft(&mut self, draft: &Draft) -> Result<(), UiError> {
        self.write_draft(draft)
    }

    fn profiles(&mut self) -> Vec<ProfileSummary> {
        read_profiles(&self.paths)
    }

    fn load_profile(&mut self, name: &str) -> Result<Draft, UiError> {
        let profile = Profile::load(&self.paths.profile_file(name))?;
        let mut draft = self.read_draft()?;
        draft.state = profile.to_state();
        draft.dirty = true;
        self.write_draft(&draft)?;
        Ok(draft)
    }

    fn save_profile(&mut self, name: &str, draft: &Draft) -> Result<(), UiError> {
        let mut profile = Profile::from_state(name, &draft.state);
        profile.mouse_id = draft.device.clone();
        profile.save(&self.paths.profile_file(name))?;
        Ok(())
    }

    fn select_profile(&mut self, index: u8) -> Result<(), UiError> {
        self.with_mouse(|mouse| Ok(mouse.select_profile(index)?))
    }

    fn merger(&mut self) -> MergerStatus {
        if !cfg!(target_os = "linux") {
            return MergerStatus::unknown("systemctl is only used on Linux");
        }
        match systemctl(&["is-active", MERGER_UNIT]) {
            Ok(answer) => MergerStatus {
                state: MergerState::parse(&answer),
                detail: answer,
            },
            Err(error) => MergerStatus::unknown(error),
        }
    }

    fn merger_command(&mut self, command: MergerCommand) -> Result<(), UiError> {
        if !cfg!(target_os = "linux") {
            return Err(UiError::message("systemctl is only used on Linux"));
        }
        systemctl_run(&[command.verb(), MERGER_UNIT]).map_err(UiError::message)
    }
}

/// List `*.toml` presets, skipping files that do not parse.
pub fn read_profiles(paths: &Paths) -> Vec<ProfileSummary> {
    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir(paths.profiles_dir()) else {
        return out;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|ext| ext.to_str()) != Some("toml") {
            continue;
        }
        let Some(name) = path.file_stem().and_then(|stem| stem.to_str()) else {
            continue;
        };
        let Ok(profile) = Profile::load(&path) else {
            continue;
        };
        out.push(ProfileSummary {
            name: name.to_owned(),
            dpi: profile.sensitivity.dpi,
            mode: profile.sensitivity.mode,
            profile: profile.profile,
            brightness: profile.brightness,
        });
    }
    out.sort_by(|left, right| left.name.cmp(&right.name));
    out
}

fn systemctl(args: &[&str]) -> Result<String, String> {
    let output = Command::new("systemctl")
        .arg("--user")
        .args(args)
        .output()
        .map_err(|error| format!("systemctl: {error}"))?;
    let stdout = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    if !stdout.is_empty() {
        return Ok(stdout);
    }
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
    if output.status.success() {
        Ok(String::new())
    } else if stderr.is_empty() {
        Err(format!("systemctl exited with {}", output.status))
    } else {
        Err(stderr)
    }
}

fn systemctl_run(args: &[&str]) -> Result<(), String> {
    let output = Command::new("systemctl")
        .arg("--user")
        .args(args)
        .output()
        .map_err(|error| format!("systemctl: {error}"))?;
    if output.status.success() {
        return Ok(());
    }
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
    if stderr.is_empty() {
        Err(format!("systemctl exited with {}", output.status))
    } else {
        Err(stderr)
    }
}

/// The sample the offline preview shows: the numbers of the unit used for the
/// Linux runs (`B97B588E`, 1000 Hz, magic `cb95c11f`).
pub const SAMPLE_MOUSE_ID: &str = "B97B588E";

/// In-memory backend for tests, `--snapshot` and the GUI preview.
///
/// It never touches hardware and only keeps its own state, but it behaves like
/// the real thing: apply updates the "device" magic, profiles are saved and
/// loaded, and `restore` brings the initial snapshot back.
pub struct OfflineBackend {
    draft: Draft,
    initial: Draft,
    applied: MouseState,
    profiles: Vec<ProfileSummary>,
    backups: usize,
    merger: MergerState,
    profile: u8,
}

impl Default for OfflineBackend {
    fn default() -> Self {
        let state = MouseState {
            sensitivity: p91_device::Sensitivity {
                dpi: 1600,
                mode: 1,
                ..MouseState::default().sensitivity
            },
            brightness: Some(2),
            ..MouseState::default()
        };
        let draft = Draft {
            device: Some(SAMPLE_MOUSE_ID.to_owned()),
            state,
            dirty: false,
            ..Draft::default()
        };
        let profiles = vec![
            ProfileSummary {
                name: String::from("fps"),
                dpi: 3200,
                mode: 2,
                profile: 0,
                brightness: Some(3),
            },
            ProfileSummary {
                name: String::from("work"),
                dpi: 1200,
                mode: 1,
                profile: 1,
                brightness: Some(1),
            },
        ];
        Self {
            initial: draft.clone(),
            applied: draft.state,
            draft,
            profiles,
            backups: 0,
            merger: MergerState::Inactive,
            profile: 0,
        }
    }
}

impl OfflineBackend {
    /// Fresh preview backend with the sample draft.
    pub fn new() -> Self {
        Self::default()
    }

    /// The draft the sample carries, for `--snapshot --screen …`.
    pub fn draft(&self) -> &Draft {
        &self.draft
    }

    /// Slot the sample was switched to, for tests.
    pub fn selected_profile(&self) -> u8 {
        self.profile
    }

    fn magic(&self) -> String {
        p91_app::TransactionReport::dry_run(&self.applied, DEFAULT_BLOCK)
            .map(|report| report.expected_magic)
            .unwrap_or_else(|_| String::from("00000000"))
    }
}

impl Backend for OfflineBackend {
    fn online(&self) -> bool {
        false
    }

    fn card(&mut self, draft: &Draft) -> Result<InfoReport, UiError> {
        Ok(InfoReport {
            model: String::from("A4Tech Bloody P91"),
            vendor_id: String::from("09da"),
            product_id: String::from("3110"),
            mouse_id: String::from(SAMPLE_MOUSE_ID),
            firmware: Some(String::from("0x0012")),
            poll_rate_hz: 1000,
            sensitivity_block: DEFAULT_BLOCK,
            profile_block: 0x65,
            initialized: true,
            brightness: self.applied.brightness,
            magic_sensitivity: Some(self.magic()),
            magic_profile: Some(String::from("056564f8")),
            draft: Some(p91_app::DraftSummary::from_draft(draft)),
        })
    }

    fn apply(&mut self, state: &MouseState) -> Result<ApplyReport, UiError> {
        self.applied = *state;
        Ok(ApplyReport {
            outcome: "already-applied",
            magic: Some(self.magic()),
            verified: true,
            dpi: state.sensitivity.dpi,
            profile: state.active_profile,
            brightness: state.brightness,
        })
    }

    fn backup(&mut self, _state: &MouseState) -> Result<String, UiError> {
        self.backups += 1;
        Ok(format!(
            "~/.config/p91mouse/backups/p91-{SAMPLE_MOUSE_ID}-offline.json"
        ))
    }

    fn restore_latest(&mut self) -> Result<Draft, UiError> {
        if self.backups == 0 {
            return Err(UiError::message(
                "no backups in the offline preview; press Backup first",
            ));
        }
        self.draft = self.initial.clone();
        self.draft.dirty = false;
        self.applied = self.draft.state;
        Ok(self.draft.clone())
    }

    fn load_draft(&mut self) -> Result<Draft, UiError> {
        Ok(self.draft.clone())
    }

    fn save_draft(&mut self, draft: &Draft) -> Result<(), UiError> {
        self.draft = draft.clone();
        Ok(())
    }

    fn profiles(&mut self) -> Vec<ProfileSummary> {
        self.profiles.clone()
    }

    fn load_profile(&mut self, name: &str) -> Result<Draft, UiError> {
        let summary = self
            .profiles
            .iter()
            .find(|profile| profile.name == name)
            .ok_or_else(|| UiError::message(format!("no profile named {name}")))?
            .clone();
        self.draft.state = MouseState {
            sensitivity: p91_device::Sensitivity {
                dpi: summary.dpi,
                mode: summary.mode,
                ..self.draft.state.sensitivity
            },
            brightness: summary.brightness,
            active_profile: summary.profile,
        };
        self.draft.dirty = true;
        Ok(self.draft.clone())
    }

    fn save_profile(&mut self, name: &str, draft: &Draft) -> Result<(), UiError> {
        let summary = ProfileSummary {
            name: name.to_owned(),
            dpi: draft.state.sensitivity.dpi,
            mode: draft.state.sensitivity.mode,
            profile: draft.state.active_profile,
            brightness: draft.state.brightness,
        };
        self.profiles.retain(|profile| profile.name != name);
        self.profiles.push(summary);
        self.profiles
            .sort_by(|left, right| left.name.cmp(&right.name));
        Ok(())
    }

    fn select_profile(&mut self, index: u8) -> Result<(), UiError> {
        self.profile = index;
        Ok(())
    }

    fn merger(&mut self) -> MergerStatus {
        MergerStatus {
            state: self.merger,
            detail: String::from("offline preview"),
        }
    }

    fn merger_command(&mut self, command: MergerCommand) -> Result<(), UiError> {
        self.merger = match command {
            MergerCommand::Start | MergerCommand::Restart => MergerState::Active,
            MergerCommand::Stop => MergerState::Inactive,
        };
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profile_names_are_sanitised() {
        assert_eq!(
            sanitize_profile_name("  my profile/1 "),
            Some(String::from("my-profile-1"))
        );
        assert_eq!(
            sanitize_profile_name("../etc/passwd"),
            Some(String::from("etc-passwd"))
        );
        assert_eq!(
            sanitize_profile_name("Кириллица"),
            Some(String::from("Кириллица"))
        );
        assert_eq!(sanitize_profile_name("   "), None);
        assert_eq!(sanitize_profile_name(".."), None);
    }

    #[test]
    fn offline_apply_moves_the_device_magic() {
        let mut backend = OfflineBackend::new();
        let draft = backend.load_draft().unwrap();
        let before = backend.card(&draft).unwrap().magic_sensitivity.unwrap();

        let mut state = draft.state;
        state.sensitivity.dpi = 3200;
        let report = backend.apply(&state).unwrap();

        assert!(report.verified);
        assert_eq!(report.dpi, 3200);
        let after = backend.card(&draft).unwrap().magic_sensitivity.unwrap();
        assert_ne!(before, after, "apply must change the device magic");
    }

    #[test]
    fn offline_restore_needs_a_backup_first() {
        let mut backend = OfflineBackend::new();
        assert!(backend.restore_latest().is_err());
        backend.backup(&MouseState::default()).unwrap();
        let draft = backend.restore_latest().unwrap();
        assert!(!draft.dirty);
        assert_eq!(draft.state.sensitivity.dpi, 1600);
    }

    #[test]
    fn read_profiles_skips_broken_files() {
        let root = std::env::temp_dir().join(format!("p91-ui-profiles-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let paths = Paths::with_root(&root);
        paths.ensure().unwrap();

        let profile = Profile::from_state("alpha", &MouseState::default());
        profile.save(&paths.profile_file("alpha")).unwrap();
        std::fs::write(paths.profile_file("broken"), "not toml").unwrap();

        let listed = read_profiles(&paths);
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].name, "alpha");
        assert_eq!(listed[0].dpi, MouseState::default().sensitivity.dpi);

        std::fs::remove_dir_all(&root).ok();
    }
}
