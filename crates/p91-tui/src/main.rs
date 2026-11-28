//! `p91mouse-tui` — a terminal interface over the shared [`p91_ui`] core.
//!
//! The binary is a thin shell: it opens a backend, hands it to [`p91_ui::App`]
//! and translates key events into [`p91_ui::Action`]s. Everything visible comes
//! from [`p91_ui::App::view`], which is also what the GUI paints.

#![warn(missing_docs)]

mod keys;
mod view;

use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

use clap::Parser;
use p91_app::Paths;
use p91_ui::{Action, App, Backend, Lang, LiveBackend, OfflineBackend, Screen, Status, UiPrefs};

/// Text interface for the A4Tech Bloody P91.
#[derive(Parser, Debug)]
#[command(name = "p91mouse-tui", version, about = "Bloody P91 text interface")]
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
    /// Render one frame to stdout and exit (no TTY required).
    #[arg(long)]
    snapshot: bool,
    /// Screen for `--snapshot` (`device`, `sensitivity`, `lighting`, `profiles`,
    /// `buttons`, `macros`, `input`, `log`).
    #[arg(long, value_name = "SCREEN")]
    screen: Option<String>,
    /// Snapshot width in columns.
    #[arg(long, default_value_t = 100, value_name = "COLS")]
    width: u16,
    /// Snapshot height in rows.
    #[arg(long, default_value_t = 30, value_name = "ROWS")]
    height: u16,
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
    let screen = match cli.screen.as_deref() {
        Some(raw) => Some(
            Screen::from_name(raw)
                .ok_or_else(|| format!("unknown screen {raw:?}; try `device` or `sensitivity`"))?,
        ),
        None => None,
    };

    if cli.snapshot {
        return snapshot(lang, screen, &cli);
    }

    let mut backend: Box<dyn Backend> = if cli.offline {
        Box::new(OfflineBackend::new())
    } else {
        Box::new(LiveBackend::new(paths.clone(), cli.device.clone()))
    };
    let mut app = App::start(lang, prefs.zoom, backend.as_mut());
    if let Some(screen) = screen {
        app.set_screen(screen, backend.as_mut());
    }

    let result = event_loop(&mut app, backend.as_mut());
    let mut prefs = prefs;
    prefs.lang = app.lang;
    prefs.screen = app.screen;
    if let Err(error) = prefs.save(&paths) {
        eprintln!(
            "warning: could not save {}: {error}",
            UiPrefs::file(&paths).display()
        );
    }
    result.map_err(|error| format!("terminal: {error}"))
}

fn snapshot(lang: Lang, screen: Option<Screen>, cli: &Cli) -> Result<(), String> {
    let mut backend = OfflineBackend::new();
    let mut app = App::start(lang, 1.0, &mut backend);
    if let Some(screen) = screen {
        app.set_screen(screen, &mut backend);
    }
    print!(
        "{}",
        view::snapshot(&app, cli.width.max(20), cli.height.max(6))
    );
    Ok(())
}

fn event_loop(app: &mut App, backend: &mut dyn Backend) -> std::io::Result<()> {
    let mut terminal = ratatui::init();
    let result = run_frames(&mut terminal, app, backend);
    ratatui::restore();
    result
}

fn run_frames(
    terminal: &mut ratatui::DefaultTerminal,
    app: &mut App,
    backend: &mut dyn Backend,
) -> std::io::Result<()> {
    loop {
        terminal.draw(|frame| view::draw(app, frame))?;
        if app.quit {
            return Ok(());
        }
        if !crossterm::event::poll(Duration::from_millis(250))? {
            continue;
        }
        let crossterm::event::Event::Key(key) = crossterm::event::read()? else {
            continue;
        };
        if let Some(action) = keys::translate(key, &app.mode) {
            if is_slow(&action) {
                // Paint "working…" before the blocking HID transaction.
                app.status = Status::Busy;
                terminal.draw(|frame| view::draw(app, frame))?;
            }
            app.dispatch(action, backend);
        }
    }
}

/// Device operations that take long enough to warrant a busy frame.
fn is_slow(action: &Action) -> bool {
    !matches!(
        action,
        Action::Up
            | Action::Down
            | Action::Select(_)
            | Action::Increase
            | Action::Decrease
            | Action::ToggleHelp
            | Action::ToggleLanguage
            | Action::NextScreen
            | Action::PrevScreen
            | Action::Goto(_)
            | Action::PromptChar(_)
            | Action::PromptBackspace
            | Action::PromptCancel
            | Action::ClearLog
            | Action::Quit
            | Action::SetChoice { .. }
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_device_operations_are_slow() {
        assert!(is_slow(&Action::Apply));
        assert!(is_slow(&Action::Backup));
        assert!(is_slow(&Action::Reload));
        assert!(is_slow(&Action::SetValue {
            id: p91_ui::RowId::Dpi,
            value: 800
        }));
        assert!(!is_slow(&Action::Down));
        assert!(!is_slow(&Action::Increase));
        assert!(!is_slow(&Action::SetChoice {
            id: p91_ui::RowId::Brightness,
            selected: 2
        }));
    }
}
