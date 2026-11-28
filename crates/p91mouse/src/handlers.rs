//! Implementation of every subcommand.

use p91_app::{AppError, Backup, Draft, Paths, Profile};
use p91_device::{usb, ApplyOptions, DeviceError, Mouse, MouseState};
use p91_protocol::consts;
use p91_protocol::dpi as dpi_table;
use p91_protocol::hid::HidTransport;
use p91_protocol::Frame;
use serde::Serialize;

use crate::args::{
    ApplyArgs, BackupArgs, Cli, Command, DpiArgs, Global, ProfileCommand, RawCommand, RestoreArgs,
    RgbArgs, UdevArgs,
};

/// Udev rules for the P91.
///
/// The first one makes the vendor HID channel usable by `p91mouse`; the other
/// two are what `fix-input --native` needs: read access to the event nodes of
/// the mouse and write access to `/dev/uinput`. `uaccess` grants that to the
/// user of the active seat via an ACL, so no group change is needed.
pub const UDEV_RULE: &str = r#"# A4Tech Bloody P91 (09da:3110): vendor HID channel
SUBSYSTEM=="hidraw", ATTRS{idVendor}=="09da", ATTRS{idProduct}=="3110", MODE="0660", TAG+="uaccess"
# Input nodes of the same mouse, for `p91mouse fix-input --native`
SUBSYSTEM=="input", ATTRS{idVendor}=="09da", ATTRS{idProduct}=="3110", TAG+="uaccess"
# The virtual pointer the merger creates through /dev/uinput
KERNEL=="uinput", TAG+="uaccess"
# That pointer has no USB parent (it lives under /devices/virtual/input), so it
# is matched by the name `fix-input --native` passes to `UI_DEV_SETUP`.
SUBSYSTEM=="input", ATTRS{name}=="Bloody P91 (p91mouse)", TAG+="uaccess"
"#;

const RULE_PATH: &str = "/etc/udev/rules.d/60-p91mouse.rules";
const DEFAULT_BLOCK: u8 = 0x24;

/// Resolved environment for one CLI invocation.
pub struct Ctx {
    /// Where files live.
    pub paths: Paths,
    /// Global switches.
    pub global: Global,
}

impl Ctx {
    /// Resolve paths and create the config tree.
    pub fn new(global: &Global) -> Result<Self, AppError> {
        let paths = match &global.config_dir {
            Some(dir) => Paths::with_root(dir),
            None => Paths::resolve(),
        };
        paths.ensure()?;
        Ok(Self {
            paths,
            global: global.clone(),
        })
    }

    /// Load the draft, falling back to a default one.
    pub fn draft(&self) -> Result<Draft, AppError> {
        Draft::load_or_default(&self.paths.draft_file())
    }

    /// Persist the draft.
    pub fn save_draft(&self, draft: &Draft) -> Result<(), AppError> {
        draft.save(&self.paths.draft_file())
    }

    /// Open the vendor channel and identify the device.
    pub fn open(&self) -> Result<Mouse<HidTransport>, AppError> {
        let transport =
            p91_protocol::hid::open(self.global.device.as_deref()).map_err(DeviceError::from)?;
        Ok(Mouse::attach(transport)?)
    }

    /// Print unless `--quiet`.
    pub(crate) fn say(&self, text: &str) {
        if !self.global.quiet {
            println!("{text}");
        }
    }
}

/// Dispatch one parsed command.
pub fn run(cli: Cli) -> Result<(), AppError> {
    let ctx = Ctx::new(&cli.global)?;
    match cli.command {
        Command::List => list(&ctx),
        Command::Info => info(&ctx),
        Command::Dpi(args) => dpi(&ctx, args),
        Command::Rgb(args) => rgb(&ctx, args),
        Command::Profile(command) => profile(&ctx, command),
        Command::Apply(args) => apply(&ctx, args),
        Command::Backup(args) => backup(&ctx, args),
        Command::Restore(args) => restore(&ctx, args),
        Command::Raw(command) => raw(&ctx, command),
        Command::Udev(args) => udev(&ctx, args),
        Command::FixInput(args) => crate::input::fix_input(&ctx, args),
    }
}

fn print_json<T: Serialize>(value: &T) -> Result<(), AppError> {
    println!("{}", serde_json::to_string_pretty(value)?);
    Ok(())
}

fn list(ctx: &Ctx) -> Result<(), AppError> {
    let candidates = p91_protocol::hid::enumerate().map_err(DeviceError::from)?;
    let reports: Vec<p91_app::DeviceReport> = candidates
        .iter()
        .map(|candidate| p91_app::DeviceReport {
            path: candidate.path.clone(),
            interface: candidate.interface,
            usage_page: candidate.usage_page,
            usage: candidate.usage,
            vendor: candidate.is_vendor_interface(),
        })
        .collect();

    if ctx.global.json {
        return print_json(&reports);
    }
    if reports.is_empty() {
        ctx.say("no Bloody P91 found (09da:3110)");
        return Ok(());
    }
    for report in &reports {
        println!(
            "{}{}  iface={} usage_page=0x{:04x} usage=0x{:04x}",
            if report.vendor { "* " } else { "  " },
            report.path,
            report.interface,
            report.usage_page,
            report.usage
        );
    }
    ctx.say("* = vendor channel used by p91mouse");
    Ok(())
}

fn info(ctx: &Ctx) -> Result<(), AppError> {
    let mut mouse = ctx.open()?;
    // `bcdDevice` (USB release number) is reported as the raw value that sysfs
    // holds: the vendor tool prints a string of its own, and the first Linux run
    // showed that "0.18" from `0x0012` was just decimal arithmetic on a
    // binary-coded-decimal field.
    let firmware = usb::bcd_device(mouse.transport().path());
    let draft = ctx.draft().ok();
    let report = p91_app::info(&mut mouse, firmware, draft.as_ref());

    if ctx.global.json {
        return print_json(&report);
    }

    println!("model          : {}", report.model);
    println!(
        "usb            : {}:{}",
        report.vendor_id, report.product_id
    );
    println!("mouse id       : {}", report.mouse_id);
    println!(
        "firmware       : {}",
        report.firmware.clone().unwrap_or_else(|| "unknown".into())
    );
    println!("poll rate      : {} Hz", report.poll_rate_hz);
    println!(
        "blocks         : sens=0x{:02x} profile=0x{:02x}",
        report.sensitivity_block, report.profile_block
    );
    println!(
        "initialised    : {}",
        if report.initialized {
            "yes"
        } else {
            "NO — run Bloody WorkShop once"
        }
    );
    println!(
        "brightness     : {}",
        report
            .brightness
            .map(|level| level.to_string())
            .unwrap_or_else(|| "unreadable".into())
    );
    println!(
        "magic sens     : {}",
        report
            .magic_sensitivity
            .clone()
            .unwrap_or_else(|| "-".into())
    );
    println!(
        "magic profile  : {}",
        report.magic_profile.clone().unwrap_or_else(|| "-".into())
    );
    match &report.draft {
        Some(draft) => println!(
            "draft          : {} DPI, mode {}, profile {}{}",
            draft.dpi,
            draft.mode,
            draft.active_profile + 1,
            if draft.dirty { " (unapplied)" } else { "" }
        ),
        None => println!("draft          : none"),
    }
    Ok(())
}

fn dpi(ctx: &Ctx, args: DpiArgs) -> Result<(), AppError> {
    if args.list {
        if ctx.global.json {
            let rows: Vec<serde_json::Value> = dpi_table::CONFIRMED
                .iter()
                .map(|(dpi, code)| {
                    serde_json::json!({
                        "dpi": dpi,
                        "code": format!("{code:#04x}"),
                        "confirmed": true
                    })
                })
                .collect();
            return print_json(&rows);
        }
        println!("DPI    code  source");
        for &(dpi, code) in dpi_table::CONFIRMED {
            println!("{dpi:>5}  {code:#04x}  captured");
        }
        let mut value = dpi_table::CONFIRMED_MAX_DPI + dpi_table::DPI_STEP;
        while value <= dpi_table::MAX_DPI {
            if let Ok(code) = dpi_table::dpi_to_code(value) {
                println!("{value:>5}  {code:#04x}  formula (unconfirmed)");
            }
            value += dpi_table::DPI_STEP;
        }
        return Ok(());
    }

    let mut draft = ctx.draft()?;
    let mut changed = false;

    if let Some(value) = args.value {
        draft.state.sensitivity.dpi = value;
        changed = true;
    }
    if let Some(mode) = args.mode {
        draft.state.sensitivity.mode = mode;
        changed = true;
    }
    if let Some(axis) = args.axis_a {
        draft.state.sensitivity.axis_a = axis;
        changed = true;
    }
    if let Some(axis) = args.axis_b {
        draft.state.sensitivity.axis_b = axis;
        changed = true;
    }
    draft.state.sensitivity.validate()?;

    if changed {
        draft.dirty = true;
        ctx.save_draft(&draft)?;
    }

    if args.now {
        let mut mouse = ctx.open()?;
        mouse.set_live_dpi(&draft.state)?;
        ctx.say(&format!(
            "live DPI set to {} (memory untouched)",
            draft.state.sensitivity.dpi
        ));
    }

    if ctx.global.json {
        return print_json(&draft.state.sensitivity);
    }

    let pending = if draft.dirty {
        "  (pending: run `p91mouse apply`)"
    } else {
        ""
    };
    println!(
        "dpi={} mode={} axis_a=0x{:04x} axis_b=0x{:04x}{}",
        draft.state.sensitivity.dpi,
        draft.state.sensitivity.mode,
        draft.state.sensitivity.axis_a,
        draft.state.sensitivity.axis_b,
        pending
    );
    if !dpi_table::is_confirmed(draft.state.sensitivity.dpi) {
        println!(
            "note: {} DPI is extrapolated from the formula, not captured on hardware",
            draft.state.sensitivity.dpi
        );
    }
    Ok(())
}

fn rgb(ctx: &Ctx, args: RgbArgs) -> Result<(), AppError> {
    if args.read {
        let mut mouse = ctx.open()?;
        let level = mouse.read_brightness()?;
        if ctx.global.json {
            return print_json(&serde_json::json!({ "brightness": level, "source": "device" }));
        }
        println!("brightness={level} (read from the mouse)");
        return Ok(());
    }

    let mut draft = ctx.draft()?;
    if let Some(level) = args.level {
        let max = p91_protocol::consts::backlight::MAX_LEVEL;
        if level > max {
            return Err(AppError::other(format!(
                "brightness {level} is outside 0..={max}"
            )));
        }
        if draft.state.brightness != Some(level) {
            draft.state.brightness = Some(level);
            draft.dirty = true;
        }
        ctx.save_draft(&draft)?;
    }

    if args.now {
        let Some(level) = draft.state.brightness else {
            return Err(AppError::other(
                "the draft does not pin the brightness yet; run `p91mouse rgb 0..=3` first",
            ));
        };
        let mut mouse = ctx.open()?;
        mouse.set_brightness(level)?;
        ctx.say(&format!("brightness set to {level} on the mouse"));
    }

    if ctx.global.json {
        return print_json(&serde_json::json!({
            "brightness": draft.state.brightness,
            "pending": draft.dirty
        }));
    }
    match draft.state.brightness {
        Some(level) => println!(
            "brightness={level}{}",
            if args.now {
                ""
            } else {
                "  (pending: `apply` writes 0711 after the transaction)"
            }
        ),
        None => println!(
            "brightness=not set (the mouse keeps its current level; `p91mouse rgb 2` pins it)"
        ),
    }
    Ok(())
}

fn profile(ctx: &Ctx, command: ProfileCommand) -> Result<(), AppError> {
    match command {
        ProfileCommand::List => {
            let mut names = Vec::new();
            if let Ok(entries) = std::fs::read_dir(ctx.paths.profiles_dir()) {
                for entry in entries.flatten() {
                    let path = entry.path();
                    if path.extension().and_then(|ext| ext.to_str()) == Some("toml") {
                        if let Some(stem) = path.file_stem().and_then(|stem| stem.to_str()) {
                            names.push(stem.to_owned());
                        }
                    }
                }
            }
            names.sort();
            if ctx.global.json {
                return print_json(&names);
            }
            if names.is_empty() {
                ctx.say("no presets yet — create one with `p91mouse profile save <name>`");
            }
            for name in names {
                println!("{name}");
            }
            Ok(())
        }
        ProfileCommand::Show { name } => {
            let loaded = Profile::load(&ctx.paths.profile_file(&name))?;
            print!("{}", loaded.to_toml()?);
            Ok(())
        }
        ProfileCommand::Save { name } => {
            let draft = ctx.draft()?;
            let mut saved = Profile::from_state(name.clone(), &draft.state);
            saved.mouse_id = draft.device.clone();
            let path = ctx.paths.profile_file(&name);
            saved.save(&path)?;
            ctx.say(&format!("saved {}", path.display()));
            Ok(())
        }
        ProfileCommand::Load { name } => {
            let loaded = Profile::load(&ctx.paths.profile_file(&name))?;
            let mut draft = ctx.draft()?;
            draft.state = loaded.to_state();
            draft.dirty = true;
            ctx.save_draft(&draft)?;
            ctx.say(&format!(
                "{name} loaded into the draft; run `p91mouse apply`"
            ));
            Ok(())
        }
        ProfileCommand::Select { index } => {
            let mut mouse = ctx.open()?;
            mouse.select_profile(index)?;
            let mut draft = ctx.draft()?;
            draft.state.active_profile = index;
            draft.dirty = true;
            ctx.save_draft(&draft)?;
            ctx.say(&format!("profile {} is now active", index + 1));
            Ok(())
        }
        ProfileCommand::Export { name, file } => {
            let loaded = Profile::load(&ctx.paths.profile_file(&name))?;
            loaded.save(&file)?;
            ctx.say(&format!("exported to {}", file.display()));
            Ok(())
        }
        ProfileCommand::Import { file, name } => {
            let mut imported = Profile::load(&file)?;
            if let Some(name) = name {
                imported.name = name;
            }
            if imported.name.is_empty() {
                imported.name = file
                    .file_stem()
                    .and_then(|stem| stem.to_str())
                    .unwrap_or("imported")
                    .to_owned();
            }
            imported.save(&ctx.paths.profile_file(&imported.name))?;
            let mut draft = ctx.draft()?;
            draft.state = imported.to_state();
            draft.dirty = true;
            ctx.save_draft(&draft)?;
            ctx.say(&format!("imported {}; run `p91mouse apply`", imported.name));
            Ok(())
        }
        ProfileCommand::Reset => {
            let mut draft = ctx.draft()?;
            draft.state = MouseState::default();
            draft.dirty = true;
            ctx.save_draft(&draft)?;
            ctx.say("draft reset to defaults");
            Ok(())
        }
    }
}

fn apply(ctx: &Ctx, args: ApplyArgs) -> Result<(), AppError> {
    let mut draft = ctx.draft()?;
    let block = args.block.unwrap_or(DEFAULT_BLOCK);

    if args.dry_run {
        let report = p91_app::TransactionReport::dry_run(&draft.state, block)?;
        if ctx.global.json {
            return print_json(&report);
        }
        println!(
            "block 0x{block:02x}: {} pages, {} SET + {} GET, expected magic {}",
            report.pages.len(),
            report.writes,
            report.reads,
            report.expected_magic
        );
        for page in &report.pages {
            println!("  page 0x{:02x}  {}", page.page, page.payload);
        }
        for step in &report.steps {
            println!("  {:<3} {}", step.direction, step.bytes);
        }
        if let Some(level) = draft.state.brightness {
            println!("  plus `0711` brightness = {level} (written after the transaction)");
        } else {
            println!("  brightness left as is (the draft does not pin it)");
        }
        ctx.say("dry run: nothing was sent");
        return Ok(());
    }

    let mut mouse = ctx.open()?;
    let options = ApplyOptions {
        persist: !args.now,
        verify: !args.no_verify,
        skip_if_equal: !args.force_resend,
        force: args.force,
    };
    // The backlight is not part of the page transaction. `None` means the draft
    // never touched it, so the level that is already on the device is left alone
    // instead of writing the default `0` — that is what silently switched the
    // backlight off on the first Linux run. The draft is deliberately not
    // updated: the "not pinned" state has to survive `apply`. `p91_app::apply`
    // sends the pinned level last, after the commit; before it the LED came
    // back on.
    let report = p91_app::apply(&mut mouse, &draft.state, &options)?;

    if ctx.global.json {
        print_json(&report)?;
    } else {
        println!(
            "{}: dpi={} magic={} verified={}{}",
            report.outcome,
            report.dpi,
            report.magic.clone().unwrap_or_else(|| "-".into()),
            report.verified,
            report
                .brightness
                .map(|level| format!(" brightness={level}"))
                .unwrap_or_default()
        );
        if report.brightness.is_none() {
            ctx.say("backlight left as is (not pinned in the draft)");
        }
    }

    draft.dirty = false;
    if draft.device.is_none() {
        draft.device = Some(mouse.passport().mouse_id_hex());
    }
    ctx.save_draft(&draft)?;
    Ok(())
}

fn backup(ctx: &Ctx, args: BackupArgs) -> Result<(), AppError> {
    let mut mouse = ctx.open()?;
    let draft = ctx.draft()?;
    let backup = p91_app::snapshot(&mut mouse, draft.state)?;
    let path = match args.out {
        Some(path) => path,
        None => ctx.paths.backup_file(&backup.file_name()),
    };
    backup.save(&path)?;

    if ctx.global.json {
        return print_json(&backup);
    }
    ctx.say(&format!("backup written to {}", path.display()));
    println!("mouse id  : {}", backup.mouse_id);
    println!("magic sens: {}", backup.magic_sensitivity);
    let pages = match &backup.pages {
        Some(pages) => pages.len().to_string(),
        None => String::from("not dumped (the device cannot read pages back)"),
    };
    println!("pages     : {pages}");
    Ok(())
}

fn restore(ctx: &Ctx, args: RestoreArgs) -> Result<(), AppError> {
    // Without an argument the newest dump is used: the backups the tool writes
    // itself always land in the config directory, and typing their full path by
    // hand is what produced `io: No such file or directory` on the first Linux
    // run (the file it named lived on the Windows machine).
    let path = match args.file {
        Some(path) => path,
        None => ctx.paths.newest_backup().ok_or_else(|| {
            AppError::other(format!(
                "no backups in {}; run `p91mouse backup` first",
                ctx.paths.backups_dir().display()
            ))
        })?,
    };
    let backup = Backup::load(&path)?;

    if args.dry_run {
        let report = p91_app::TransactionReport::dry_run(&backup.state, backup.sensitivity_block)?;
        if ctx.global.json {
            return print_json(&report);
        }
        println!(
            "restore {} ({}): {} pages, expected magic {}, brightness {}",
            path.display(),
            backup.created,
            report.pages.len(),
            report.expected_magic,
            backup.brightness
        );
        ctx.say("dry run: nothing was sent");
        return Ok(());
    }

    let mut mouse = ctx.open()?;
    if !ctx.global.json {
        ctx.say(&format!("restoring {}", path.display()));
    }
    let report = p91_app::restore(&mut mouse, &backup)?;

    if ctx.global.json {
        print_json(&report)?;
    } else {
        println!(
            "{}: dpi={} brightness={} magic={}",
            report.outcome,
            report.dpi,
            backup.brightness,
            report.magic.clone().unwrap_or_else(|| "-".into())
        );
    }

    let mut draft = ctx.draft()?;
    draft.state = MouseState {
        sensitivity: backup.state.sensitivity,
        brightness: Some(backup.brightness),
        active_profile: backup.state.active_profile,
    };
    draft.dirty = false;
    ctx.save_draft(&draft)?;
    Ok(())
}

fn raw(ctx: &Ctx, command: RawCommand) -> Result<(), AppError> {
    match command {
        RawCommand::Send { hex: text } => {
            let trimmed = text.trim();
            let normalized = if trimmed.len() == 126 {
                format!("07{trimmed}")
            } else {
                trimmed.to_owned()
            };
            let frame =
                Frame::from_hex(&normalized).map_err(|error| AppError::other(error.to_string()))?;
            guard_raw_frame(&frame)?;
            let mut mouse = ctx.open()?;
            match mouse.exchange(frame)? {
                Some(reply) => println!("{}", reply.to_hex()),
                None => ctx.say("sent (no answer expected)"),
            }
            Ok(())
        }
    }
}

/// Refuse the one raw packet that is destructive without being obviously so.
///
/// `072f 79 [addr] [page] [flag]` is a page **write**; clearing the `0x80`
/// flag does not turn it into a read. Verified on hardware: sending
/// `072f 79 24 00 00 …` blanked `page00` of the sensitivity block, which then
/// had to be restored with a full `apply`.
fn guard_raw_frame(frame: &Frame) -> Result<(), AppError> {
    let is_page_write =
        frame.opcode() == consts::op::MEMORY && frame.byte(2) == Some(consts::mem::SUB_WRITE_PAGE);
    if is_page_write && frame.byte(5) != Some(consts::mem::WRITE_FLAG) {
        return Err(AppError::other(
            "`072f 79` is always a page write: without the 0x80 flag it writes a zero payload and \
             leaves the page blank (verified on hardware). Use `p91mouse apply` instead",
        ));
    }
    Ok(())
}

fn udev(ctx: &Ctx, args: UdevArgs) -> Result<(), AppError> {
    if !args.install {
        print!("{UDEV_RULE}");
        ctx.say(&format!(
            "install with:\n  sudo tee {RULE_PATH} >/dev/null <<'EOF'\n{UDEV_RULE}EOF\n  sudo udevadm control --reload-rules && sudo udevadm trigger"
        ));
        return Ok(());
    }
    std::fs::write(RULE_PATH, UDEV_RULE).map_err(|error| {
        AppError::other(format!("cannot write {RULE_PATH}: {error} (run as root)"))
    })?;
    ctx.say(&format!("installed {RULE_PATH}; re-plug the mouse"));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{RULE_PATH, UDEV_RULE};

    #[test]
    fn udev_rules_cover_the_vendor_channel_and_the_native_merger() {
        // The vendor HID channel `p91mouse dpi|rgb|apply` writes to.
        assert!(UDEV_RULE.contains(r#"SUBSYSTEM=="hidraw", ATTRS{idVendor}=="09da""#));
        // `fix-input --native` needs both: evdev read and uinput write.
        assert!(UDEV_RULE.contains(r#"SUBSYSTEM=="input", ATTRS{idVendor}=="09da""#));
        assert!(UDEV_RULE.contains(r#"KERNEL=="uinput", TAG+="uaccess""#));
        assert_eq!(RULE_PATH, "/etc/udev/rules.d/60-p91mouse.rules");
    }

    #[test]
    fn udev_rule_covers_the_virtual_pointer_by_name() {
        // The virtual pointer is not a USB device, so the `idVendor` rules above
        // cannot match it. It is found by the name `fix-input --native` hands to
        // `UI_DEV_SETUP`: without this line its `/dev/input/eventN` stays
        // `root:input 0660` with no ACL, and `evtest` / `libinput debug-events`
        // from the user's session cannot read the merged stream.
        let by_name = format!(
            r#"SUBSYSTEM=="input", ATTRS{{name}}=="{name}""#,
            name = crate::input::VIRTUAL_NAME
        );
        assert!(UDEV_RULE.contains(&by_name), "missing: {by_name}");
    }

    #[test]
    fn every_rule_line_grants_access() {
        // A rule without MODE or TAG silently does nothing; `udevadm verify`
        // would pass it, so the shape is asserted here.
        for line in UDEV_RULE.lines().filter(|line| !line.starts_with('#')) {
            assert!(
                line.contains("MODE=") || line.contains("TAG+="),
                "rule grants nothing: {line}"
            );
        }
    }

    #[test]
    fn shipped_rule_file_matches_the_installed_constant() {
        // `p91mouse udev --install` writes UDEV_RULE, the packages ship
        // `assets/60-p91mouse.rules`. They are the same rule or neither works:
        // a user who installed the package would otherwise get a hidraw rule
        // without the input/uinput lines the native merger needs.
        //
        // The checkout is CRLF (the project is edited on Windows too) while
        // udev wants LF; `packaging/make-linux-archive.py` strips the CR, so the
        // comparison normalises first and still catches real drift.
        let shipped = include_str!("../../../assets/60-p91mouse.rules").replace("\r\n", "\n");
        assert_eq!(
            shipped, UDEV_RULE,
            "assets/60-p91mouse.rules and handlers::UDEV_RULE have drifted apart"
        );
    }
}
