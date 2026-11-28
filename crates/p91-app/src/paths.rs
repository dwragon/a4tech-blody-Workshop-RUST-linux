//! Where the tool keeps its files.
//!
//! Everything is plain text under `~/.config/p91mouse` so it can be diffed,
//! versioned and copied between machines.

use std::env;
use std::path::{Path, PathBuf};

/// Directory name used everywhere.
pub const APP_NAME: &str = "p91mouse";

/// Resolved config root.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Paths {
    /// `~/.config/p91mouse`.
    pub root: PathBuf,
}

impl Paths {
    /// Resolve from the environment (`P91_CONFIG_DIR`, then XDG, then APPDATA).
    pub fn resolve() -> Self {
        Self {
            root: default_root(),
        }
    }

    /// Use an explicit root (tests, `--config-dir`).
    pub fn with_root(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    /// Named presets.
    pub fn profiles_dir(&self) -> PathBuf {
        self.root.join("profiles")
    }

    /// One preset file.
    pub fn profile_file(&self, name: &str) -> PathBuf {
        self.profiles_dir().join(format!("{name}.toml"))
    }

    /// Pending, not-yet-applied changes (the "draft" of the TZ).
    pub fn draft_file(&self) -> PathBuf {
        self.root.join("draft.toml")
    }

    /// Global settings.
    pub fn config_file(&self) -> PathBuf {
        self.root.join("config.toml")
    }

    /// Where full dumps land.
    pub fn backups_dir(&self) -> PathBuf {
        self.root.join("backups")
    }

    /// One backup file.
    pub fn backup_file(&self, name: &str) -> PathBuf {
        self.backups_dir().join(name)
    }

    /// Newest backup in [`Paths::backups_dir`], `None` when there is none.
    ///
    /// Names are `p91-<MouseID>-<YYYY-MM-DD_HHMM>.json`, so sorting by name is
    /// enough to find the latest dump and no timestamp parsing is needed.
    pub fn newest_backup(&self) -> Option<PathBuf> {
        let mut files: Vec<PathBuf> = std::fs::read_dir(self.backups_dir())
            .ok()?
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| path.extension().and_then(|ext| ext.to_str()) == Some("json"))
            .collect();
        files.sort();
        files.pop()
    }

    /// Create every directory the tool uses.
    pub fn ensure(&self) -> std::io::Result<()> {
        std::fs::create_dir_all(&self.root)?;
        std::fs::create_dir_all(self.profiles_dir())?;
        std::fs::create_dir_all(self.backups_dir())?;
        Ok(())
    }

    /// Relative name of a file inside the config root, for logs.
    pub fn display(&self, path: &Path) -> String {
        path.strip_prefix(&self.root)
            .unwrap_or(path)
            .display()
            .to_string()
    }
}

fn default_root() -> PathBuf {
    if let Some(explicit) = env::var_os("P91_CONFIG_DIR") {
        return PathBuf::from(explicit);
    }
    if let Some(xdg) = env::var_os("XDG_CONFIG_HOME") {
        return PathBuf::from(xdg).join(APP_NAME);
    }
    #[cfg(windows)]
    if let Some(appdata) = env::var_os("APPDATA") {
        return PathBuf::from(appdata).join(APP_NAME);
    }
    if let Some(home) = env::var_os("HOME") {
        return PathBuf::from(home).join(".config").join(APP_NAME);
    }
    PathBuf::from(format!("{APP_NAME}-config"))
}
