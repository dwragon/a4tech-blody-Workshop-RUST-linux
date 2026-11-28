//! Interface preferences kept next to the draft (`config.toml`).
//!
//! The file is intentionally tiny: language, last tab and GUI zoom. It is
//! written by the frontends, never by the CLI, and a missing or broken file
//! simply means "defaults".

use std::path::{Path, PathBuf};

use p91_app::Paths;
use serde::{Deserialize, Serialize};

use crate::i18n::Lang;
use crate::model::Screen;

/// Smallest GUI zoom.
pub const MIN_ZOOM: f32 = 0.6;
/// Largest GUI zoom.
pub const MAX_ZOOM: f32 = 2.5;
/// One `Ctrl +/-` step.
pub const ZOOM_STEP: f32 = 0.1;

/// Everything the interface remembers between runs.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct UiPrefs {
    /// Interface language.
    pub lang: Lang,
    /// Last open tab.
    pub screen: Screen,
    /// GUI zoom factor.
    pub zoom: f32,
}

impl Default for UiPrefs {
    fn default() -> Self {
        Self {
            lang: Lang::En,
            screen: Screen::Device,
            zoom: 1.0,
        }
    }
}

impl UiPrefs {
    /// Read `config.toml`, falling back to defaults on any problem.
    pub fn load(paths: &Paths) -> Self {
        Self::load_file(&paths.config_file())
    }

    /// Read `config.toml`; when it does not exist yet, take the language from
    /// the environment (`$LC_ALL`/`$LANG`) instead of hard-coding English.
    pub fn load_with_locale(paths: &Paths) -> Self {
        let path = paths.config_file();
        if path.exists() {
            Self::load_file(&path)
        } else {
            Self {
                lang: Lang::detect(),
                ..Self::default()
            }
        }
    }

    /// Read a specific file (tests, `--config-dir`).
    pub fn load_file(path: &Path) -> Self {
        let Ok(text) = std::fs::read_to_string(path) else {
            return Self::default();
        };
        toml::from_str::<Self>(&text)
            .map(Self::sanitised)
            .unwrap_or_default()
    }

    /// Write `config.toml`, creating the directory.
    pub fn save(&self, paths: &Paths) -> std::io::Result<()> {
        self.save_file(&paths.config_file())
    }

    /// Write a specific file.
    pub fn save_file(&self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let text = toml::to_string_pretty(self)
            .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error))?;
        std::fs::write(path, text)
    }

    /// Clamp the zoom and keep the screen valid.
    pub fn sanitised(mut self) -> Self {
        self.zoom = clamp_zoom(self.zoom);
        self
    }

    /// Zoom in one step; returns true when the value changed.
    pub fn zoom_in(&mut self) -> bool {
        let next = clamp_zoom(self.zoom + ZOOM_STEP);
        let changed = (next - self.zoom).abs() > f32::EPSILON;
        self.zoom = next;
        changed
    }

    /// Zoom out one step; returns true when the value changed.
    pub fn zoom_out(&mut self) -> bool {
        let next = clamp_zoom(self.zoom - ZOOM_STEP);
        let changed = (next - self.zoom).abs() > f32::EPSILON;
        self.zoom = next;
        changed
    }

    /// Back to 100 %.
    pub fn zoom_reset(&mut self) -> bool {
        let changed = (self.zoom - 1.0).abs() > f32::EPSILON;
        self.zoom = 1.0;
        changed
    }

    /// Path the prefs are stored at.
    pub fn file(paths: &Paths) -> PathBuf {
        paths.config_file()
    }
}

/// Clamp a zoom factor into [`MIN_ZOOM`]..=[`MAX_ZOOM`].
pub fn clamp_zoom(zoom: f32) -> f32 {
    if zoom.is_finite() {
        zoom.clamp(MIN_ZOOM, MAX_ZOOM)
    } else {
        1.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefs_round_trip_and_tolerate_garbage() {
        let root = std::env::temp_dir().join(format!("p91-ui-prefs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let paths = Paths::with_root(&root);

        let prefs = UiPrefs {
            lang: Lang::Ru,
            screen: Screen::Sensitivity,
            zoom: 1.4,
        };
        prefs.save(&paths).unwrap();

        let loaded = UiPrefs::load(&paths);
        assert_eq!(loaded, prefs);

        std::fs::write(paths.config_file(), "lang = \"xx\"\n").unwrap();
        assert_eq!(UiPrefs::load(&paths), UiPrefs::default());

        std::fs::write(paths.config_file(), "lang = \"ru\"\nzoom = 99.0\n").unwrap();
        let loaded = UiPrefs::load(&paths);
        assert_eq!(loaded.lang, Lang::Ru);
        assert_eq!(loaded.zoom, MAX_ZOOM);

        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn missing_config_takes_the_language_from_the_locale() {
        let root = std::env::temp_dir().join(format!("p91-ui-locale-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let paths = Paths::with_root(&root);
        paths.ensure().unwrap();

        let prefs = UiPrefs::load_with_locale(&paths);
        assert_eq!(prefs.zoom, 1.0);
        assert_eq!(prefs.screen, Screen::Device);
        assert!(matches!(prefs.lang, Lang::En | Lang::Ru));

        let saved = UiPrefs {
            lang: Lang::Ru,
            screen: Screen::Log,
            zoom: 1.3,
        };
        saved.save(&paths).unwrap();
        assert_eq!(UiPrefs::load_with_locale(&paths), saved);

        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn zoom_steps_stay_inside_the_limits() {
        let mut prefs = UiPrefs::default();
        for _ in 0..100 {
            prefs.zoom_in();
        }
        assert_eq!(prefs.zoom, MAX_ZOOM);
        assert!(!prefs.zoom_in());
        for _ in 0..100 {
            prefs.zoom_out();
        }
        assert_eq!(prefs.zoom, MIN_ZOOM);
        assert!(!prefs.zoom_out());
        assert_eq!(clamp_zoom(f32::NAN), 1.0);
        assert!(prefs.zoom_reset());
        assert_eq!(prefs.zoom, 1.0);
    }
}
