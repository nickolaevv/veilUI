//! Game-like fonts for the overlay panel.
//!
//! Path of Exile uses Fontin by exljbris (Fontin SmallCaps for item names,
//! Fontin Regular for text). Its license does not allow redistributing the
//! font files, so VeilUI ships Alegreya and Alegreya SC instead (SIL Open
//! Font License, see `assets/fonts/OFL.txt`): a similar humanist serif with
//! small caps and Cyrillic. If the player installed Fontin, or put it into a
//! `fonts` folder next to `veilui.exe`, Fontin is used first.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use eframe::egui::{self, FontData, FontDefinitions, FontFamily};

const ALEGREYA: &[u8] = include_bytes!("../assets/fonts/Alegreya-Variable.ttf");
const ALEGREYA_SC: &[u8] = include_bytes!("../assets/fonts/AlegreyaSC-Regular.ttf");

/// Font family for item names and base types (Fontin SmallCaps when found).
pub fn heading() -> FontFamily {
    FontFamily::Name("veil-heading".into())
}

#[derive(Debug, Default, PartialEq, Eq)]
struct Found {
    small_caps: Option<PathBuf>,
    regular: Option<PathBuf>,
}

/// Install game-like fonts into `ctx`. Returns a short description of what
/// was loaded, for the startup log.
pub fn install(ctx: &egui::Context) -> String {
    let found = search_dirs().iter().fold(Found::default(), |mut acc, dir| {
        let f = scan_dir(dir);
        acc.small_caps = acc.small_caps.or(f.small_caps);
        acc.regular = acc.regular.or(f.regular);
        acc
    });

    let mut defs = FontDefinitions::default();
    let defaults = defs
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    defs.font_data
        .insert("alegreya".into(), Arc::new(FontData::from_static(ALEGREYA)));
    defs.font_data.insert(
        "alegreya-sc".into(),
        Arc::new(FontData::from_static(ALEGREYA_SC)),
    );
    let mut load = |key: &str, path: &Option<PathBuf>| -> Option<String> {
        let bytes = std::fs::read(path.as_ref()?).ok()?;
        defs.font_data
            .insert(key.to_string(), Arc::new(FontData::from_owned(bytes)));
        Some(key.to_string())
    };
    let fontin_sc = load("fontin-smallcaps", &found.small_caps);
    let fontin = load("fontin-regular", &found.regular);

    // Fontin first when installed; Alegreya covers what Fontin lacks
    // (Cyrillic), then egui defaults for symbols.
    let chain = |first: &[Option<String>], fallback: &[&str]| -> Vec<String> {
        first
            .iter()
            .flatten()
            .cloned()
            .chain(fallback.iter().map(|s| s.to_string()))
            .chain(defaults.iter().cloned())
            .collect()
    };
    let body = chain(&[fontin], &["alegreya"]);
    let head = chain(&[fontin_sc], &["alegreya-sc", "alegreya"]);
    defs.families.insert(FontFamily::Proportional, body);
    defs.families.insert(heading(), head);
    ctx.set_fonts(defs);

    let show = |p: &Option<PathBuf>, builtin: &str| {
        p.as_deref()
            .map_or(builtin.to_string(), |p| p.display().to_string())
    };
    format!(
        "Fonts: headings {}, text {}",
        show(&found.small_caps, "Alegreya SC (built-in)"),
        show(&found.regular, "Alegreya (built-in)"),
    )
}

/// `fonts` next to the executable first, then per-user and system fonts.
fn search_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(exe_dir) = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
    {
        dirs.push(exe_dir.join("fonts"));
    }
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        dirs.push(
            PathBuf::from(local)
                .join("Microsoft")
                .join("Windows")
                .join("Fonts"),
        );
    }
    if let Some(windir) = std::env::var_os("WINDIR") {
        dirs.push(PathBuf::from(windir).join("Fonts"));
    }
    if let Some(home) = std::env::var_os("HOME") {
        dirs.push(PathBuf::from(home).join(".local/share/fonts"));
    }
    dirs
}

fn scan_dir(dir: &Path) -> Found {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Found::default();
    };
    let mut names: Vec<PathBuf> = entries.filter_map(|e| e.ok().map(|e| e.path())).collect();
    names.sort();
    pick(&names)
}

/// Choose Fontin files by name. Bold, italic and Fontin Sans are skipped:
/// the game text uses the plain cuts.
fn pick(paths: &[PathBuf]) -> Found {
    let mut found = Found::default();
    for path in paths {
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let lower = name.to_ascii_lowercase().replace([' ', '_', '-'], "");
        if !(lower.ends_with(".otf") || lower.ends_with(".ttf")) || !lower.starts_with("fontin") {
            continue;
        }
        if lower.contains("sans") || lower.contains("bold") || lower.contains("italic") {
            continue;
        }
        if lower.contains("smallcaps") || lower.contains("sc.") {
            found.small_caps.get_or_insert_with(|| path.clone());
        } else {
            found.regular.get_or_insert_with(|| path.clone());
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paths(names: &[&str]) -> Vec<PathBuf> {
        names.iter().map(PathBuf::from).collect()
    }

    #[test]
    fn picks_plain_fontin_cuts() {
        let found = pick(&paths(&[
            "arial.ttf",
            "Fontin-Bold.otf",
            "Fontin-Italic.otf",
            "Fontin-Regular.otf",
            "Fontin-SmallCaps.otf",
            "Fontin_Sans_R_45b.otf",
        ]));
        assert_eq!(found.regular, Some(PathBuf::from("Fontin-Regular.otf")));
        assert_eq!(
            found.small_caps,
            Some(PathBuf::from("Fontin-SmallCaps.otf"))
        );
    }

    #[test]
    fn nothing_found() {
        assert_eq!(
            pick(&paths(&["segoeui.ttf", "fontin.txt"])),
            Found::default()
        );
    }
}
