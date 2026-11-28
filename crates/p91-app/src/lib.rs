//! Application layer: use cases that combine the device with files.
//!
//! The CLI and (later) the TUI/GUI only call into this crate; it owns the
//! "draft → verify → apply" workflow and the on-disk formats.

pub mod backup;
pub mod error;
pub mod paths;
pub mod profile;
pub mod reports;
pub mod time;

pub use backup::{Backup, PageDump};
pub use error::AppError;
pub use paths::Paths;
pub use profile::{Draft, Profile};
pub use reports::{ApplyReport, DeviceReport, DraftSummary, InfoReport, TransactionReport};

use p91_device::{ApplyOptions, ApplyOutcome, Mouse, MouseState, Passport};
use p91_protocol::hex;
use p91_protocol::{Transport, PRODUCT_ID, VENDOR_ID};

/// Device card: everything the mouse can tell about itself, plus the draft.
pub fn info<T: Transport>(
    mouse: &mut Mouse<T>,
    firmware: Option<String>,
    draft: Option<&Draft>,
) -> InfoReport {
    let passport: Passport = mouse.passport().clone();
    let brightness = mouse.read_brightness().ok();
    let magic_sensitivity = mouse
        .read_magic(passport.sensitivity_block)
        .ok()
        .map(|magic| hex::to_hex(&magic));
    let magic_profile = mouse
        .read_magic(passport.profile_block)
        .ok()
        .map(|magic| hex::to_hex(&magic));

    InfoReport {
        model: String::from("A4Tech Bloody P91"),
        vendor_id: format!("{VENDOR_ID:04x}"),
        product_id: format!("{PRODUCT_ID:04x}"),
        mouse_id: passport.mouse_id_hex(),
        firmware,
        poll_rate_hz: passport.poll_rate_hz,
        sensitivity_block: passport.sensitivity_block,
        profile_block: passport.profile_block,
        initialized: !passport.is_blank(),
        brightness,
        magic_sensitivity,
        magic_profile,
        draft: draft.map(DraftSummary::from_draft),
    }
}

/// Send a state to the mouse, one atomic transaction.
pub fn apply<T: Transport>(
    mouse: &mut Mouse<T>,
    state: &MouseState,
    options: &ApplyOptions,
) -> Result<ApplyReport, AppError> {
    let outcome: ApplyOutcome = mouse.apply(state, options)?;
    // The backlight is not part of the page transaction, and the commit /
    // calibration reloads the LED level from the profile. Sending `0711`
    // before `apply` therefore switched the light back on while the stored
    // level already read 0 (found on hardware in stage 7). It goes last.
    if let Some(target) = state.brightness {
        sync_brightness(mouse, target)?;
    }
    Ok(ApplyReport::new(state, &outcome))
}

/// Write the pinned backlight level and read it back.
///
/// The write is unconditional: the page transaction lights the LED from the
/// profile without changing the stored level, so after `apply` the device can
/// read `0` while the light is still on (confirmed on hardware). Skipping the
/// write when the read already matches would leave exactly that state. The
/// read-back only proves the level was stored; the LED state is not readable.
///
/// The first `0711` right after a transaction is dropped while the mouse is
/// still busy persisting the pages to flash (read-back gave the old level), so
/// the write is retried with a short pause.
fn sync_brightness<T: Transport>(mouse: &mut Mouse<T>, target: u8) -> Result<(), AppError> {
    const ATTEMPTS: usize = 8;
    const PAUSE: std::time::Duration = std::time::Duration::from_millis(50);

    let mut last = None;
    for attempt in 0..ATTEMPTS {
        mouse.set_brightness(target)?;
        match mouse.read_brightness() {
            Ok(actual) if actual == target => return Ok(()),
            Ok(actual) => last = Some(actual),
            Err(_) => {}
        }
        if attempt + 1 < ATTEMPTS {
            std::thread::sleep(PAUSE);
        }
    }
    Err(AppError::other(match last {
        Some(actual) => format!("brightness {target} did not stick: the mouse reads back {actual}"),
        None => format!("brightness {target} did not stick: the mouse does not answer the read"),
    }))
}

/// Snapshot everything readable before a write.
pub fn snapshot<T: Transport>(mouse: &mut Mouse<T>, state: MouseState) -> Result<Backup, AppError> {
    let passport = mouse.passport().clone();
    let brightness = mouse
        .read_brightness()
        .ok()
        .or(state.brightness)
        .unwrap_or(0);
    let magic_sensitivity = mouse
        .read_magic(passport.sensitivity_block)
        .map(|magic| hex::to_hex(&magic))?;
    let magic_profile = mouse
        .read_magic(passport.profile_block)
        .map(|magic| hex::to_hex(&magic))
        .unwrap_or_default();

    Ok(Backup {
        schema: backup::SCHEMA,
        created: String::new(),
        unix_seconds: 0,
        mouse_id: passport.mouse_id_hex(),
        poll_rate_hz: passport.poll_rate_hz,
        sensitivity_block: passport.sensitivity_block,
        profile_block: passport.profile_block,
        brightness,
        magic_sensitivity,
        magic_profile,
        state: MouseState {
            brightness: Some(brightness),
            ..state
        },
        pages: None,
    }
    .with_now())
}

/// Put a backup back: byte-for-byte when it has pages, otherwise by re-sending
/// the stored state.
pub fn restore<T: Transport>(
    mouse: &mut Mouse<T>,
    backup: &Backup,
) -> Result<ApplyReport, AppError> {
    if let Some(pages) = &backup.pages {
        let mut decoded = [(0u8, [0u8; PAGE_LEN]); PAGE_COUNT];
        for (slot, dump) in decoded.iter_mut().zip(pages.iter()) {
            let bytes = hex::from_hex(&dump.data)
                .map_err(|error| AppError::other(format!("backup page {}: {error}", dump.page)))?;
            let mut payload = [0u8; PAGE_LEN];
            if bytes.len() != payload.len() {
                return Err(AppError::other(format!(
                    "backup page {} has {} bytes, expected {PAGE_LEN}",
                    dump.page,
                    bytes.len()
                )));
            }
            payload.copy_from_slice(&bytes);
            *slot = (dump.page, payload);
        }
        mouse.write_pages(decoded)?;
        // Same reason as in `apply`: after the pages, never before them.
        sync_brightness(mouse, backup.brightness)?;
        return Ok(ApplyReport {
            outcome: "restored-pages",
            magic: Some(backup.magic_sensitivity.clone()),
            verified: false,
            dpi: backup.state.sensitivity.dpi,
            profile: backup.state.active_profile,
            brightness: Some(backup.brightness),
        });
    }

    let options = ApplyOptions {
        persist: true,
        verify: true,
        skip_if_equal: false,
        force: false,
    };
    let report = apply(mouse, &backup.state, &options)?;
    // A backup records the level that was on the device, which may differ from
    // a level pinned in `state`; restore must reproduce the backup, so the
    // top-level value wins.
    sync_brightness(mouse, backup.brightness)?;
    Ok(report)
}

use p91_protocol::consts::mem::{PAGE_COUNT, PAYLOAD_LEN as PAGE_LEN};
