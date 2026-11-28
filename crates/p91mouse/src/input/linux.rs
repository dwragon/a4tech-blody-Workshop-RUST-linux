//! Raw evdev + uinput glue for `fix-input --native`.
//!
//! Only the ioctls the merger needs are declared here instead of pulling a
//! wrapper crate: `libc` already provides `input_event`, `pollfd`, `input_id`
//! and the syscall wrappers, and these declarations follow `linux/uinput.h` and
//! `linux/input.h` literally.
//!
//! # Safety
//!
//! Every `unsafe` block is a raw syscall on a file descriptor this module owns,
//! or a read of the `#[repr(C)]` structs the kernel defines. The fds stay open
//! for the whole lifetime of the guard types ([`GrabSet`], [`VirtualPointer`]),
//! which is also what releases the grab and destroys the virtual device.

use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::os::fd::{AsRawFd, RawFd};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use super::{MergePlan, EV_KEY, EV_MSC, EV_REL, EV_SYN, REL_X, REL_Y, SYN_REPORT};

/// Where the kernel's uinput device lives.
const UINPUT_PATH: &str = "/dev/uinput";

/// `EV_SYN` code for "events were lost".
const SYN_DROPPED: u16 = 0x03;

/// `BUS_USB`: the virtual device presents itself as a USB device.
const BUS_USB: u16 = 0x03;
/// Vendor of the P91, so `udev` rules and tools see the real ids.
const VENDOR: u16 = 0x09da;
/// Product of the P91.
const PRODUCT: u16 = 0x3110;
/// `bcdDevice` of the P91 (`0x0012`, BCD-encoded).
const VERSION: u16 = 0x0012;

/// `sizeof(struct input_event)` — the unit of `read(2)` on an evdev node.
const INPUT_EVENT_SIZE: usize = std::mem::size_of::<libc::input_event>();

/// `_IOC` layout from `<asm-generic/ioctl.h>`.
const IOC_NRBITS: u32 = 8;
const IOC_TYPEBITS: u32 = 8;
const IOC_SIZEBITS: u32 = 14;
const IOC_NRSHIFT: u32 = 0;
const IOC_TYPESHIFT: u32 = IOC_NRSHIFT + IOC_NRBITS;
const IOC_SIZESHIFT: u32 = IOC_TYPESHIFT + IOC_TYPEBITS;
const IOC_DIRSHIFT: u32 = IOC_SIZESHIFT + IOC_SIZEBITS;
/// `_IOC_WRITE`: the kernel reads the argument from userspace.
const IOC_WRITE: u32 = 1;
/// `_IOC_READ`: the kernel writes the result into the buffer.
const IOC_READ: u32 = 2;

/// Build an `_IOC` request number.
const fn ioc(direction: u32, kind: u8, number: u8, size: usize) -> libc::c_ulong {
    ((direction << IOC_DIRSHIFT)
        | ((kind as u32) << IOC_TYPESHIFT)
        | ((number as u32) << IOC_NRSHIFT)
        | ((size as u32) << IOC_SIZESHIFT)) as libc::c_ulong
}

/// `EVIOCGRAB`: exclusive grab of an event node (`arg` 1) or release (`arg` 0).
const EVIOCGRAB: libc::c_ulong = ioc(IOC_WRITE, b'E', 0x90, std::mem::size_of::<libc::c_int>());
/// `EVIOCGID`: `struct input_id` (bus, vendor, product, version) of the node.
const EVIOCGID: libc::c_ulong = ioc(IOC_READ, b'E', 0x02, std::mem::size_of::<libc::input_id>());
/// Bytes of the `REL_*` bitset [`EVIOCGBIT_REL`] returns (64 axes is plenty).
const REL_WORDS: usize = 8;
/// `EVIOCGBIT(EV_REL)`: which relative axes the opened node reports.
const EVIOCGBIT_REL: libc::c_ulong = ioc(IOC_READ, b'E', 0x20 + EV_REL as u8, REL_WORDS);
/// `UI_DEV_CREATE`.
const UI_DEV_CREATE: libc::c_ulong = ioc(0, b'U', 1, 0);
/// `UI_DEV_DESTROY`.
const UI_DEV_DESTROY: libc::c_ulong = ioc(0, b'U', 2, 0);
/// `UI_DEV_SETUP`.
const UI_DEV_SETUP: libc::c_ulong = ioc(IOC_WRITE, b'U', 3, std::mem::size_of::<UinputSetup>());
/// `UI_SET_EVBIT`.
const UI_SET_EVBIT: libc::c_ulong = ioc(IOC_WRITE, b'U', 100, std::mem::size_of::<libc::c_int>());
/// `UI_SET_KEYBIT`.
const UI_SET_KEYBIT: libc::c_ulong = ioc(IOC_WRITE, b'U', 101, std::mem::size_of::<libc::c_int>());
/// `UI_SET_RELBIT`.
const UI_SET_RELBIT: libc::c_ulong = ioc(IOC_WRITE, b'U', 102, std::mem::size_of::<libc::c_int>());
/// `UI_SET_MSCBIT`.
const UI_SET_MSCBIT: libc::c_ulong = ioc(IOC_WRITE, b'U', 104, std::mem::size_of::<libc::c_int>());

/// `struct uinput_setup` from `linux/uinput.h`.
#[repr(C)]
struct UinputSetup {
    id: libc::input_id,
    name: [libc::c_char; 80],
    ff_effects_max: u32,
}

impl UinputSetup {
    /// Fill in the identity of the virtual P91.
    fn new(name: &str) -> Self {
        // All-zero bytes are a valid `uinput_setup`; only the name needs care.
        let mut setup: Self = unsafe { std::mem::zeroed() };
        setup.id = libc::input_id {
            bustype: BUS_USB,
            vendor: VENDOR,
            product: PRODUCT,
            version: VERSION,
        };
        for (slot, byte) in setup.name.iter_mut().zip(name.as_bytes()) {
            *slot = *byte as libc::c_char;
        }
        setup
    }
}

/// `ioctl` with an integer/pointer-sized argument.
fn ioctl(fd: RawFd, request: libc::c_ulong, value: libc::c_ulong) -> io::Result<()> {
    if unsafe { libc::ioctl(fd, request, value) } < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

/// `ioctl` whose argument is a pointer the kernel only reads (`UI_DEV_SETUP`).
fn ioctl_ptr<T>(fd: RawFd, request: libc::c_ulong, value: &T) -> io::Result<()> {
    if unsafe { libc::ioctl(fd, request, value as *const T) } < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

/// `ioctl` that fills a struct in place (`EVIOCGID`).
///
/// Separate from [`ioctl_ptr`] on purpose: the kernel writes through this
/// pointer, so a shared reference would break Rust's aliasing rules even though
/// the backing local is mutable.
fn ioctl_mut_ptr<T>(fd: RawFd, request: libc::c_ulong, value: &mut T) -> io::Result<()> {
    if unsafe { libc::ioctl(fd, request, value as *mut T) } < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

/// Can this process create a uinput device?
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum UinputStatus {
    /// `/dev/uinput` exists and is writable.
    Ready,
    /// The module is not loaded / the node is absent.
    Missing,
    /// The node exists but this user may not open it.
    NoAccess(String),
}

impl UinputStatus {
    /// Short word for logs and the `--json` report.
    pub(super) fn label(&self) -> &'static str {
        match self {
            Self::Ready => "ready",
            Self::Missing => "missing",
            Self::NoAccess(_) => "not writable",
        }
    }
}

/// Probe `/dev/uinput` without creating anything.
pub(super) fn uinput_status() -> UinputStatus {
    let path = Path::new(UINPUT_PATH);
    if !path.exists() {
        return UinputStatus::Missing;
    }
    match OpenOptions::new().write(true).open(path) {
        Ok(_) => UinputStatus::Ready,
        Err(error) => UinputStatus::NoAccess(error.to_string()),
    }
}

/// Why a relay loop ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum RunOutcome {
    /// Ctrl-C / SIGTERM: shut down cleanly.
    Stopped,
    /// The grabbed node disappeared (unplug, suspend): rescan and start over.
    Disconnected,
}

/// `SIGINT`/`SIGTERM` flag. The poll timeout bounds the reaction delay.
static STOP: AtomicBool = AtomicBool::new(false);

extern "C" fn handle_stop(_signal: libc::c_int) {
    STOP.store(true, Ordering::SeqCst);
}

/// Ask the process to stop on Ctrl-C / SIGTERM instead of being killed.
///
/// A killed process would release the grab and destroy the virtual device via
/// the kernel anyway, but a clean shutdown releases them in order and lets
/// systemd record `Deactivated successfully` instead of `signal=TERM`.
pub(super) fn install_stop_handler() {
    // The double cast is what `libc` expects; `as libc::sighandler_t` directly
    // from a function item warns (`function_casts_as_integer`).
    let handler = handle_stop as *const () as libc::sighandler_t;
    unsafe {
        libc::signal(libc::SIGINT, handler);
        libc::signal(libc::SIGTERM, handler);
    }
}

/// Has a stop signal arrived?
pub(super) fn stop_requested() -> bool {
    STOP.load(Ordering::SeqCst)
}

/// The single virtual pointer the merger writes into.
pub(super) struct VirtualPointer {
    file: File,
}

impl VirtualPointer {
    /// Create `/dev/uinput` and declare the union of the grabbed capabilities.
    ///
    /// `UI_DEV_SETUP` must come before `UI_DEV_CREATE`, and capabilities can
    /// only be set before the setup ioctl — that is why they are fixed for the
    /// lifetime of the device (a replug with new axes needs a restart).
    pub(super) fn create(plan: &MergePlan) -> io::Result<Self> {
        let file = OpenOptions::new().write(true).open(UINPUT_PATH)?;
        let fd = file.as_raw_fd();
        if !plan.rel.is_empty() {
            ioctl(fd, UI_SET_EVBIT, libc::c_ulong::from(EV_REL))?;
            for bit in plan.rel.bits() {
                ioctl(fd, UI_SET_RELBIT, libc::c_ulong::from(bit))?;
            }
        }
        if !plan.key.is_empty() {
            ioctl(fd, UI_SET_EVBIT, libc::c_ulong::from(EV_KEY))?;
            for bit in plan.key.bits() {
                ioctl(fd, UI_SET_KEYBIT, libc::c_ulong::from(bit))?;
            }
        }
        if !plan.msc.is_empty() {
            ioctl(fd, UI_SET_EVBIT, libc::c_ulong::from(EV_MSC))?;
            for bit in plan.msc.bits() {
                ioctl(fd, UI_SET_MSCBIT, libc::c_ulong::from(bit))?;
            }
        }
        ioctl_ptr(fd, UI_DEV_SETUP, &UinputSetup::new(super::VIRTUAL_NAME))?;
        ioctl(fd, UI_DEV_CREATE, 0)?;
        Ok(Self { file })
    }

    /// Write one `input_event` to the virtual device.
    fn emit(&self, event: &libc::input_event) -> io::Result<()> {
        // SAFETY: `input_event` is `#[repr(C)]` plain data; the slice covers
        // exactly one fully initialised value.
        let bytes = unsafe {
            std::slice::from_raw_parts(
                (event as *const libc::input_event).cast::<u8>(),
                INPUT_EVENT_SIZE,
            )
        };
        // `Write` is implemented for `&File`, and `write_all` retries partial
        // writes — a short write must never split an event.
        let mut file = &self.file;
        file.write_all(bytes)
    }
}

impl Drop for VirtualPointer {
    fn drop(&mut self) {
        // Destroying the device also releases every key it reported down.
        let _ = ioctl(self.file.as_raw_fd(), UI_DEV_DESTROY, 0);
    }
}

/// One grabbed event node.
struct Source {
    file: File,
    /// Index in `MergePlan::sources`, used for ownership checks.
    index: usize,
    /// Did this source contribute to the current frame?
    forwarded: bool,
}

impl Drop for Source {
    fn drop(&mut self) {
        // Closing the fd releases the grab too; being explicit documents the
        // order (ungrab, then the virtual device is destroyed).
        let _ = ioctl(self.file.as_raw_fd(), EVIOCGRAB, 0);
    }
}

/// True when the opened node is the P91 pointer: the right USB ids **and**
/// relative motion axes.
///
/// The second motion node of the P91 (`event8` on the test machine) has neither
/// a `by-id` nor a `by-path` alias, so the plan has to name it by its event
/// number. That number belongs to whichever device enumerated last, so between
/// the sysfs scan and the `open` it can already point at the touchpad or at the
/// vendor node of the mouse. Grabbing the former would kill the touchpad,
/// grabbing the latter would silently stop the cursor, hence the check before
/// `EVIOCGRAB`; a mismatch is reported as "not found", which makes the caller
/// rescan instead of failing.
fn is_p91_pointer(fd: RawFd) -> io::Result<bool> {
    let mut id: libc::input_id = unsafe { std::mem::zeroed() };
    ioctl_mut_ptr(fd, EVIOCGID, &mut id)?;
    if !has_p91_usb_ids(&id) {
        return Ok(false);
    }
    let mut bits = [0u8; REL_WORDS];
    if unsafe { libc::ioctl(fd, EVIOCGBIT_REL, bits.as_mut_ptr()) } < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(reports_motion(&bits))
}

/// The USB identity half of [`is_p91_pointer`], split out to be testable
/// without a device.
fn has_p91_usb_ids(id: &libc::input_id) -> bool {
    id.vendor == VENDOR && id.product == PRODUCT
}

/// The motion half: both relative axes, read from `EVIOCGBIT(EV_REL)` bits.
fn reports_motion(rel_bits: &[u8]) -> bool {
    has_bit(rel_bits, REL_X) && has_bit(rel_bits, REL_Y)
}

/// Test bit `code` in an `EVIOCGBIT` bitset.
fn has_bit(bits: &[u8], code: u16) -> bool {
    let index = usize::from(code) / 8;
    bits.get(index)
        .is_some_and(|byte| byte & (1 << (code % 8)) != 0)
}

/// All grabbed nodes of one run.
struct GrabSet {
    sources: Vec<Source>,
}

impl GrabSet {
    /// Open and grab every planned node.
    ///
    /// If any step fails the already-grabbed nodes are released by `Drop`, so a
    /// half-acquired set never leaves the mouse dead.
    fn acquire(plan: &MergePlan) -> io::Result<Self> {
        let mut sources = Vec::with_capacity(plan.sources.len());
        for (index, source) in plan.sources.iter().enumerate() {
            let file = OpenOptions::new()
                // Non-blocking: `read` must return EAGAIN instead of parking the
                // thread, the poll loop below is what waits.
                .custom_flags(libc::O_NONBLOCK | libc::O_CLOEXEC)
                .read(true)
                .open(&source.node.path)?;
            if !is_p91_pointer(file.as_raw_fd())? {
                return Err(io::Error::new(
                    io::ErrorKind::NotFound,
                    format!(
                        "{} is not the P91 pointer any more (the event number was reused); \
                         rescanning",
                        source.node.path
                    ),
                ));
            }
            ioctl(file.as_raw_fd(), EVIOCGRAB, 1)?;
            sources.push(Source {
                file,
                index,
                forwarded: false,
            });
        }
        Ok(Self { sources })
    }
}

/// Relay events until a signal or a disconnect.
pub(super) fn run(plan: &MergePlan, pointer: &VirtualPointer) -> io::Result<RunOutcome> {
    let mut grab = match GrabSet::acquire(plan) {
        Ok(grab) => grab,
        // The node vanished or was reused between the scan and the grab: the
        // caller rescans, which is exactly what an unplug does.
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Ok(RunOutcome::Disconnected);
        }
        Err(error) => return Err(error),
    };
    loop {
        if stop_requested() {
            return Ok(RunOutcome::Stopped);
        }
        let mut fds: Vec<libc::pollfd> = grab
            .sources
            .iter()
            .map(|source| libc::pollfd {
                fd: source.file.as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            })
            .collect();
        // The timeout bounds how long a Ctrl-C waits for the next mouse event.
        let ready = unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as libc::nfds_t, 250) };
        if ready < 0 {
            let error = io::Error::last_os_error();
            if error.kind() == io::ErrorKind::Interrupted {
                continue;
            }
            return Err(error);
        }
        if ready == 0 {
            continue;
        }
        for (source, polled) in grab.sources.iter_mut().zip(&fds) {
            let hangup = polled.revents & (libc::POLLERR | libc::POLLHUP | libc::POLLNVAL) != 0;
            if polled.revents & libc::POLLIN == 0 && !hangup {
                continue;
            }
            match pump(source, plan, pointer) {
                Ok(()) => {}
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {}
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(error) if is_disconnect(&error) => return Ok(RunOutcome::Disconnected),
                Err(error) => return Err(error),
            }
            if hangup {
                return Ok(RunOutcome::Disconnected);
            }
        }
    }
}

/// `ENODEV`/`EBADF` mean the node is gone, not that the merge is broken.
fn is_disconnect(error: &io::Error) -> bool {
    matches!(error.raw_os_error(), Some(libc::ENODEV) | Some(libc::EBADF))
}

/// Drain everything currently queued on one node.
fn pump(source: &mut Source, plan: &MergePlan, pointer: &VirtualPointer) -> io::Result<()> {
    // SAFETY: `input_event` is plain C data; an all-zero buffer is valid.
    let mut events: [libc::input_event; 64] = unsafe { std::mem::zeroed() };
    loop {
        let read = unsafe {
            libc::read(
                source.file.as_raw_fd(),
                events.as_mut_ptr().cast(),
                INPUT_EVENT_SIZE * events.len(),
            )
        };
        if read < 0 {
            let error = io::Error::last_os_error();
            return if error.kind() == io::ErrorKind::WouldBlock {
                Ok(())
            } else {
                Err(error)
            };
        }
        if read == 0 {
            return Ok(());
        }
        let count = usize::try_from(read).unwrap_or(0) / INPUT_EVENT_SIZE;
        for event in &events[..count] {
            relay(source, plan, pointer, event)?;
        }
    }
}

/// Decide what one event of one source does to the virtual device.
///
/// Relative motion needs no state: dropping a duplicate `REL_X` only removes
/// the second application of the same movement. Buttons are forwarded per owner
/// as well, so a button that both nodes report cannot toggle twice.
fn relay(
    source: &mut Source,
    plan: &MergePlan,
    pointer: &VirtualPointer,
    event: &libc::input_event,
) -> io::Result<()> {
    match event.type_ {
        EV_SYN if event.code == SYN_REPORT => {
            // Only close frames this source actually contributed to; the other
            // sources' empty frames would otherwise split a real frame.
            if source.forwarded {
                pointer.emit(event)?;
                source.forwarded = false;
            }
            Ok(())
        }
        EV_SYN if event.code == SYN_DROPPED => {
            // The kernel dropped events for this fd (slow userspace). Absolute
            // state would need a resync; relative motion just continues.
            source.forwarded = false;
            Ok(())
        }
        EV_SYN => Ok(()),
        EV_REL | EV_KEY | EV_MSC => {
            if !plan.forwards(source.index, event.type_, event.code) {
                return Ok(());
            }
            pointer.emit(event)?;
            source.forwarded = true;
            Ok(())
        }
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::{ioc, UinputSetup, IOC_WRITE};

    #[test]
    fn ioctl_numbers_match_the_kernel_headers() {
        // EVIOCGRAB and the UI_SET_*BIT family as `linux/input.h` and
        // `linux/uinput.h` define them; these numbers are ABI, not guesses.
        assert_eq!(super::EVIOCGRAB, 0x4004_4590);
        assert_eq!(super::UI_SET_EVBIT, 0x4004_5564);
        assert_eq!(super::UI_SET_KEYBIT, 0x4004_5565);
        assert_eq!(super::UI_SET_RELBIT, 0x4004_5566);
        assert_eq!(super::UI_DEV_CREATE, 0x5501);
        assert_eq!(super::UI_DEV_DESTROY, 0x5502);
    }

    #[test]
    fn ioctl_helper_encodes_size_and_type() {
        // `_IOW('x', 1, int)`.
        assert_eq!(ioc(IOC_WRITE, b'x', 1, 4), 0x4004_7801);
    }

    #[test]
    fn identity_ioctls_match_the_kernel_headers() {
        // `_IOR('E', 0x02, struct input_id)` (8 bytes).
        assert_eq!(super::EVIOCGID, 0x8008_4502);
        // `_IOR('E', 0x22, char[8])` = `EVIOCGBIT(EV_REL, 8)`.
        assert_eq!(super::EVIOCGBIT_REL, 0x8008_4522);
    }

    #[test]
    fn p91_identity_needs_both_usb_ids_and_motion() {
        // `struct input_id` of the mouse as the kernel reports it.
        let p91 = libc::input_id {
            bustype: 0x03,
            vendor: super::VENDOR,
            product: super::PRODUCT,
            version: 0x0111,
        };
        let motion = [0b0000_0011];
        assert!(super::has_p91_usb_ids(&p91));
        assert!(super::reports_motion(&motion));

        // A reused event number usually belongs to unrelated hardware: the
        // touchpad of the test machine has vendor 0x04f3.
        let touchpad = libc::input_id {
            vendor: 0x04f3,
            product: 0x3151,
            ..p91
        };
        assert!(!super::has_p91_usb_ids(&touchpad));
        // Same vendor, different product is still not the P91 (the vendor
        // ships many mice behind the same `09da` prefix).
        let sibling = libc::input_id {
            product: 0x3111,
            ..p91
        };
        assert!(!super::has_p91_usb_ids(&sibling));

        // Motion needs both axes: `REL_X` alone is a scroll wheel or a
        // horizontal-only node, not a pointer.
        assert!(!super::reports_motion(&[0b0000_0001]));
        assert!(!super::reports_motion(&[0b0000_0010]));
        // `event7` of the P91: `REL_WHEEL|REL_HWHEEL` only.
        assert!(!super::reports_motion(&[0, 0b0000_1001]));
        assert!(!super::reports_motion(&[]));
    }

    #[test]
    fn has_bit_reads_the_eviocgbit_layout() {
        // REL_X (0) and REL_Y (1) in the first byte, REL_WHEEL (8) in the second.
        let bits = [0b0000_0011, 0b0000_0001];
        assert!(super::has_bit(&bits, crate::input::REL_X));
        assert!(super::has_bit(&bits, crate::input::REL_Y));
        assert!(super::has_bit(&bits, 8));
        assert!(!super::has_bit(&bits, 2));
        // Out of range never panics and never reports a phantom axis.
        assert!(!super::has_bit(&bits, 64));
    }

    #[test]
    fn setup_has_the_layout_the_kernel_expects() {
        // `struct uinput_setup` is 92 bytes: input_id (8) + name[80] + u32.
        assert_eq!(std::mem::size_of::<UinputSetup>(), 92);
        assert_eq!(std::mem::align_of::<UinputSetup>(), 4);
    }

    #[test]
    fn setup_copies_the_name_and_keeps_it_terminated() {
        let setup = UinputSetup::new(super::super::VIRTUAL_NAME);
        let name: Vec<u8> = setup
            .name
            .iter()
            .map(|byte| *byte as u8)
            .take_while(|byte| *byte != 0)
            .collect();
        assert_eq!(String::from_utf8(name).unwrap(), super::super::VIRTUAL_NAME);
        assert_eq!(setup.id.vendor, 0x09da);
        assert_eq!(setup.id.product, 0x3110);
        assert_eq!(setup.id.bustype, super::BUS_USB);
    }
}
