//! Finds the Path of Building (PoE2) the player already has: the build is
//! made there, so nothing needs to be downloaded.

use std::path::{Path, PathBuf};

const APP_FOLDER: &str = "Path of Building Community (PoE2)";

/// The folder with `Launch.lua` for `dir`: itself, or `src` in a source
/// checkout.
pub fn resolve_dir(dir: &Path) -> Option<PathBuf> {
    [dir.to_path_buf(), dir.join("src")]
        .into_iter()
        .find(|d| d.join("Launch.lua").is_file() && d.join("Modules").join("Main.lua").is_file())
}

/// The player's choice first, then what Windows knows, then usual places.
pub fn find_install(configured: Option<&Path>) -> Option<PathBuf> {
    if let Some(dir) = configured.and_then(resolve_dir) {
        return Some(dir);
    }
    registry_dirs()
        .into_iter()
        .chain(usual_dirs())
        .filter(|d| d.is_absolute())
        .find_map(|d| resolve_dir(&d))
}

fn usual_dirs() -> Vec<PathBuf> {
    let var = |name: &str| std::env::var_os(name).map(PathBuf::from);
    [
        var("APPDATA"),
        var("LOCALAPPDATA").map(|d| d.join("Programs")),
        var("ProgramFiles"),
        var("ProgramFiles(x86)"),
        var("ProgramData"),
    ]
    .into_iter()
    .flatten()
    .map(|d| d.join(APP_FOLDER))
    .collect()
}

/// The program in a registry command line such as `"C:\a b\x.exe" "%1"`,
/// `C:\a b\x.exe %1` or `C:\a b\x.exe,0`.
#[cfg_attr(not(windows), allow(dead_code))]
fn command_exe(command: &str) -> Option<&str> {
    let command = command.trim();
    let exe = if let Some(quoted) = command.strip_prefix('"') {
        quoted.split('"').next()?
    } else {
        // Unquoted paths may contain spaces, so cut after ".exe", not at one.
        let lower = command.to_ascii_lowercase();
        let end = lower
            .match_indices(".exe")
            .map(|(i, m)| i + m.len())
            .find(|&end| matches!(command[end..].chars().next(), None | Some(' ' | ',')))?;
        &command[..end]
    };
    (!exe.is_empty()).then_some(exe)
}

#[cfg(windows)]
fn registry_dirs() -> Vec<PathBuf> {
    use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
    use winreg::RegKey;

    fn exe_dir(command: &str) -> Option<PathBuf> {
        Path::new(command_exe(command)?)
            .parent()
            .map(Path::to_path_buf)
    }

    let hives = [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE].map(RegKey::predef);
    let mut dirs = Vec::new();

    // The handler of pob2:// links.
    for hive in &hives {
        let command = hive
            .open_subkey(r"Software\Classes\pob2\shell\open\command")
            .and_then(|key| key.get_value::<String, _>(""));
        if let Ok(command) = command {
            dirs.extend(exe_dir(&command));
        }
    }

    for hive in &hives {
        for path in [
            r"Software\Microsoft\Windows\CurrentVersion\Uninstall",
            r"Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall",
        ] {
            let Ok(uninstall) = hive.open_subkey(path) else {
                continue;
            };
            for name in uninstall.enum_keys().flatten() {
                let Ok(app) = uninstall.open_subkey(name) else {
                    continue;
                };
                let value = |name: &str| app.get_value::<String, _>(name).ok();
                let is_pob2 = value("DisplayName")
                    .is_some_and(|n| n.contains("Path of Building") && n.contains("PoE2"));
                if !is_pob2 {
                    continue;
                }
                if let Some(location) = value("InstallLocation") {
                    dirs.push(PathBuf::from(location.trim().trim_matches('"')));
                }
                for command in ["UninstallString", "DisplayIcon"] {
                    dirs.extend(value(command).as_deref().and_then(exe_dir));
                }
            }
        }
    }
    dirs
}

#[cfg(not(windows))]
fn registry_dirs() -> Vec<PathBuf> {
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_registry_command_lines() {
        let exe = r"C:\ProgramFiles\Path of Building Community (PoE2)\Path{space}of{space}Building-PoE2.exe";
        for command in [
            format!(r#""{exe}" "%1""#),
            format!("{exe} %1"),
            format!("{exe},0"),
            format!(r#""{exe}",0"#),
            format!("  {exe}  "),
        ] {
            assert_eq!(command_exe(&command), Some(exe), "{command}");
        }
        assert_eq!(command_exe(r"C:\a.exed\b.EXE -x"), Some(r"C:\a.exed\b.EXE"));
        assert_eq!(command_exe("MsiExec /X{1234}"), None);
        assert_eq!(command_exe(""), None);
        assert_eq!(command_exe(r#""""#), None);
    }

    #[test]
    fn validates_folders() {
        let root = std::env::temp_dir().join(format!("veil-pob-install-{}", std::process::id()));
        let flat = root.join("flat");
        let checkout = root.join("checkout");
        for dir in [&flat, &checkout.join("src")] {
            std::fs::create_dir_all(dir.join("Modules")).unwrap();
            std::fs::write(dir.join("Launch.lua"), "").unwrap();
            std::fs::write(dir.join("Modules").join("Main.lua"), "").unwrap();
        }
        assert_eq!(resolve_dir(&flat), Some(flat.clone()));
        assert_eq!(resolve_dir(&checkout), Some(checkout.join("src")));
        assert_eq!(resolve_dir(&root), None);
        assert_eq!(find_install(Some(&checkout)), Some(checkout.join("src")));
        std::fs::remove_dir_all(root).unwrap();
    }
}
