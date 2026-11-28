//! Best-effort USB metadata (firmware revision) from sysfs.
//!
//! `bcdDevice` never travels over the vendor channel, so on Linux it is taken
//! from the USB device that owns the hidraw node. Everywhere else the value is
//! reported as unknown instead of guessing.

/// Read `bcdDevice` for the USB device behind a hidraw node, e.g. `0x0012`.
#[cfg(target_os = "linux")]
pub fn bcd_device(hidraw_path: &str) -> Option<String> {
    use std::path::{Path, PathBuf};

    let name = Path::new(hidraw_path).file_name()?;
    // `/sys/class/hidraw/hidrawN/device` is a symlink into `/sys/devices/...`;
    // resolving it first is what makes the walk reach the USB device that owns
    // `bcdDevice`. Skipping this step is why the first Linux run printed
    // `firmware: unknown`.
    let link = PathBuf::from("/sys/class/hidraw").join(name).join("device");
    let mut dir = std::fs::canonicalize(link).ok()?;
    for _ in 0..6 {
        if let Ok(text) = std::fs::read_to_string(dir.join("bcdDevice")) {
            let text = text.trim().to_owned();
            if !text.is_empty() {
                return Some(format!("0x{text}"));
            }
        }
        dir = dir.parent()?.to_path_buf();
    }
    None
}

/// Read `bcdDevice` for the USB device behind a hidraw node.
#[cfg(not(target_os = "linux"))]
pub fn bcd_device(_hidraw_path: &str) -> Option<String> {
    None
}
