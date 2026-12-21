//! Per-user settings and log, stored in the user profile so every friend
//! gets their own: `%APPDATA%\VeilUI\config\config.toml` on Windows.
//! The file is created with defaults on first launch, so nothing has to be
//! set up by hand.

use std::io::Write;
use std::path::PathBuf;
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Path of Building build to evaluate items against. Empty on first
    /// launch: the newest build in the PoB2 builds folder is picked.
    pub build_path: Option<PathBuf>,
    /// How long the panel stays on screen after a copy.
    pub show_seconds: u64,
    /// React to item text copied in any window, not only in the game.
    pub any_window: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            build_path: None,
            show_seconds: 8,
            any_window: false,
        }
    }
}

pub fn dir() -> Option<PathBuf> {
    directories::ProjectDirs::from("", "", "VeilUI").map(|d| d.config_dir().to_path_buf())
}

fn file() -> Option<PathBuf> {
    dir().map(|d| d.join("config.toml"))
}

impl Settings {
    /// Load settings; on first launch write the defaults. A broken file is
    /// left untouched (the player may be editing it) and defaults are used.
    pub fn load() -> Self {
        let Some(path) = file() else {
            return Self::default();
        };
        match std::fs::read_to_string(&path) {
            Ok(text) => toml::from_str(&text).unwrap_or_else(|e| {
                log(&format!("config.toml is invalid, using defaults: {e}"));
                Self::default()
            }),
            Err(_) => {
                let settings = Self::default();
                settings.save();
                settings
            }
        }
    }

    pub fn save(&self) {
        let Some(path) = file() else { return };
        let result = (|| -> Result<(), Box<dyn std::error::Error>> {
            std::fs::create_dir_all(path.parent().ok_or("no parent")?)?;
            std::fs::write(&path, toml::to_string_pretty(self)?)?;
            Ok(())
        })();
        if let Err(e) = result {
            log(&format!("cannot save {}: {e}", path.display()));
        }
    }
}

/// Write a line to stderr and to `veilui.log` next to the config. Release
/// builds have no console window, so the log file is what a friend sends
/// back when something does not work.
pub fn log(msg: &str) {
    static LOG: OnceLock<Option<std::sync::Mutex<std::fs::File>>> = OnceLock::new();
    eprintln!("{msg}");
    let file = LOG.get_or_init(|| {
        let dir = dir()?;
        std::fs::create_dir_all(&dir).ok()?;
        std::fs::File::create(dir.join("veilui.log"))
            .ok()
            .map(std::sync::Mutex::new)
    });
    if let Some(Ok(mut f)) = file.as_ref().map(|m| m.lock()) {
        let _ = writeln!(f, "{msg}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_fields_use_defaults() {
        let s: Settings = toml::from_str("any_window = true").unwrap();
        assert!(s.any_window);
        assert_eq!(s.show_seconds, 8);
        assert_eq!(s.build_path, None);
    }

    #[test]
    fn round_trip() {
        let s = Settings {
            build_path: Some("C:/b.xml".into()),
            ..Default::default()
        };
        let back: Settings = toml::from_str(&toml::to_string_pretty(&s).unwrap()).unwrap();
        assert_eq!(back, s);
    }
}
