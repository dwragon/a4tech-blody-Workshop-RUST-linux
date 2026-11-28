//! The real HID transport: `hidraw` on Linux, HIDAPI everywhere else.

use std::ffi::CString;

use hidapi::{HidApi, HidDevice};

use crate::consts::{
    PACKET_LEN, PRODUCT_ID, REPORT_ID, VENDOR_ID, VENDOR_INTERFACE, VENDOR_USAGE, VENDOR_USAGE_PAGE,
};
use crate::frame::Frame;
use crate::transport::{Transport, TransportError};

/// One HID collection of a Bloody P91.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Candidate {
    /// OS path (`/dev/hidrawN`, `\\?\hid#…`).
    pub path: String,
    /// USB interface number.
    pub interface: i32,
    /// HID usage page.
    pub usage_page: u16,
    /// HID usage.
    pub usage: u16,
    /// Serial number, when the device reports one.
    pub serial: Option<String>,
    /// Product string.
    pub product: Option<String>,
}

impl Candidate {
    /// Is this the vendor collection (`MI_02 & COL05`) that carries the
    /// configuration protocol?
    ///
    /// The usage pair is authoritative: on Windows every collection of `MI_02`
    /// reports `interface_number() == 2`, so matching the interface would pick
    /// the plain mouse collection (`COL02`). Backends that do not expose usage
    /// information (`usage_page == 0`) fall back to the interface number from
    /// `mouse reverse.md`.
    pub fn is_vendor_interface(&self) -> bool {
        if self.usage_page != 0 {
            return self.usage_page == VENDOR_USAGE_PAGE && self.usage == VENDOR_USAGE;
        }
        self.interface == VENDOR_INTERFACE
    }
}

/// An opened vendor channel.
pub struct HidTransport {
    device: HidDevice,
    path: String,
    // Declared last on purpose: the HIDAPI context must outlive the handle.
    _api: HidApi,
}

impl HidTransport {
    /// Path this transport was opened on.
    pub fn path(&self) -> &str {
        &self.path
    }
}

/// Enumerate every Bloody P91 collection present on the bus.
pub fn enumerate() -> Result<Vec<Candidate>, TransportError> {
    let api =
        hidapi::HidApi::new().map_err(|error| TransportError::new(format!("hidapi: {error}")))?;
    let mut out = Vec::new();
    for info in api.device_list() {
        if info.vendor_id() != VENDOR_ID || info.product_id() != PRODUCT_ID {
            continue;
        }
        out.push(Candidate {
            path: info.path().to_string_lossy().into_owned(),
            interface: info.interface_number(),
            usage_page: info.usage_page(),
            usage: info.usage(),
            serial: info.serial_number().map(str::to_owned),
            product: info.product_string().map(str::to_owned),
        });
    }
    Ok(out)
}

/// Open the vendor collection, or the collection at `path`.
pub fn open(path: Option<&str>) -> Result<HidTransport, TransportError> {
    let api = HidApi::new().map_err(|error| TransportError::new(format!("hidapi: {error}")))?;
    let target = match path {
        Some(explicit) => explicit.to_owned(),
        None => {
            let candidates: Vec<Candidate> = api
                .device_list()
                .filter(|info| info.vendor_id() == VENDOR_ID && info.product_id() == PRODUCT_ID)
                .map(|info| Candidate {
                    path: info.path().to_string_lossy().into_owned(),
                    interface: info.interface_number(),
                    usage_page: info.usage_page(),
                    usage: info.usage(),
                    serial: info.serial_number().map(str::to_owned),
                    product: info.product_string().map(str::to_owned),
                })
                .collect();
            candidates
                .iter()
                .find(|candidate| candidate.is_vendor_interface())
                .or_else(|| candidates.first())
                .map(|candidate| candidate.path.clone())
                .ok_or_else(|| {
                    TransportError::new(format!(
                        "no Bloody P91 found ({VENDOR_ID:04x}:{PRODUCT_ID:04x}); \
                         is the device connected and is the udev rule installed?"
                    ))
                })?
        }
    };
    let c_path = CString::new(target.clone())
        .map_err(|_| TransportError::new("device path contains a NUL byte"))?;
    let device = api
        .open_path(c_path.as_c_str())
        .map_err(|error| TransportError::new(format!("cannot open {target}: {error}")))?;
    Ok(HidTransport {
        device,
        path: target,
        _api: api,
    })
}

impl Transport for HidTransport {
    fn set_feature(&mut self, frame: &Frame) -> Result<(), TransportError> {
        tracing::trace!(bytes = %frame.to_hex(), "SET_FEATURE");
        self.device
            .send_feature_report(frame.as_bytes())
            .map_err(|error| TransportError::new(format!("send_feature_report: {error}")))
    }

    fn get_feature(&mut self, frame: &Frame) -> Result<Frame, TransportError> {
        // Windows (`IOCTL_HID_GET_FEATURE`) and hidraw answer with the report ID
        // followed by the whole report data, i.e. `PACKET_LEN + 1` bytes, while
        // some backends return exactly `PACKET_LEN`. Accept both shapes.
        let mut buffer = [0u8; PACKET_LEN + 1];
        buffer[0] = frame.as_bytes()[0];
        let read = self
            .device
            .get_feature_report(&mut buffer)
            .map_err(|error| TransportError::new(format!("get_feature_report: {error}")))?;
        let reply = frame_from_read(&buffer, read)?;
        tracing::trace!(
            request = %frame.to_hex(),
            reply = %reply.to_hex(),
            "GET_FEATURE"
        );
        Ok(reply)
    }

    fn describe(&self) -> String {
        format!("hid:{}", self.path)
    }
}

/// Normalise a raw feature-report read into a 64-byte [`Frame`].
///
/// A frame is `[report id][63 protocol bytes]`: the vendor tool passes a
/// 64-byte buffer to `HidD_SetFeature`, HIDAPI pads it to 65 on the wire and
/// the device answers with 65 bytes, the last of which is padding again.
/// Dropping that last byte keeps reads and writes perfectly symmetric.
fn frame_from_read(buffer: &[u8; PACKET_LEN + 1], read: usize) -> Result<Frame, TransportError> {
    let mut bytes = [0u8; PACKET_LEN];
    bytes[0] = REPORT_ID;
    match read {
        n if n == PACKET_LEN + 1 => {
            // `[report id][64 data bytes]` — keep the first 63 data bytes.
            bytes[1..].copy_from_slice(&buffer[1..PACKET_LEN]);
        }
        PACKET_LEN => {
            if buffer[0] == REPORT_ID {
                bytes.copy_from_slice(&buffer[..PACKET_LEN]);
            } else {
                // Backend stripped the report ID from a short report.
                bytes[1..].copy_from_slice(&buffer[..PACKET_LEN - 1]);
            }
        }
        other => {
            return Err(TransportError::new(format!(
                "get_feature_report returned {other} bytes (expected {PACKET_LEN} or {})",
                PACKET_LEN + 1
            )));
        }
    }
    Ok(Frame::new(bytes))
}
