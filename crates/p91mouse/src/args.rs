//! Command line definition.

use std::path::PathBuf;

use clap::{Args, Parser, Subcommand};

/// Configurator for the A4Tech Bloody P91 gaming mouse (`09DA:3110`).
///
/// Nothing is sent to the mouse while you edit: the subcommands write to the
/// local draft, and `apply` performs the single atomic transaction.
#[derive(Parser, Debug)]
#[command(name = "p91mouse", version, about = "Bloody P91 configurator (CLI)")]
pub struct Cli {
    /// Global switches.
    #[command(flatten)]
    pub global: Global,
    /// What to do.
    #[command(subcommand)]
    pub command: Command,
}

/// Switches shared by every subcommand.
#[derive(Args, Debug, Clone)]
pub struct Global {
    /// Machine-readable JSON on stdout.
    #[arg(long, global = true)]
    pub json: bool,
    /// Explicit HID path (default: auto-detect the vendor collection).
    #[arg(long, global = true, value_name = "PATH")]
    pub device: Option<String>,
    /// Config root (default: `$XDG_CONFIG_HOME/p91mouse`).
    #[arg(long, global = true, value_name = "DIR")]
    pub config_dir: Option<PathBuf>,
    /// More logging: `-v` = debug, `-vv` = trace of every packet.
    #[arg(short, long, global = true, action = clap::ArgAction::Count)]
    pub verbose: u8,
    /// Suppress the human-readable chatter (JSON output is unaffected).
    #[arg(short, long, global = true)]
    pub quiet: bool,
}

/// Subcommands.
#[derive(Subcommand, Debug)]
pub enum Command {
    /// Enumerate the HID collections of the mouse.
    List,
    /// Show the device card (model, Mouse ID, poll rate, brightness, magics).
    Info,
    /// Show or edit the DPI of the draft.
    Dpi(DpiArgs),
    /// Show or edit the backlight brightness.
    Rgb(RgbArgs),
    /// Named presets and the active profile slot.
    #[command(subcommand)]
    Profile(ProfileCommand),
    /// Send the draft to the mouse in one transaction.
    Apply(ApplyArgs),
    /// Dump the readable state into a backup file.
    Backup(BackupArgs),
    /// Restore a backup file.
    Restore(RestoreArgs),
    /// Debug: send one raw 64-byte packet.
    #[command(subcommand)]
    Raw(RawCommand),
    /// Print or install the udev rule (no root needed afterwards).
    Udev(UdevArgs),
    /// Merge the motion event nodes of the mouse into one pointer.
    ///
    /// Default: generate an evsieve config. `--native`: do it in this process
    /// with evdev + uinput, no evsieve needed.
    FixInput(FixInputArgs),
}

/// `p91mouse dpi`.
#[derive(Args, Debug)]
pub struct DpiArgs {
    /// New DPI (multiple of 100, 100..=8000). Omit to print the draft value.
    pub value: Option<u16>,
    /// DPI mode (step) index, 0-based.
    #[arg(long, value_name = "N")]
    pub mode: Option<u8>,
    /// Unknown axis word mirrored into `page00[20..22]`.
    #[arg(long, value_name = "WORD")]
    pub axis_a: Option<u16>,
    /// Unknown axis word mirrored into `page00[22..24]`.
    #[arg(long, value_name = "WORD")]
    pub axis_b: Option<u16>,
    /// Print the DPI table (captured vs. extrapolated values).
    #[arg(long)]
    pub list: bool,
    /// Apply immediately (`070d` only, nothing is stored).
    #[arg(long)]
    pub now: bool,
}

/// `p91mouse rgb`.
#[derive(Args, Debug)]
pub struct RgbArgs {
    /// Level: 0 = off, 1..3.
    pub level: Option<u8>,
    /// Send `0711` right away instead of only marking the draft dirty.
    #[arg(long)]
    pub now: bool,
    /// Read the level from the mouse instead of the draft.
    #[arg(long)]
    pub read: bool,
}

/// `p91mouse profile …`.
#[derive(Subcommand, Debug)]
pub enum ProfileCommand {
    /// List the presets found in the config directory.
    List,
    /// Print a preset as TOML.
    Show {
        /// Preset name.
        name: String,
    },
    /// Store the current draft as a preset.
    Save {
        /// Preset name.
        name: String,
    },
    /// Load a preset into the draft (the mouse is not touched).
    Load {
        /// Preset name.
        name: String,
    },
    /// Switch the active profile slot on the mouse (`070c`).
    Select {
        /// Slot index, 0-based (0 = profile 1).
        index: u8,
    },
    /// Copy a preset to an arbitrary path.
    Export {
        /// Preset name.
        name: String,
        /// Destination file.
        file: PathBuf,
    },
    /// Load a preset from an arbitrary path.
    Import {
        /// Source file.
        file: PathBuf,
        /// Override the name.
        #[arg(long)]
        name: Option<String>,
    },
    /// Reset the draft to defaults.
    Reset,
}

/// `p91mouse apply`.
#[derive(Args, Debug)]
pub struct ApplyArgs {
    /// Print the packets that would be sent and exit (no device access).
    #[arg(long)]
    pub dry_run: bool,
    /// Only change the live DPI, do not write non-volatile memory.
    #[arg(long)]
    pub now: bool,
    /// Skip the read-back verification after the commit.
    #[arg(long)]
    pub no_verify: bool,
    /// Re-send even when the block already holds exactly this configuration.
    #[arg(long)]
    pub force_resend: bool,
    /// Dangerous: write even when the passport looks empty.
    #[arg(long)]
    pub force: bool,
    /// Block address used by `--dry-run` (default `0x24`, the P91 value).
    #[arg(long, value_name = "ADDR", value_parser = parse_hex_u8)]
    pub block: Option<u8>,
}

/// `p91mouse backup`.
#[derive(Args, Debug)]
pub struct BackupArgs {
    /// Write here instead of `backups/p91-<id>-<stamp>.json`.
    #[arg(long, value_name = "FILE")]
    pub out: Option<PathBuf>,
}

/// `p91mouse restore`.
#[derive(Args, Debug)]
pub struct RestoreArgs {
    /// Backup file to restore (default: the newest dump in the config directory).
    pub file: Option<PathBuf>,
    /// Only show what would be sent.
    #[arg(long)]
    pub dry_run: bool,
}

/// `p91mouse raw …`.
#[derive(Subcommand, Debug)]
pub enum RawCommand {
    /// Send one 64-byte frame given as hex.
    ///
    /// `072f 79 …` is always a page write: a frame with the `0x80` flag cleared
    /// does not read a page back, it writes a zero payload (verified on
    /// hardware), so such frames are rejected here.
    Send {
        /// 128 hex digits (report ID included) or 126 without it.
        hex: String,
    },
}

/// `p91mouse udev`.
#[derive(Args, Debug)]
pub struct UdevArgs {
    /// Also install the rule into /etc/udev/rules.d (needs root).
    #[arg(long)]
    pub install: bool,
}

/// How `fix-input --native` treats several motion nodes of the same mouse.
///
/// The P91 exposes two event nodes with `REL_X|REL_Y` (`if01` with the buttons
/// and a second, motion-only node on the vendor interface). Forwarding both
/// doubles every movement, so the default `auto` gives each event code exactly
/// one source. `merge` relays everything (what evsieve does) and exists for
/// hardware where the two nodes carry different events.
#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum MergeMode {
    /// One source per event code: the primary node wins, extras fill the gaps.
    Auto,
    /// Relay every grabbed node (the evsieve behaviour).
    Merge,
}

impl MergeMode {
    /// Lowercase name used in logs and the `--json` report.
    ///
    /// Only `fix-input --native` prints it, and that path exists on Linux
    /// alone; the enum itself stays cross-platform so `--help` and `--json`
    /// keep the same shape everywhere.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Merge => "merge",
        }
    }
}

/// `p91mouse fix-input`.
#[derive(Args, Debug)]
pub struct FixInputArgs {
    /// Write the unit instead of printing/running in the foreground: the evsieve
    /// config + `p91mouse-evsieve` unit, or the `p91mouse-input` unit for `--native`.
    #[arg(long)]
    pub install: bool,
    /// Built-in evdev + uinput merger, no evsieve needed.
    #[arg(long)]
    pub native: bool,
    /// Print the plan of `--native` (nodes, capabilities, owners) plus whether
    /// `/dev/uinput` is writable, then exit without grabbing anything.
    #[arg(long, requires = "native")]
    pub dry_run: bool,
    /// Do not fail when the mouse is not connected: wait for it to appear.
    /// The generated systemd unit uses this.
    #[arg(long, requires = "native")]
    pub wait: bool,
    /// Relay policy for `--native`.
    #[arg(long, value_enum, default_value_t = MergeMode::Auto, requires = "native")]
    pub mode: MergeMode,
}

/// Parse `0x24`, `36` or `24` into a byte.
pub fn parse_hex_u8(text: &str) -> Result<u8, String> {
    let trimmed = text.trim();
    let parsed = if let Some(rest) = trimmed
        .strip_prefix("0x")
        .or_else(|| trimmed.strip_prefix("0X"))
    {
        u8::from_str_radix(rest, 16)
    } else if let Ok(value) = trimmed.parse::<u8>() {
        Ok(value)
    } else {
        u8::from_str_radix(trimmed, 16)
    };
    parsed.map_err(|_| format!("{text:?} is not a byte"))
}
