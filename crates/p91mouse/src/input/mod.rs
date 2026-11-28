//! `fix-input`: one cursor for the P91, which reports motion twice.
//!
//! The mouse is a composite USB device (`09da:3110`). Two of its event nodes
//! carry `REL_X|REL_Y`: the normal pointer (`if01`, with the buttons and the
//! wheel) and a second motion-only node on the vendor interface. libinput
//! attaches both, so every movement is applied twice and the cursor jumps.
//!
//! Two ways to fix that are implemented here:
//!
//! * `fix-input` prints (or `--install` writes) an **evsieve** config — the
//!   historical way, kept because evsieve is a proven tool and the config is
//!   readable;
//! * `fix-input --native` does it **in-process**: `EVIOCGRAB` on the pointer
//!   nodes plus one `uinput` device whose capabilities are the union of the
//!   grabbed nodes. No external binary is needed.
//!
//! Both ways grab only nodes that report `REL_X` **and** `REL_Y`; keyboard and
//! media nodes of the same USB device are never grabbed.
//!
//! # Portability
//!
//! The evdev/uinput merger itself lives in `linux.rs` and is only compiled on
//! Linux, but the plan structures below are platform-neutral (the tests build
//! and check them everywhere). On other platforms nothing in the binary calls
//! them, hence the module-wide `allow(dead_code)`.
#![cfg_attr(not(target_os = "linux"), allow(dead_code))]

use p91_app::AppError;
use serde::{Serialize, Serializer};

use crate::args::{FixInputArgs, MergeMode};
use crate::handlers::Ctx;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
use linux::{RunOutcome, UinputStatus};

/// Name of the virtual pointer (`--native`). It is also how a second instance
/// recognises a device left by the first one, so it must stay stable.
pub const VIRTUAL_NAME: &str = "Bloody P91 (p91mouse)";

/// `REL_X` — horizontal motion.
pub(super) const REL_X: u16 = 0x00;
/// `REL_Y` — vertical motion.
pub(super) const REL_Y: u16 = 0x01;
/// First `BTN_MOUSE` code (`BTN_LEFT`).
pub(super) const BTN_MOUSE: u16 = 0x110;
/// First code after the mouse button range (`BTN_JOYSTICK`).
pub(super) const BTN_JOYSTICK: u16 = 0x120;

/// `EV_SYN`, `EV_KEY`, `EV_REL`, `EV_MSC`: the event types the merger relays.
pub(super) const EV_SYN: u16 = 0x00;
/// Key / button events.
pub(super) const EV_KEY: u16 = 0x01;
/// Relative axis events.
pub(super) const EV_REL: u16 = 0x02;
/// Misc events (`MSC_SCAN` and friends).
pub(super) const EV_MSC: u16 = 0x04;
/// End of one input frame.
pub(super) const SYN_REPORT: u16 = 0x00;

/// A Linux capability bitmap as sysfs prints it.
///
/// `/sys/class/input/eventN/device/capabilities/rel` holds one word (`1ff`),
/// `key` holds many words (`ff0000 0 0 0 0`). Words are printed most
/// significant first, so they are parsed and stored low word first: `words[0]`
/// is always bits 0..63 and `bit` numbers match `input-event-codes.h`
/// (`BTN_LEFT` = 272 lives in word 4).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CapMask {
    words: Vec<u64>,
}

impl CapMask {
    /// Parse the sysfs text. `None` for an empty or malformed file.
    pub fn parse(text: &str) -> Option<Self> {
        let mut words = Vec::new();
        for word in text.split_whitespace() {
            let cleaned = word.trim_start_matches("0x");
            words.push(u64::from_str_radix(cleaned, 16).ok()?);
        }
        if words.is_empty() {
            return None;
        }
        // sysfs: highest word first, `words[0]` must be the low one.
        words.reverse();
        Some(Self { words })
    }

    /// Build a mask from the low 64 bits (all `REL_*` fit there).
    ///
    /// Only the tests construct masks from literals; production code always
    /// reads them from sysfs with [`CapMask::parse`].
    #[cfg(test)]
    pub fn from_bits(bits: u64) -> Self {
        Self { words: vec![bits] }
    }

    /// No capability at all (or only zero words).
    pub fn is_empty(&self) -> bool {
        self.words.iter().all(|word| *word == 0)
    }

    /// Is `bit` set? Bits outside the stored words are zero.
    pub fn contains(&self, bit: u16) -> bool {
        let index = usize::from(bit) / 64;
        let shift = usize::from(bit) % 64;
        self.words
            .get(index)
            .is_some_and(|word| word & (1u64 << shift) != 0)
    }

    /// Set one bit, growing the mask as needed.
    #[cfg(test)]
    pub fn set_bit(&mut self, bit: u16) {
        let index = usize::from(bit) / 64;
        let shift = usize::from(bit) % 64;
        if self.words.len() <= index {
            self.words.resize(index + 1, 0);
        }
        self.words[index] |= 1u64 << shift;
    }

    /// Add every bit of `other`.
    pub fn union_with(&mut self, other: &Self) {
        if self.words.len() < other.words.len() {
            self.words.resize(other.words.len(), 0);
        }
        for (index, word) in other.words.iter().enumerate() {
            self.words[index] |= word;
        }
    }

    /// Low 64 bits, for `REL_*` comparisons (tests only: production compares
    /// with [`CapMask::contains`]).
    #[cfg(test)]
    pub fn low(&self) -> u64 {
        self.words.first().copied().unwrap_or(0)
    }

    /// Every set bit, ascending.
    pub fn bits(&self) -> Vec<u16> {
        let mut result = Vec::new();
        for (index, word) in self.words.iter().enumerate() {
            for shift in 0..64 {
                if word & (1u64 << shift) != 0 {
                    let bit = index * 64 + shift;
                    if let Ok(bit) = u16::try_from(bit) {
                        result.push(bit);
                    }
                }
            }
        }
        result
    }

    /// `903` or `ff0000 0 0 0 0`: the sysfs spelling, without `0x`.
    pub fn hex(&self) -> String {
        let mut words: Vec<String> = self
            .words
            .iter()
            .rev()
            .map(|word| format!("{word:x}"))
            .collect();
        while words.len() > 1 && words[0] == "0" {
            words.remove(0);
        }
        words.join(" ")
    }
}

impl Serialize for CapMask {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&format!("0x{}", self.hex()))
    }
}

/// One `/dev/input` node of the mouse, as found by `fix-input`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct EventNode {
    /// Stable `/dev/input/by-id/...` (or `by-path/...`) alias, or
    /// `/dev/input/eventN` when the node has neither. Several aliases point at
    /// the same node; the first one is used.
    pub path: String,
    /// Kernel name of the node (`event4`), shown next to the alias so the log
    /// can be matched against `/proc/bus/input/devices`.
    pub event: String,
    /// `capabilities/rel` bitmask, when sysfs exposes it.
    pub rel: Option<CapMask>,
    /// `capabilities/key` bitmask (buttons), when sysfs exposes it.
    pub key: Option<CapMask>,
    /// `capabilities/msc` bitmask (`MSC_SCAN`), when sysfs exposes it.
    pub msc: Option<CapMask>,
}

impl EventNode {
    /// `event4, rel=0x1ff` — the facts behind the decision.
    ///
    /// A bare `/dev/input/eventN` path is called out too: that number changes on
    /// the next replug, so a config built on it would silently point at another
    /// device.
    pub fn note(&self) -> String {
        let mut text = match &self.rel {
            Some(bits) => format!("{}, rel=0x{}", self.event, bits.hex()),
            None => format!("{}, rel unknown", self.event),
        };
        if self.path.starts_with("/dev/input/event") {
            text.push_str(", no stable alias");
        }
        text
    }

    /// Why the node was left alone.
    pub fn reason(&self) -> String {
        match &self.rel {
            Some(bits) if bits.is_empty() => format!("{}, no REL axes", self.event),
            Some(bits) => format!("{}, rel=0x{} without REL_X/REL_Y", self.event, bits.hex()),
            None => format!("{}, rel not in sysfs", self.event),
        }
    }

    /// Does this node own a mouse button (`BTN_LEFT` .. `BTN_JOYSTICK`)?
    pub fn has_mouse_buttons(&self) -> bool {
        self.key
            .as_ref()
            .is_some_and(|mask| (BTN_MOUSE..BTN_JOYSTICK).any(|bit| mask.contains(bit)))
    }

    /// Does the node report motion (both `REL_X` and `REL_Y`)?
    pub fn reports_motion(&self) -> bool {
        reports_motion(self.rel.as_ref(), &self.path)
    }
}

/// Does the node move the cursor?
///
/// `capabilities/rel` is a hex bitmask of the reported `REL_*` axes. A pointer
/// reports `REL_X` + `REL_Y`; a keyboard / media node reports neither, and a
/// node with only e.g. `REL_WHEEL` cannot be one either. When the capabilities
/// are hidden (container, very old kernel) the `-event-mouse` alias decides.
pub fn reports_motion(rel: Option<&CapMask>, path: &str) -> bool {
    match rel {
        Some(bits) => bits.contains(REL_X) && bits.contains(REL_Y),
        None => path.contains("-event-mouse"),
    }
}

/// Result of the `/dev/input` scan used by `fix-input`.
#[derive(Default, Debug, PartialEq, Eq)]
pub struct EventNodes {
    /// Nodes that report motion — these are grabbed.
    pub pointers: Vec<EventNode>,
    /// Other event nodes of the same USB device (keyboard / media).
    ///
    /// The P91 is a composite device: its keyboard interfaces belong to the same
    /// `09da:3110`, so matching the USB ids alone returned five nodes. They are
    /// reported but never grabbed — a merged keyboard would reroute the keys.
    pub skipped: Vec<EventNode>,
}

/// Event nodes (`/dev/input/eventN`) of the `09da:3110` device.
///
/// Matching by name is useless here: the P91 reports itself as "USB Device", so
/// the `/dev/input/by-id` symlinks contain neither `bloody` nor the VID/PID and
/// the first Linux run produced an empty config. The nodes are therefore found
/// through sysfs, where every event device knows its owning USB device.
#[cfg(target_os = "linux")]
pub fn mouse_event_nodes() -> EventNodes {
    use std::path::{Path, PathBuf};

    const VENDOR: &str = "09da";
    const PRODUCT: &str = "3110";

    /// `/sys/class/input/<event>/device`, resolved out of `/sys/devices`.
    ///
    /// The link is a symlink, so it has to be resolved before walking up to the
    /// USB device that holds `idVendor`/`idProduct`.
    fn input_dir(event: &str) -> Option<PathBuf> {
        std::fs::canonicalize(PathBuf::from("/sys/class/input").join(event).join("device")).ok()
    }

    /// True when the USB device behind the event node is ours.
    fn owned_by_mouse(event: &str) -> bool {
        let Some(mut dir) = input_dir(event) else {
            return false;
        };
        for _ in 0..6 {
            let vendor = std::fs::read_to_string(dir.join("idVendor")).unwrap_or_default();
            let product = std::fs::read_to_string(dir.join("idProduct")).unwrap_or_default();
            if !vendor.trim().is_empty() || !product.trim().is_empty() {
                return vendor.trim().eq_ignore_ascii_case(VENDOR)
                    && product.trim().eq_ignore_ascii_case(PRODUCT);
            }
            match dir.parent() {
                Some(parent) => dir = parent.to_path_buf(),
                None => return false,
            }
        }
        false
    }

    /// One `capabilities/<name>` file of the node. An absent file is `None`,
    /// a present but unparsable one is also `None` (reported as "unknown").
    fn capability(event: &str, name: &str) -> Option<CapMask> {
        let dir = input_dir(event)?;
        let text = std::fs::read_to_string(dir.join("capabilities").join(name)).ok()?;
        CapMask::parse(&text)
    }

    /// Prefer the stable `/dev/input/by-id/...` alias of an event node, then the
    /// `/dev/input/by-path/...` one.
    ///
    /// `by-path` is the fallback that matters: the second pointer node of the
    /// real P91 (`…-if02-event-mouse`) is not linked into `by-id`, so an older
    /// version pointed at `/dev/input/event8` — a number that changes on the
    /// next replug and would make evsieve grab the wrong device (or nothing).
    /// `by-path` names are built from the USB port, they always exist and
    /// survive replugs.
    fn alias(event: &str) -> Option<String> {
        let target = std::fs::canonicalize(Path::new("/dev/input").join(event)).ok()?;
        ["/dev/input/by-id", "/dev/input/by-path"]
            .iter()
            .find_map(|dir| first_alias(dir, &target))
    }

    /// Sorted first symlink in `dir` that points at `target`: a node can have
    /// several aliases (`…-event-mouse` and `…-if01-event-mouse` usually lead to
    /// the same `eventN`), and a fixed choice keeps the config stable.
    fn first_alias(dir: &str, target: &Path) -> Option<String> {
        let mut aliases: Vec<String> = std::fs::read_dir(dir)
            .ok()?
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| std::fs::canonicalize(path).ok().as_deref() == Some(target))
            .map(|path| path.display().to_string())
            .collect();
        aliases.sort();
        aliases.into_iter().next()
    }

    let mut result = EventNodes::default();
    let Ok(entries) = std::fs::read_dir("/dev/input") else {
        return result;
    };
    let mut events: Vec<String> = entries
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| name.starts_with("event"))
        .filter(|name| owned_by_mouse(name.as_str()))
        .collect();
    events.sort();
    for event in events {
        let node = EventNode {
            path: alias(&event).unwrap_or_else(|| format!("/dev/input/{event}")),
            rel: capability(&event, "rel"),
            key: capability(&event, "key"),
            msc: capability(&event, "msc"),
            event: event.clone(),
        };
        if node.reports_motion() {
            result.pointers.push(node);
        } else {
            result.skipped.push(node);
        }
    }
    result
        .pointers
        .sort_by(|left, right| left.event.cmp(&right.event));
    result
        .skipped
        .sort_by(|left, right| left.event.cmp(&right.event));
    result
}

/// No `/dev/input` on other platforms.
#[cfg(not(target_os = "linux"))]
pub fn mouse_event_nodes() -> EventNodes {
    EventNodes::default()
}

/// One grabbed node in a [`MergePlan`].
#[derive(Clone, Debug, Serialize)]
pub struct PlanSource {
    /// The node to grab.
    pub node: EventNode,
    /// Primary source: it wins every event code it has.
    pub primary: bool,
}

/// What `fix-input --native` grabs and how it attributes event codes.
///
/// Several nodes may report the same code (`REL_X` from `if01` *and* from the
/// vendor interface). The plan gives every code exactly one owner in `auto`
/// mode, which is the whole point of the fix; `merge` deliberately forwards
/// everything, matching evsieve.
#[derive(Clone, Debug, Serialize)]
pub struct MergePlan {
    /// Nodes to grab, sorted by kernel event name.
    pub sources: Vec<PlanSource>,
    /// Nodes of the same USB device that are deliberately left alone (keyboard,
    /// media, vendor channel). Listed so `--dry-run` can show that the keys are
    /// not part of the merge.
    pub skipped: Vec<EventNode>,
    /// Relay policy.
    pub mode: MergeMode,
    /// `REL_*` capabilities of the virtual device: union over the sources.
    pub rel: CapMask,
    /// `KEY_*` / `BTN_*` capabilities of the virtual device.
    pub key: CapMask,
    /// `MSC_*` capabilities of the virtual device.
    pub msc: CapMask,
}

impl MergePlan {
    /// Plan the merge for the scanned nodes.
    ///
    /// Fails when the mouse is absent: an empty virtual device would be valid
    /// but useless, and a silent no-op is the hardest failure to notice.
    pub fn build(nodes: &EventNodes, mode: MergeMode) -> Result<Self, AppError> {
        if nodes.pointers.is_empty() {
            return Err(AppError::other(
                "no event node of USB 09da:3110 reports REL_X and REL_Y — is the P91 \
                 connected? `lsusb -d 09da:3110` and `/proc/bus/input/devices` show what the \
                 kernel found",
            ));
        }
        let primary = primary_index(&nodes.pointers);
        let sources: Vec<PlanSource> = nodes
            .pointers
            .iter()
            .enumerate()
            .map(|(index, node)| PlanSource {
                node: node.clone(),
                primary: index == primary,
            })
            .collect();
        let mut rel = CapMask::default();
        let mut key = CapMask::default();
        let mut msc = CapMask::default();
        for source in &sources {
            if let Some(mask) = &source.node.rel {
                rel.union_with(mask);
            }
            if let Some(mask) = &source.node.key {
                key.union_with(mask);
            }
            if let Some(mask) = &source.node.msc {
                msc.union_with(mask);
            }
        }
        Ok(Self {
            sources,
            skipped: nodes.skipped.clone(),
            mode,
            rel,
            key,
            msc,
        })
    }

    /// Index of the primary source.
    pub fn primary_index(&self) -> Option<usize> {
        self.sources.iter().position(|source| source.primary)
    }

    /// The source the operator thinks of as "the mouse": buttons and motion.
    #[cfg(test)]
    pub fn primary(&self) -> Option<&PlanSource> {
        self.primary_index()
            .and_then(|index| self.sources.get(index))
    }

    /// Which source owns `code` of `ev_type` in `auto` mode.
    ///
    /// The primary source wins every code it reports; the other nodes only fill
    /// the gaps. That is why the duplicate `REL_X|REL_Y` of the second node is
    /// dropped while its (hypothetical) extra wheel would still be relayed.
    pub fn owner(&self, ev_type: u16, code: u16) -> Option<usize> {
        let primary = self.primary_index()?;
        if source_has(&self.sources[primary].node, ev_type, code) {
            return Some(primary);
        }
        self.sources
            .iter()
            .position(|source| !source.primary && source_has(&source.node, ev_type, code))
    }

    /// Should one event from `sources[index]` be relayed?
    pub fn forwards(&self, index: usize, ev_type: u16, code: u16) -> bool {
        let Some(source) = self.sources.get(index) else {
            return false;
        };
        if !source_has(&source.node, ev_type, code) {
            return false;
        }
        match self.mode {
            MergeMode::Merge => true,
            MergeMode::Auto => self.owner(ev_type, code) == Some(index),
        }
    }
}

impl MergePlan {
    /// Role of one source, for the human-readable plan.
    fn role(&self, index: usize) -> &'static str {
        let Some(source) = self.sources.get(index) else {
            return "?";
        };
        if source.primary {
            "primary"
        } else if source.node.reports_motion() && !self.forwards(index, EV_REL, REL_X) {
            "duplicate motion, not forwarded"
        } else {
            "secondary, fills the gaps"
        }
    }

    /// The plan as printed by `--dry-run`: every decision is visible.
    pub fn describe(&self) -> String {
        let mut text = format!(
            "native merge plan ({}): {} source(s), virtual device \"{VIRTUAL_NAME}\"",
            self.mode.label(),
            self.sources.len()
        );
        for (index, source) in self.sources.iter().enumerate() {
            text.push_str(&format!(
                "\n  grab:    {}  ({}, {})",
                source.node.path,
                source.node.note(),
                self.role(index)
            ));
        }
        for node in &self.skipped {
            text.push_str(&format!("\n  skipped: {}  ({})", node.path, node.reason()));
        }
        text.push_str(&format!(
            "\n  virtual: rel=0x{} key=0x{} msc={}",
            self.rel.hex(),
            self.key.hex(),
            if self.msc.is_empty() {
                "none".to_string()
            } else {
                format!("0x{}", self.msc.hex())
            }
        ));
        text
    }
}

/// Index of the node that should be treated as the mouse.
///
/// Buttons decide: the `if01` pointer has `BTN_LEFT`, the motion-only vendor
/// node has none. Without buttons the node with the most key bits wins, so a
/// buttonless trackpoint still gets a sensible owner.
fn primary_index(nodes: &[EventNode]) -> usize {
    nodes
        .iter()
        .position(EventNode::has_mouse_buttons)
        .or_else(|| {
            nodes
                .iter()
                .enumerate()
                // Most key bits wins; on a tie the first node does, so the
                // choice stays stable between runs (`max_by_key` alone would
                // return the *last* maximum).
                .max_by_key(|(index, node)| {
                    (
                        node.key.as_ref().map_or(0, |mask| mask.bits().len()),
                        std::cmp::Reverse(*index),
                    )
                })
                .map(|(index, _)| index)
        })
        .unwrap_or(0)
}

/// Does the node report `code` of `ev_type`?
fn source_has(node: &EventNode, ev_type: u16, code: u16) -> bool {
    match ev_type {
        EV_REL => node.rel.as_ref(),
        EV_KEY => node.key.as_ref(),
        EV_MSC => node.msc.as_ref(),
        _ => None,
    }
    .is_some_and(|mask| mask.contains(code))
}

/// evsieve config: grab every pointer node of the mouse, emit one virtual device.
///
/// The generated file is the only place where the operator can see *which*
/// nodes were grabbed and why (the install path only writes two files), so the
/// decision is spelled out in comments: alias, `eventN` and the REL bitmask.
fn evsieve_config(nodes: &EventNodes) -> String {
    let mut text = String::from(
        "# Generated by `p91mouse fix-input` — evsieve config for the A4Tech Bloody P91.\n\
         #\n\
         # The P91 is a composite USB device (09da:3110): several of its event nodes\n\
         # report motion (which makes the cursor jump) and the keyboard / media nodes\n\
         # sit on the same USB ids. Only nodes reporting REL_X + REL_Y are grabbed;\n\
         # evsieve re-emits them as one virtual pointer.\n\n",
    );
    if nodes.pointers.is_empty() {
        text.push_str(
            "# No event node of USB 09da:3110 reports motion — is the mouse connected?\n\
             # Nodes are matched through sysfs, not by name, so a disconnected mouse\n\
             # is the usual reason for an empty list. Check with\n\
             #   cat /proc/bus/input/devices\n\
             #   for d in /sys/class/input/event*/device; do echo \"$d $(cat $d/capabilities/rel)\"; done\n\
             # and add the pointer nodes by hand:\n\
             # --input /dev/input/by-id/usb-...-event-mouse grab=1\n\
             # --input /dev/input/eventN grab=1\n\n",
        );
    } else {
        text.push_str(&format!(
            "# Grabbing {} motion node(s):\n",
            nodes.pointers.len()
        ));
        for node in &nodes.pointers {
            text.push_str(&format!("#   {}  ({})\n", node.path, node.note()));
        }
        text.push('\n');
        for node in &nodes.pointers {
            text.push_str(&format!("--input {} grab=1\n", node.path));
        }
        text.push('\n');
    }
    if !nodes.skipped.is_empty() {
        text.push_str(
            "# Also belongs to 09da:3110 but left alone on purpose — grabbing a\n\
             # keyboard / media node would reroute its keys through evsieve:\n",
        );
        for node in &nodes.skipped {
            text.push_str(&format!("#   {}  ({})\n", node.path, node.reason()));
        }
        text.push('\n');
    }
    text.push_str("--output name=\"Bloody P91\"\n");
    text
}

/// Human summary of the scan, printed by both `fix-input` modes.
///
/// `--install` used to print bare counts ("grabbed 3 pointer node(s)"), which is
/// exactly the number the operator cannot verify without the node names.
fn nodes_summary(nodes: &EventNodes) -> String {
    let mut text = format!(
        "grabbed {} pointer node(s); {} node(s) of the same device left alone",
        nodes.pointers.len(),
        nodes.skipped.len()
    );
    for node in &nodes.pointers {
        text.push_str(&format!("\n  grab:    {}  ({})", node.path, node.note()));
    }
    for node in &nodes.skipped {
        text.push_str(&format!("\n  skipped: {}  ({})", node.path, node.reason()));
    }
    text
}

/// systemd user unit that keeps evsieve running.
///
/// `ExecStart` must be the *absolute* path found at install time: the user
/// manager's `PATH` does not contain `~/.cargo/bin`, and hardcoding `/usr/bin`
/// (as the first version did) made the unit fail with `203/EXEC` on a machine
/// where evsieve was simply not installed — five restart attempts in a row.
fn evsieve_unit(config_path: &std::path::Path, binary: &std::path::Path) -> String {
    format!(
        "[Unit]\n\
         Description=Merge the motion devices of the A4Tech Bloody P91\n\
         After=graphical-session.target\n\n\
         [Service]\n\
         ExecStart={} --config {}\n\
         Restart=on-failure\n\
         RestartSec=2\n\n\
         [Install]\n\
         WantedBy=default.target\n",
        binary.display(),
        config_path.display()
    )
}

/// First `evsieve` among `dirs`, in order.
fn find_evsieve<'a>(
    dirs: impl IntoIterator<Item = &'a std::path::Path>,
    exists: &dyn Fn(&std::path::Path) -> bool,
) -> Option<std::path::PathBuf> {
    dirs.into_iter()
        .map(|dir| dir.join("evsieve"))
        .find(|candidate| exists(candidate))
}

/// Locate the `evsieve` executable: `$PATH` first, then `~/.cargo/bin`, where
/// `cargo install evsieve` puts it.
fn evsieve_binary() -> Option<std::path::PathBuf> {
    let mut dirs: Vec<std::path::PathBuf> = std::env::var_os("PATH")
        .map(|value| std::env::split_paths(&value).collect())
        .unwrap_or_default();
    if let Some(home) = std::env::var_os("HOME") {
        dirs.push(std::path::PathBuf::from(home).join(".cargo/bin"));
    }
    find_evsieve(dirs.iter().map(std::path::PathBuf::as_path), &|path| {
        path.is_file()
    })
}

fn user_config_home() -> Option<std::path::PathBuf> {
    if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME") {
        return Some(std::path::PathBuf::from(xdg));
    }
    std::env::var_os("HOME").map(|home| std::path::PathBuf::from(home).join(".config"))
}

/// systemd user unit for the built-in merger.
///
/// `--wait` matters here: the user unit starts at login, often before the mouse
/// is plugged in, and must not exit (with `Restart=on-failure` that would mean a
/// restart loop and a wall of journal noise).
fn native_unit(binary: &std::path::Path) -> String {
    format!(
        "[Unit]\n\
         Description=Merge the motion devices of the A4Tech Bloody P91 (built-in)\n\
         After=graphical-session.target\n\n\
         [Service]\n\
         ExecStart={} fix-input --native --wait\n\
         Restart=on-failure\n\
         RestartSec=2\n\n\
         [Install]\n\
         WantedBy=default.target\n",
        binary.display()
    )
}

/// One merger owns the grab, so a second one must not start.
///
/// The virtual device is created before the grab and destroyed after it, so
/// `uinput` alone is not a reliable guard: a second instance can slip in
/// between the two steps (or find the device of a *different* tool that happens
/// to use the same name). The lock also covers the wait-for-mouse loop.
#[cfg(unix)]
#[derive(Debug)]
struct InstanceLock {
    file: std::fs::File,
    path: std::path::PathBuf,
}

#[cfg(unix)]
impl InstanceLock {
    /// Create/keep `<root>/input-merge.lock` and take an exclusive flock.
    fn acquire(path: &std::path::Path) -> std::io::Result<Self> {
        use std::os::fd::AsRawFd;

        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let file = std::fs::OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .truncate(false)
            .open(path)?;
        // `flock` fails with EWOULDBLOCK when another fd holds it; unlike a
        // pid file the lock also disappears when the process is killed -9.
        let rc = unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) };
        if rc == 0 {
            return Ok(Self {
                file,
                path: path.to_path_buf(),
            });
        }
        let error = std::io::Error::last_os_error();
        if error.kind() == std::io::ErrorKind::WouldBlock {
            return Err(std::io::Error::new(
                std::io::ErrorKind::AlreadyExists,
                format!("{} is locked by another instance", path.display()),
            ));
        }
        Err(error)
    }

    /// Path of the lock file, for error messages.
    fn path(&self) -> &std::path::Path {
        &self.path
    }
}

#[cfg(unix)]
impl Drop for InstanceLock {
    fn drop(&mut self) {
        use std::os::fd::AsRawFd;

        // Closing the fd releases the lock anyway; being explicit documents it.
        unsafe {
            libc::flock(self.file.as_raw_fd(), libc::LOCK_UN);
        }
    }
}

/// Existing input device with this exact name under `root` (`/sys/class/input`).
///
/// The name comes from `uinput_setup`, so a leftover device of a killed merger
/// (or of a second copy) is recognisable without parsing `/proc/bus/input`.
fn virtual_device(root: &std::path::Path, name: &str) -> Option<String> {
    let entries = std::fs::read_dir(root).ok()?;
    for entry in entries.flatten() {
        let file_name = entry.file_name();
        let file_name = file_name.to_string_lossy();
        if !file_name.starts_with("input") {
            continue;
        }
        let text = std::fs::read_to_string(entry.path().join("name")).unwrap_or_default();
        if text.trim() == name {
            return Some(file_name.into_owned());
        }
    }
    None
}

/// Does `created` cover every capability of `current`?
///
/// `uinput` capabilities are fixed at `UI_DEV_SETUP` time. After a replug the
/// scan may find a node with a new axis (a firmware update, a different mode);
/// events for it would be dropped by the kernel, and the operator should know
/// that a restart is needed.
fn caps_covered(created: &MergePlan, current: &MergePlan) -> bool {
    let covered = |old: &CapMask, new: &CapMask| new.bits().iter().all(|bit| old.contains(*bit));
    covered(&created.rel, &current.rel)
        && covered(&created.key, &current.key)
        && covered(&created.msc, &current.msc)
}

/// Turn the usual `/dev/uinput` errors into the command that fixes them.
#[cfg(target_os = "linux")]
fn uinput_error(error: std::io::Error) -> AppError {
    match error.kind() {
        std::io::ErrorKind::NotFound => AppError::other(
            "`/dev/uinput` is missing: `sudo modprobe uinput`, then re-run. To keep it after a \
             reboot add `uinput` to /etc/modules-load.d/",
        ),
        std::io::ErrorKind::PermissionDenied => AppError::other(format!(
            "cannot open /dev/uinput ({error}). Install the udev rule (`sudo p91mouse udev \
             --install`) and re-plug the mouse, or add yourself to the `input` group"
        )),
        _ => AppError::Io(error),
    }
}

/// Same for the grabbed event nodes.
#[cfg(target_os = "linux")]
fn input_error(error: std::io::Error) -> AppError {
    match error.kind() {
        std::io::ErrorKind::PermissionDenied => AppError::other(format!(
            "cannot open an event node of the mouse ({error}). Install the udev rule (`sudo \
             p91mouse udev --install`) and re-plug, or add yourself to the `input` group"
        )),
        _ => AppError::Io(error),
    }
}

/// `p91mouse fix-input`.
///
/// Without `--native` this is the old, evsieve-based path: print the config, or
/// write it plus a user unit with `--install`. With `--native` everything
/// happens in this process and evsieve is not needed at all.
pub fn fix_input(ctx: &Ctx, args: FixInputArgs) -> Result<(), AppError> {
    if args.native {
        return run_native(ctx, &args);
    }
    let nodes = mouse_event_nodes();
    let config = evsieve_config(&nodes);
    let binary = evsieve_binary();

    if !args.install {
        println!("{config}");
        ctx.say(&nodes_summary(&nodes));
        ctx.say(&match &binary {
            Some(path) => format!(
                "found evsieve: {}\nnext: `p91mouse fix-input --install`, or skip evsieve \
                 entirely with `p91mouse fix-input --native`",
                path.display()
            ),
            None => "evsieve is not installed — `cargo install evsieve` (or the distro package)\n\
                     first, otherwise the generated config has nothing to run it. The built-in\n\
                     merger needs no evsieve: `p91mouse fix-input --native`"
                .to_string(),
        });
        return Ok(());
    }
    install_evsieve(ctx, &nodes)
}

/// Write the evsieve config and unit (also the fallback when `/dev/uinput` is
/// unavailable).
fn install_evsieve(ctx: &Ctx, nodes: &EventNodes) -> Result<(), AppError> {
    let config = evsieve_config(nodes);
    let binary = evsieve_binary();
    let base = user_config_home().ok_or_else(|| {
        AppError::other("neither XDG_CONFIG_HOME nor HOME is set; cannot install the config")
    })?;
    let config_path = base.join("evsieve").join("p91mouse.conf");
    let unit_path = base
        .join("systemd")
        .join("user")
        .join("p91mouse-evsieve.service");
    if let Some(parent) = config_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    if let Some(parent) = unit_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    // A previous run already installed the unit: then it may be up and running
    // with the old config, and `enable --now` would not restart it.
    let reinstall = unit_path.exists();
    std::fs::write(&config_path, &config)?;

    if ctx.global.json {
        return print_json(&serde_json::json!({
            "native": false,
            "config": config_path.display().to_string(),
            "unit": binary.as_ref().map(|_| unit_path.display().to_string()),
            "evsieve": binary.as_ref().map(|path| path.display().to_string()),
            "nodes": nodes.pointers,
            "skipped": nodes.skipped,
        }));
    }
    ctx.say(&format!("wrote {}", config_path.display()));
    let Some(binary) = binary else {
        // No unit without evsieve: the first run installed one with a hardcoded
        // `/usr/bin/evsieve` and systemd kept restarting it (203/EXEC), which
        // looked like "p91mouse broke my mouse" instead of "a package is missing".
        ctx.say(&format!(
            "evsieve is not installed, so {} was NOT written:\n\
             \x20 the unit would fail with 203/EXEC.\n\
             Install it (`cargo install evsieve` or your distro package) and repeat\n\
             \x20 `p91mouse fix-input --install`, or use the built-in merger:\n\
             \x20 `p91mouse fix-input --native --install`",
            unit_path.display()
        ));
        return Ok(());
    };
    std::fs::write(&unit_path, evsieve_unit(&config_path, &binary))?;
    ctx.say(&format!(
        "wrote {} (evsieve: {})",
        unit_path.display(),
        binary.display()
    ));
    ctx.say(&nodes_summary(nodes));
    ctx.say(if reinstall {
        "config replaced — if the service is already running, reload it:\n\
         \x20 systemctl --user daemon-reload && systemctl --user restart p91mouse-evsieve"
    } else {
        "now run: systemctl --user daemon-reload && systemctl --user enable --now p91mouse-evsieve"
    });
    Ok(())
}

/// Pretty JSON on stdout, the same shape every subcommand with `--json` uses.
fn print_json(value: &impl Serialize) -> Result<(), AppError> {
    println!("{}", serde_json::to_string_pretty(value)?);
    Ok(())
}

/// `fix-input --native`.
fn run_native(ctx: &Ctx, args: &FixInputArgs) -> Result<(), AppError> {
    #[cfg(target_os = "linux")]
    {
        run_native_linux(ctx, args)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (ctx, args);
        Err(AppError::other(
            "`--native` uses Linux evdev/uinput; on this platform generate the evsieve config \
             (`p91mouse fix-input`) instead",
        ))
    }
}

/// The Linux implementation: scan, plan, create uinput, grab, relay.
#[cfg(target_os = "linux")]
fn run_native_linux(ctx: &Ctx, args: &FixInputArgs) -> Result<(), AppError> {
    linux::install_stop_handler();
    if args.install {
        return install_native(ctx);
    }
    let Some(mut plan) = wait_for_plan(ctx, args)? else {
        return Ok(());
    };
    if args.dry_run {
        if ctx.global.json {
            print_json(&plan)?;
        } else {
            println!("{}", plan.describe());
            // The one thing a plan cannot show: whether the process may create
            // the virtual device at all. `--dry-run` is what users run before
            // `--install`, so the answer belongs here.
            let uinput = linux::uinput_status();
            match &uinput {
                UinputStatus::Ready => println!("uinput: ready"),
                UinputStatus::Missing => println!("uinput: missing (/dev/uinput does not exist)"),
                UinputStatus::NoAccess(error) => println!("uinput: not writable ({error})"),
            }
            if !matches!(uinput, UinputStatus::Ready) {
                ctx.say(
                    "without a writable /dev/uinput the built-in merger cannot start: \
                     `sudo modprobe uinput` and install the udev rule \
                     (`sudo p91mouse udev --install`, then re-plug)",
                );
            }
        }
        return Ok(());
    }
    let lock =
        InstanceLock::acquire(&ctx.paths.root.join("input-merge.lock")).map_err(|error| {
            if error.kind() == std::io::ErrorKind::AlreadyExists {
                AppError::other(format!(
                "another `p91mouse fix-input --native` is already running ({error}); stop it first"
            ))
            } else {
                AppError::Io(error)
            }
        })?;
    if let Some(existing) = virtual_device(std::path::Path::new("/sys/class/input"), VIRTUAL_NAME) {
        return Err(AppError::other(format!(
            "a virtual device named \"{VIRTUAL_NAME}\" already exists ({existing}); stop the other \
             merger first (`systemctl --user stop p91mouse-input`), then retry (lock: {})",
            lock.path().display()
        )));
    }
    let pointer = linux::VirtualPointer::create(&plan).map_err(uinput_error)?;
    ctx.say(&plan.describe());
    ctx.say("Ctrl-C to stop: the mouse is grabbed only while this runs");
    loop {
        match linux::run(&plan, &pointer).map_err(input_error)? {
            RunOutcome::Stopped => return Ok(()),
            RunOutcome::Disconnected => {
                ctx.say("mouse disconnected; waiting for it to come back");
                // Bounds the rescan rate when a node keeps being rejected as
                // "not the P91" instead of merely being absent.
                std::thread::sleep(std::time::Duration::from_secs(1));
                let Some(next) = wait_for_plan(ctx, args)? else {
                    return Ok(());
                };
                // Compare before switching: `caps_covered` needs the old plan.
                let covered = caps_covered(&plan, &next);
                plan = next;
                // The node numbering and aliases move across a replug, so the
                // journal must show the plan the merger actually grabbed.
                ctx.say(&plan.describe());
                if !covered {
                    ctx.say(
                        "the reconnected node reports capabilities the virtual device does not \
                         have (uinput capabilities are fixed at creation) — restart the service \
                         to apply them",
                    );
                }
            }
        }
    }
}

/// Scan until the mouse has a motion node.
///
/// `Ok(None)` means the process was asked to stop while waiting, which is a
/// clean exit for the systemd unit (not an error that would trigger a restart).
#[cfg(target_os = "linux")]
fn wait_for_plan(ctx: &Ctx, args: &FixInputArgs) -> Result<Option<MergePlan>, AppError> {
    let mut nodes = mouse_event_nodes();
    if nodes.pointers.is_empty() {
        if !args.wait {
            return Err(AppError::other(
                "the P91 (09da:3110) is not connected or has no motion node. Plug it in, or pass \
                 `--wait` to wait for it; `/proc/bus/input/devices` lists the nodes the kernel has",
            ));
        }
        if ctx.global.json {
            return Err(AppError::other(
                "`--wait` cannot stream JSON; drop `--json` or start the systemd unit",
            ));
        }
        ctx.say("waiting for the P91 (09da:3110) to appear — Ctrl-C to stop");
        loop {
            if linux::stop_requested() {
                return Ok(None);
            }
            std::thread::sleep(std::time::Duration::from_secs(1));
            nodes = mouse_event_nodes();
            if !nodes.pointers.is_empty() {
                break;
            }
        }
    }
    MergePlan::build(&nodes, args.mode).map(Some)
}

/// `fix-input --native --install`: write the user unit.
///
/// No evsieve needed, but `/dev/uinput` is. When the module is not loaded the
/// native merger cannot work at all, so the evsieve config is installed instead
/// of leaving the user with a unit that fails on every restart.
#[cfg(target_os = "linux")]
fn install_native(ctx: &Ctx) -> Result<(), AppError> {
    let uinput = linux::uinput_status();
    if uinput == UinputStatus::Missing {
        ctx.say(
            "`/dev/uinput` is missing (`sudo modprobe uinput`), so the built-in merger cannot \
             run yet — falling back to the evsieve config, which needs no uinput",
        );
        return install_evsieve(ctx, &mouse_event_nodes());
    }
    if let UinputStatus::NoAccess(error) = &uinput {
        ctx.say(&format!(
            "`/dev/uinput` is not writable ({error}). Install the udev rule and re-plug \
             (`sudo p91mouse udev --install`), or add yourself to the `input` group. The unit is \
             written anyway and will work once that is fixed"
        ));
    }
    let base = user_config_home().ok_or_else(|| {
        AppError::other("neither XDG_CONFIG_HOME nor HOME is set; cannot install the unit")
    })?;
    let unit_path = base
        .join("systemd")
        .join("user")
        .join("p91mouse-input.service");
    if let Some(parent) = unit_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let binary = std::env::current_exe()
        .map_err(|error| AppError::other(format!("cannot locate the p91mouse binary: {error}")))?;
    let reinstall = unit_path.exists();
    std::fs::write(&unit_path, native_unit(&binary))?;

    // Two mergers grab the same nodes: evsieve would fail to start, and if it
    // somehow did, every movement would be doubled again.
    let evsieve_unit_path = base
        .join("systemd")
        .join("user")
        .join("p91mouse-evsieve.service");
    let evsieve_installed = evsieve_unit_path.exists();

    // The service runs as the user, so it needs the same access as this shell.
    let nodes = mouse_event_nodes();
    let unreadable = nodes.pointers.first().and_then(|node| {
        std::fs::File::open(&node.path)
            .err()
            .map(|error| (node.path.clone(), error))
    });

    if ctx.global.json {
        return print_json(&serde_json::json!({
            "native": true,
            "unit": unit_path.display().to_string(),
            "binary": binary.display().to_string(),
            "uinput": uinput.label(),
            "evsieve_unit_installed": evsieve_installed,
            "nodes": nodes.pointers,
            "skipped": nodes.skipped,
        }));
    }
    ctx.say(&format!(
        "wrote {} (binary: {}, uinput: {})",
        unit_path.display(),
        binary.display(),
        uinput.label()
    ));
    if let Some((path, error)) = unreadable {
        ctx.say(&format!(
            "warning: cannot read {path} ({error}); the service needs the udev rule too \
             (`sudo p91mouse udev --install` + re-plug)"
        ));
    }
    if evsieve_installed {
        ctx.say(
            "p91mouse-evsieve is installed as well; two mergers would double every movement.\n\
             Disable it: systemctl --user disable --now p91mouse-evsieve",
        );
    }
    ctx.say(&nodes_summary(&nodes));
    ctx.say(if reinstall {
        "unit replaced — reload it:\n\
         \x20 systemctl --user daemon-reload && systemctl --user restart p91mouse-input"
    } else {
        "now run: systemctl --user daemon-reload && systemctl --user enable --now p91mouse-input"
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;
    use crate::args::MergeMode;

    /// One node with the given REL bits and optional sysfs `key` text.
    fn node(event: &str, rel: u64, key: Option<&str>) -> EventNode {
        EventNode {
            path: format!("/dev/input/by-path/test-{event}-mouse"),
            event: event.to_owned(),
            rel: Some(CapMask::from_bits(rel)),
            key: key.map(|text| CapMask::parse(text).expect("valid key mask")),
            msc: None,
        }
    }

    /// The real shape of the P91: `event6` (buttons + wheel) and `event8`
    /// (motion only) report `REL_X|REL_Y`; `event7` (keyboard, `REL_HWHEEL`)
    /// does not. Masks are copied from the live machine.
    fn p91() -> EventNodes {
        EventNodes {
            pointers: vec![
                node("event6", 0x903, Some("ff0000 0 0 0 0")),
                node("event8", 0x3, Some("0")),
            ],
            skipped: vec![node("event7", 0x1040, None)],
        }
    }

    #[test]
    fn capmask_parses_sysfs_words_low_word_first() {
        let rel = CapMask::parse("903").expect("rel mask");
        assert_eq!(rel.low(), 0x903);
        assert_eq!(rel.hex(), "903");

        // `ff0000 0 0 0 0` is BTN_LEFT (272) .. BTN_TASK (279).
        let key = CapMask::parse("ff0000 0 0 0 0").expect("key mask");
        assert!(key.contains(BTN_MOUSE), "BTN_LEFT should be set");
        assert!(!key.contains(BTN_MOUSE - 1));
        assert!(!key.contains(BTN_JOYSTICK));
        assert_eq!(key.hex(), "ff0000 0 0 0 0");
        assert_eq!(key.bits(), (BTN_MOUSE..=BTN_MOUSE + 7).collect::<Vec<_>>());

        assert_eq!(CapMask::parse(""), None);
        assert_eq!(CapMask::parse("not hex"), None);
        assert!(CapMask::from_bits(0).is_empty());
    }

    #[test]
    fn set_bit_grows_the_mask() {
        let mut mask = CapMask::from_bits(0);
        mask.set_bit(BTN_MOUSE);
        assert!(mask.contains(BTN_MOUSE));
        assert!(!mask.contains(BTN_MOUSE + 1));
        let mut union = CapMask::from_bits(0x3);
        union.union_with(&CapMask::from_bits(0x900));
        assert_eq!(union.low(), 0x903);
    }

    #[test]
    fn reports_motion_requires_both_axes() {
        let motion = CapMask::from_bits(0x3);
        assert!(reports_motion(
            Some(&motion),
            "/dev/input/by-path/x-event-mouse"
        ));
        let with_wheel = CapMask::from_bits(0x903);
        assert!(reports_motion(Some(&with_wheel), "whatever"));
        // REL_HWHEEL + REL_WHEEL alone cannot move the cursor.
        let wheel_only = CapMask::from_bits(0x1040);
        assert!(!reports_motion(
            Some(&wheel_only),
            "/dev/input/by-path/x-event-mouse"
        ));
        assert!(!reports_motion(Some(&CapMask::from_bits(0)), "x"));
        // No sysfs capabilities: the alias decides.
        assert!(reports_motion(None, "/dev/input/by-id/usb-x-event-mouse"));
        assert!(!reports_motion(None, "/dev/input/by-id/usb-x-event-kbd"));
    }

    #[test]
    fn p91_plan_drops_the_duplicate_motion_node() {
        let plan = MergePlan::build(&p91(), MergeMode::Auto).expect("plan");
        assert_eq!(plan.sources.len(), 2);
        assert_eq!(plan.primary().expect("primary").node.event, "event6");
        assert_eq!(plan.rel.low(), 0x903, "virtual device keeps wheel axes");

        // Motion and buttons come from event6 only.
        assert_eq!(plan.owner(EV_REL, REL_X), Some(0));
        assert_eq!(plan.owner(EV_REL, REL_Y), Some(0));
        assert!(plan.forwards(0, EV_REL, REL_X));
        assert!(
            !plan.forwards(1, EV_REL, REL_X),
            "duplicate motion must be dropped"
        );
        assert!(!plan.forwards(1, EV_REL, REL_Y));
        assert!(plan.forwards(0, EV_KEY, BTN_MOUSE));
        assert!(!plan.forwards(1, EV_KEY, BTN_MOUSE));

        let described = plan.describe();
        assert!(described.contains("event6"));
        assert!(described.contains("event8"));
        assert!(described.contains("primary"));
        assert!(described.contains("duplicate motion, not forwarded"));
        assert!(described.contains("0x903"));
        // The keyboard node is part of the report precisely because it is not
        // grabbed: "skipped" here is the proof that typing still works.
        assert_eq!(plan.skipped.len(), 1);
        assert!(described.contains("skipped: /dev/input/by-path/test-event7-mouse"));
    }

    #[test]
    fn extra_node_fills_the_gaps_of_the_primary() {
        // Primary has motion only, the secondary owns the wheel: `auto` must
        // keep the wheel while still dropping the duplicate REL_X.
        let nodes = EventNodes {
            pointers: vec![node("event9", 0x3, None), node("event10", 0x903, None)],
            skipped: Vec::new(),
        };
        let plan = MergePlan::build(&nodes, MergeMode::Auto).expect("plan");
        assert_eq!(plan.primary().expect("primary").node.event, "event9");
        assert_eq!(plan.owner(EV_REL, REL_X), Some(0));
        assert_eq!(plan.owner(EV_REL, 8 /* REL_WHEEL */), Some(1));
        assert!(!plan.forwards(0, EV_REL, 8));
        assert!(plan.forwards(1, EV_REL, 8));
    }

    #[test]
    fn merge_mode_relays_every_source() {
        let nodes = EventNodes {
            pointers: vec![node("event9", 0x3, None), node("event10", 0x3, None)],
            skipped: Vec::new(),
        };
        let plan = MergePlan::build(&nodes, MergeMode::Merge).expect("plan");
        assert!(plan.forwards(0, EV_REL, REL_X));
        assert!(plan.forwards(1, EV_REL, REL_X));
        assert!(plan.describe().contains("merge"));
    }

    #[test]
    fn empty_scan_explains_what_is_missing() {
        let error = MergePlan::build(&EventNodes::default(), MergeMode::Auto).unwrap_err();
        assert!(error.to_string().contains("09da:3110"));
        assert!(error.to_string().contains("/proc/bus/input/devices"));
    }

    #[test]
    fn note_and_reason_name_the_node_and_the_fact() {
        let bare = EventNode {
            path: "/dev/input/event8".into(),
            event: "event8".into(),
            rel: Some(CapMask::from_bits(0x3)),
            key: None,
            msc: None,
        };
        assert_eq!(bare.note(), "event8, rel=0x3, no stable alias");
        assert_eq!(bare.reason(), "event8, rel=0x3 without REL_X/REL_Y");
        assert!(!bare.has_mouse_buttons());
        assert!(bare.reports_motion());
    }

    /// Fresh scratch directory per test (the suite runs in parallel).
    fn temp_dir(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("p91mouse-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp dir");
        dir
    }

    #[cfg(unix)]
    #[test]
    fn lock_is_exclusive_across_instances() {
        let dir = temp_dir("lock");
        let path = dir.join("input-merge.lock");
        let first = InstanceLock::acquire(&path).expect("first lock");
        let second = InstanceLock::acquire(&path).expect_err("second lock must fail");
        assert_eq!(second.kind(), std::io::ErrorKind::AlreadyExists);
        // The kernel releases the flock on close, so a restart never needs a
        // stale-lock cleanup step.
        drop(first);
        assert!(InstanceLock::acquire(&path).is_ok());
        std::fs::remove_dir_all(&dir).expect("cleanup");
    }

    #[test]
    fn existing_virtual_device_is_found_by_name() {
        let root = temp_dir("sysfs");
        std::fs::create_dir_all(root.join("input37")).expect("dir");
        std::fs::write(root.join("input37/name"), format!("{VIRTUAL_NAME}\n")).expect("name");
        std::fs::create_dir_all(root.join("input38")).expect("dir");
        std::fs::write(root.join("input38/name"), "USB Keyboard\n").expect("name");
        assert_eq!(
            virtual_device(&root, VIRTUAL_NAME).as_deref(),
            Some("input37")
        );
        // evsieve names its device "Bloody P91"; the native one must not be
        // mistaken for it (or vice versa).
        assert_eq!(virtual_device(&root, "Bloody P91"), None);
        std::fs::remove_dir_all(&root).expect("cleanup");
    }

    #[test]
    fn caps_covered_detects_new_axes() {
        let created = MergePlan::build(&p91(), MergeMode::Auto).expect("plan");
        assert!(caps_covered(&created, &created));
        let mut grown = p91();
        // A node that suddenly reports REL_Z needs a new uinput capability.
        grown.pointers[1].rel = Some(CapMask::from_bits(0x7));
        let grown = MergePlan::build(&grown, MergeMode::Auto).expect("plan");
        assert!(!caps_covered(&created, &grown));
    }

    #[test]
    fn native_unit_waits_for_the_mouse() {
        let unit = native_unit(Path::new("/usr/bin/p91mouse"));
        assert!(unit.contains("ExecStart=/usr/bin/p91mouse fix-input --native --wait"));
        assert!(unit.contains("Restart=on-failure"));
        assert!(unit.contains("WantedBy=default.target"));
    }

    #[test]
    fn evsieve_config_lists_pointers_and_keeps_the_keyboard_alone() {
        let config = evsieve_config(&p91());
        assert!(config.contains("--input /dev/input/by-path/test-event6-mouse grab=1"));
        assert!(config.contains("--input /dev/input/by-path/test-event8-mouse grab=1"));
        assert_eq!(config.matches("--input ").count(), 2);
        // The keyboard node is mentioned (so the operator knows it was seen)
        // but never grabbed.
        assert!(config.contains("test-event7-mouse"));
        assert!(config.contains("rel=0x1040 without REL_X/REL_Y"));
        assert!(config.contains("--output name=\"Bloody P91\""));
    }

    #[test]
    fn evsieve_config_explains_an_empty_scan() {
        let config = evsieve_config(&EventNodes::default());
        assert!(config.contains("is the mouse connected?"));
        // Only the commented-out template may mention `--input`.
        assert!(!config
            .lines()
            .any(|line| line.trim_start().starts_with("--input")));
        assert!(config.contains("--output name=\"Bloody P91\""));
    }

    #[test]
    fn evsieve_unit_uses_the_absolute_binary_path() {
        let unit = evsieve_unit(
            Path::new("/home/u/.config/evsieve/p91mouse.conf"),
            Path::new("/usr/bin/evsieve"),
        );
        assert!(unit
            .contains("ExecStart=/usr/bin/evsieve --config /home/u/.config/evsieve/p91mouse.conf"));
        assert!(unit.contains("WantedBy=default.target"));
    }

    #[test]
    fn find_evsieve_takes_the_first_existing_candidate() {
        let dirs = [Path::new("/nowhere"), Path::new("/usr/bin")];
        let found = find_evsieve(dirs, &|path| path == Path::new("/usr/bin/evsieve"));
        assert_eq!(found.as_deref(), Some(Path::new("/usr/bin/evsieve")));
        assert_eq!(find_evsieve(dirs, &|_| false), None);
    }

    #[test]
    fn nodes_summary_shows_paths_not_only_counts() {
        let summary = nodes_summary(&p91());
        assert!(summary.contains("grabbed 2 pointer node(s); 1 node(s)"));
        assert!(summary.contains("test-event6-mouse"));
        assert!(summary.contains("skipped: /dev/input/by-path/test-event7-mouse"));
    }
}
