//! Parser for Path of Exile 2 item text.
//!
//! In game, hovering an item and pressing `Ctrl+C` copies a plain-text
//! description to the clipboard (`Ctrl+Alt+C` copies the "advanced" variant
//! with affix names and tiers). This crate turns that text into an [`Item`].
//!
//! The parser is deliberately lenient: unknown sections are kept as
//! modifiers or flavour text instead of failing, because GGG changes the
//! format between patches. Only the English client is supported, since
//! Path of Building and the trade API both work with English mod text.

mod modifier;

pub use modifier::{AffixInfo, AffixKind, ModKind, Modifier};

const SEPARATOR: &str = "--------";

/// Item rarity as shown in the `Rarity:` line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rarity {
    Normal,
    Magic,
    Rare,
    Unique,
    Currency,
    Gem,
    Other,
}

impl Rarity {
    fn parse(s: &str) -> Self {
        match s.trim() {
            "Normal" => Self::Normal,
            "Magic" => Self::Magic,
            "Rare" => Self::Rare,
            "Unique" => Self::Unique,
            "Currency" => Self::Currency,
            "Gem" => Self::Gem,
            _ => Self::Other,
        }
    }
}

/// A `Key: Value` line from the properties block (armour, damage, quality...).
#[derive(Debug, Clone, PartialEq)]
pub struct Property {
    pub name: String,
    pub value: String,
    /// The game marks values changed by mods or quality with `(augmented)`.
    pub augmented: bool,
}

impl Property {
    /// First number in the value, e.g. `"+20%"` -> 20.0, `"10-20"` -> 10.0.
    pub fn number(&self) -> Option<f64> {
        modifier::numbers(&self.value).first().copied()
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Requirements {
    pub level: Option<u32>,
    pub str: Option<u32>,
    pub dex: Option<u32>,
    pub int: Option<u32>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    pub item_class: Option<String>,
    pub rarity: Rarity,
    /// Generated or unique name; `None` for normal/magic items.
    pub name: Option<String>,
    /// Base type ("Advanced Chain Mail"). For magic items this is the full
    /// line including affix words, because they cannot be split reliably
    /// without a base type list.
    pub base_type: String,
    pub properties: Vec<Property>,
    pub requirements: Requirements,
    pub item_level: Option<u32>,
    pub sockets: Option<String>,
    pub mods: Vec<Modifier>,
    pub corrupted: bool,
    pub unidentified: bool,
    pub mirrored: bool,
    /// Lines we did not understand (flavour text, usage hints, notes).
    pub other: Vec<String>,
}

impl Item {
    pub fn property(&self, name: &str) -> Option<&Property> {
        self.properties.iter().find(|p| p.name == name)
    }

    /// Display name: "Name, Base" for rares and uniques, otherwise the base.
    pub fn title(&self) -> String {
        match &self.name {
            Some(n) => format!("{n}, {}", self.base_type),
            None => self.base_type.clone(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParseError {
    /// The text is not an item description at all.
    NotAnItem,
    /// The text looks like an item from a non-English game client.
    NonEnglishClient,
    /// Header found but no base type line.
    MissingBaseType,
}

impl std::fmt::Display for ParseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotAnItem => write!(f, "clipboard text is not a Path of Exile item"),
            Self::NonEnglishClient => {
                write!(f, "item text is from a non-English game client; switch the game language to English")
            }
            Self::MissingBaseType => write!(f, "item header has no base type"),
        }
    }
}

impl std::error::Error for ParseError {}

/// Header prefixes used by localized clients. Only used to give a helpful
/// error instead of silently ignoring the copy.
const LOCALIZED_HEADERS: &[&str] = &[
    "Класс предмета:",
    "Редкость:",
    "Classe d'objet:",
    "Gegenstandsklasse:",
    "Classe do Item:",
    "Clase de objeto:",
];

/// Cheap check used by the clipboard watcher before running the full parser.
pub fn looks_like_item(text: &str) -> bool {
    let head = text.trim_start();
    head.starts_with("Item Class:")
        || head.starts_with("Rarity:")
        || LOCALIZED_HEADERS.iter().any(|h| head.starts_with(h))
}

/// Parse item text copied from the game.
pub fn parse(text: &str) -> Result<Item, ParseError> {
    let text = text.replace("\r\n", "\n");
    let head = text.trim_start();
    if LOCALIZED_HEADERS.iter().any(|h| head.starts_with(h)) {
        return Err(ParseError::NonEnglishClient);
    }
    if !looks_like_item(head) {
        return Err(ParseError::NotAnItem);
    }

    let sections: Vec<Vec<&str>> = head
        .split(SEPARATOR)
        .map(|s| {
            s.lines()
                .map(str::trim)
                .filter(|l| !l.is_empty())
                .collect::<Vec<_>>()
        })
        .filter(|s| !s.is_empty())
        .collect();

    let (header, rest) = sections.split_first().ok_or(ParseError::NotAnItem)?;

    let mut item_class = None;
    let mut rarity = Rarity::Other;
    let mut names = Vec::new();
    for line in header {
        if let Some(v) = line.strip_prefix("Item Class:") {
            item_class = Some(v.trim().to_string());
        } else if let Some(v) = line.strip_prefix("Rarity:") {
            rarity = Rarity::parse(v);
        } else {
            names.push(line.to_string());
        }
    }
    let (name, base_type) = match names.len() {
        0 => return Err(ParseError::MissingBaseType),
        1 => (None, names.remove(0)),
        _ => {
            let base = names.pop().unwrap_or_default();
            (Some(names.join(" ")), base)
        }
    };

    let mut item = Item {
        item_class,
        rarity,
        name,
        base_type,
        properties: Vec::new(),
        requirements: Requirements::default(),
        item_level: None,
        sockets: None,
        mods: Vec::new(),
        corrupted: false,
        unidentified: false,
        mirrored: false,
        other: Vec::new(),
    };

    // Flags and notes (Corrupted, Note: ~price) can follow unique flavour
    // text, so "last" means the last section that carries content.
    let last_index = rest.iter().rposition(|s| !is_flag_or_note(s)).unwrap_or(0);
    for (i, section) in rest.iter().enumerate() {
        parse_section(&mut item, section, i == 0, i == last_index);
    }
    Ok(item)
}

fn parse_section(item: &mut Item, section: &[&str], first: bool, last: bool) {
    // Single-line flags.
    if section.len() == 1 {
        match section[0] {
            "Corrupted" => return item.corrupted = true,
            "Unidentified" => return item.unidentified = true,
            "Mirrored" => return item.mirrored = true,
            _ => {}
        }
    }

    if section[0].starts_with("Requirements:") || section[0].starts_with("Requires:") {
        return parse_requirements(&mut item.requirements, section);
    }
    if section.iter().all(|l| l.starts_with("Item Level:")) {
        item.item_level = section[0]["Item Level:".len()..].trim().parse().ok();
        return;
    }
    if let Some(v) = section[0].strip_prefix("Sockets:") {
        item.sockets = Some(v.trim().to_string());
        return;
    }
    if section.iter().all(|l| l.starts_with("Note:")) {
        item.other.extend(section.iter().map(|l| l.to_string()));
        return;
    }
    if first && is_property_block(section) {
        item.properties
            .extend(section.iter().filter_map(|l| parse_property(l)));
        return;
    }

    // Unique flavour text and usage hints contain no numbers and come last.
    let has_numbers = section
        .iter()
        .any(|l| l.chars().any(|c| c.is_ascii_digit()));
    if last && !has_numbers && !item.mods.is_empty() {
        item.other.extend(section.iter().map(|l| l.to_string()));
        return;
    }

    let mut pending_affix: Option<AffixInfo> = None;
    for line in section {
        if let Some(info) = AffixInfo::parse(line) {
            pending_affix = Some(info);
            continue;
        }
        let mut m = Modifier::parse(line);
        m.affix = pending_affix.clone();
        item.mods.push(m);
    }
}

fn is_flag_or_note(section: &[&str]) -> bool {
    matches!(section, ["Corrupted" | "Unidentified" | "Mirrored"])
        || section.iter().all(|l| l.starts_with("Note:"))
}

fn is_key_value(line: &str) -> bool {
    line.split_once(": ").is_some_and(|(key, _)| {
        !key.is_empty()
            && key
                .chars()
                .all(|c| c.is_ascii_alphabetic() || c == ' ' || c == '\'')
    })
}

/// The block right after the header: `Key: Value` lines, optionally led by a
/// line without numbers such as "Quarterstaff" or a gem's tag list
/// "Spell, Projectile, AoE, Fire".
fn is_property_block(section: &[&str]) -> bool {
    let tail = match section.split_first() {
        Some((h, t)) if !is_key_value(h) && !h.chars().any(|c| c.is_ascii_digit()) => t,
        _ => section,
    };
    !tail.is_empty() && tail.iter().all(|l| is_key_value(l))
}

fn parse_property(line: &str) -> Option<Property> {
    let (name, value) = line.split_once(": ")?;
    let augmented = value.contains("(augmented)");
    let value = value.replace("(augmented)", "").trim().to_string();
    Some(Property {
        name: name.to_string(),
        value,
        augmented,
    })
}

fn parse_requirements(req: &mut Requirements, section: &[&str]) {
    // PoE1 style: "Requirements:" then "Level: 65", "Str: 86"...
    // PoE2 style: "Requires: Level 65, 86 Str, 86 Dex".
    let joined = section.join(", ");
    let body = joined
        .trim_start_matches("Requirements:")
        .trim_start_matches("Requires:");
    for part in body.split(',') {
        let part = part
            .replace(':', " ")
            .replace("(augmented)", "")
            .replace("(unmet)", "");
        let words: Vec<&str> = part.split_whitespace().collect();
        let mut num = None;
        let mut key = None;
        for w in &words {
            match w.parse::<u32>() {
                Ok(n) => num = Some(n),
                Err(_) => key = Some(*w),
            }
        }
        let (Some(n), Some(k)) = (num, key) else {
            continue;
        };
        match k {
            "Level" => req.level = Some(n),
            "Str" | "Strength" => req.str = Some(n),
            "Dex" | "Dexterity" => req.dex = Some(n),
            "Int" | "Intelligence" => req.int = Some(n),
            _ => {}
        }
    }
}
