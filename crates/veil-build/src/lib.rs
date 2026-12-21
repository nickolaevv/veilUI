//! Path of Building (PoE2) build files.
//!
//! Every player keeps their characters as PoB builds (imported from the game
//! account inside PoB). VeilUI reads that XML file, so a friend only needs to
//! have their character in PoB2: no API keys or setup. The GGG OAuth API is
//! a later, optional source (see `docs/ARCHITECTURE.md`).

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use quick_xml::events::Event;
use quick_xml::Reader;

/// Summary of a build, read from the `<Build>` element.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BuildInfo {
    pub path: PathBuf,
    /// File name without `.xml`, as PoB shows it in its build list.
    pub name: String,
    pub level: Option<u32>,
    pub class: Option<String>,
    pub ascendancy: Option<String>,
}

impl BuildInfo {
    /// "Monk / Invoker, level 90".
    pub fn describe(&self) -> String {
        let class = match (&self.class, &self.ascendancy) {
            (Some(c), Some(a)) if a != "None" && !a.is_empty() => format!("{c} / {a}"),
            (Some(c), _) => c.clone(),
            _ => String::from("?"),
        };
        match self.level {
            Some(l) => format!("{class}, level {l}"),
            None => class,
        }
    }
}

#[derive(Debug)]
pub enum BuildError {
    Io(std::io::Error),
    Xml(String),
    /// The file has no `<Build>` element, so it is not a PoB build.
    NotABuild,
}

impl std::fmt::Display for BuildError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(e) => write!(f, "cannot read build file: {e}"),
            Self::Xml(e) => write!(f, "build file is not valid XML: {e}"),
            Self::NotABuild => write!(f, "file is not a Path of Building build"),
        }
    }
}

impl std::error::Error for BuildError {}

/// Folders where PoB2 keeps builds by default, most likely first.
pub fn default_build_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(user) = directories::UserDirs::new() {
        if let Some(docs) = user.document_dir() {
            dirs.push(docs.join("Path of Building (PoE2)").join("Builds"));
        }
    }
    dirs
}

/// The most recently saved build in the default folders: on first launch
/// this is almost always the character the player is playing right now.
pub fn find_latest_build() -> Option<PathBuf> {
    default_build_dirs()
        .iter()
        .filter_map(|d| latest_xml_in(d))
        .max_by_key(|(t, _)| *t)
        .map(|(_, p)| p)
}

fn latest_xml_in(dir: &Path) -> Option<(SystemTime, PathBuf)> {
    let mut best: Option<(SystemTime, PathBuf)> = None;
    // PoB allows sub-folders in the build list; walk them too (bounded depth).
    let mut stack = vec![(dir.to_path_buf(), 0)];
    while let Some((d, depth)) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&d) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(meta) = entry.metadata() else { continue };
            if meta.is_dir() && depth < 3 {
                stack.push((path, depth + 1));
            } else if path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("xml"))
            {
                let modified = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
                if best.as_ref().is_none_or(|(t, _)| modified > *t) {
                    best = Some((modified, path));
                }
            }
        }
    }
    best
}

pub fn load(path: &Path) -> Result<BuildInfo, BuildError> {
    let xml = std::fs::read_to_string(path).map_err(BuildError::Io)?;
    let mut info = parse(&xml)?;
    info.path = path.to_path_buf();
    info.name = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    Ok(info)
}

/// Read the `<Build level=".." className=".." ascendClassName="..">` element.
pub fn parse(xml: &str) -> Result<BuildInfo, BuildError> {
    let mut reader = Reader::from_str(xml);
    loop {
        match reader
            .read_event()
            .map_err(|e| BuildError::Xml(e.to_string()))?
        {
            Event::Start(e) | Event::Empty(e) if e.name().as_ref() == "Build" => {
                let mut info = BuildInfo::default();
                for attr in e.attributes().flatten() {
                    let value = attr
                        .normalized_value(quick_xml::XmlVersion::Implicit1_0)
                        .map_err(|e| BuildError::Xml(e.to_string()))?
                        .into_owned();
                    match attr.key.as_ref() {
                        "level" => info.level = value.parse().ok(),
                        "className" => info.class = Some(value),
                        "ascendClassName" => info.ascendancy = Some(value),
                        _ => {}
                    }
                }
                return Ok(info);
            }
            Event::Eof => return Err(BuildError::NotABuild),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BUILD: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<PathOfBuilding2>
    <Build level="87" targetVersion="0_1" className="Monk" ascendClassName="Invoker" mainSocketGroup="1">
        <PlayerStat stat="Life" value="2100"/>
    </Build>
    <Items/>
</PathOfBuilding2>"#;

    #[test]
    fn reads_build_element() {
        let info = parse(BUILD).unwrap();
        assert_eq!(info.level, Some(87));
        assert_eq!(info.class.as_deref(), Some("Monk"));
        assert_eq!(info.describe(), "Monk / Invoker, level 87");
    }

    #[test]
    fn rejects_other_xml() {
        assert!(matches!(
            parse("<root><a/></root>"),
            Err(BuildError::NotABuild)
        ));
    }

    #[test]
    fn finds_newest_file() {
        let dir = std::env::temp_dir().join(format!("veil-build-test-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        std::fs::write(dir.join("old.xml"), BUILD).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::write(dir.join("sub").join("new.xml"), BUILD).unwrap();
        std::fs::write(dir.join("notes.txt"), "x").unwrap();
        let (_, newest) = latest_xml_in(&dir).unwrap();
        assert_eq!(newest.file_name().unwrap(), "new.xml");
        let info = load(&newest).unwrap();
        assert_eq!(info.name, "new");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
