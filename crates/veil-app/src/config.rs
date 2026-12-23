//! Per-user settings and log in `%APPDATA%\VeilUI\config`.

use std::io::Write;
use std::path::PathBuf;
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Empty on first launch: the newest build in the PoB2 folder is picked.
    pub build_path: Option<PathBuf>,
    /// Empty: the installed Path of Building 2 is found automatically.
    pub pob_dir: Option<PathBuf>,
    pub show_seconds: u64,
    pub any_window: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            build_path: None,
            pob_dir: None,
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
    /// A broken file is left untouched (the player may be editing it).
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

/// Release builds have no console, so lines also go to `veilui.log`.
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
            pob_dir: Some("C:/PoB".into()),
            ..Default::default()
        };
        let back: Settings = toml::from_str(&toml::to_string_pretty(&s).unwrap()).unwrap();
        assert_eq!(back, s);
    }
}
