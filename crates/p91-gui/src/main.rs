//! `p91mouse-gui` — an egui window over the shared [`p91_ui`] core.
//!
//! Same screens, same actions, same state machine as the TUI; the only new code
//! is the widget mapping and the zoom/menu chrome.

#![warn(missing_docs)]

mod app;

use std::path::PathBuf;
use std::process::ExitCode;

use clap::Parser;
use eframe::egui;
use p91_app::Paths;
use p91_ui::{Backend, Key, Lang, LiveBackend, OfflineBackend, UiPrefs};

use crate::app::GuiApp;

/// Settings window for the A4Tech Bloody P91.
#[derive(Parser, Debug)]
#[command(name = "p91mouse-gui", version, about = "Bloody P91 settings window")]
struct Cli {
    /// Config root (default: `$XDG_CONFIG_HOME/p91mouse`).
    #[arg(long, value_name = "DIR")]
    config_dir: Option<PathBuf>,
    /// Explicit HID path (default: auto-detect the vendor collection).
    #[arg(long, value_name = "PATH")]
    device: Option<String>,
    /// Interface language: `en` or `ru` (default: config, then `$LANG`).
    #[arg(long, value_name = "LANG")]
    lang: Option<String>,
    /// Do not touch the mouse; show the built-in sample.
    #[arg(long)]
    offline: bool,
    /// Initial window width.
    #[arg(long, default_value_t = 1000.0, value_name = "PX")]
    width: f32,
    /// Initial window height.
    #[arg(long, default_value_t = 720.0, value_name = "PX")]
    height: f32,
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), String> {
    let cli = Cli::parse();
    let paths = match &cli.config_dir {
        Some(dir) => Paths::with_root(dir),
        None => Paths::resolve(),
    };
    paths.ensure().map_err(|error| format!("config: {error}"))?;
    let prefs = UiPrefs::load_with_locale(&paths);
    let lang = match cli.lang.as_deref() {
        Some(raw) => {
            Lang::from_code(raw).ok_or_else(|| format!("unknown language {raw:?}; use en or ru"))?
        }
        None => prefs.lang,
    };
    let backend: Box<dyn Backend> = if cli.offline {
        Box::new(OfflineBackend::new())
    } else {
        Box::new(LiveBackend::new(paths.clone(), cli.device.clone()))
    };

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([cli.width.max(720.0), cli.height.max(480.0)])
            .with_min_inner_size([680.0, 460.0])
            .with_title(Key::WindowTitle.text(lang)),
        ..Default::default()
    };
    eframe::run_native(
        "p91mouse",
        options,
        Box::new(move |cc| Ok(Box::new(GuiApp::new(cc, backend, prefs, paths, lang)))),
    )
    .map_err(|error| format!("window: {error}"))
}
