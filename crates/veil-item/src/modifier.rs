/// Where a modifier comes from, taken from the suffix the game appends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModKind {
    Explicit,
    Implicit,
    Rune,
    Enchant,
    Crafted,
    Fractured,
    Desecrated,
}

const KIND_SUFFIXES: &[(&str, ModKind)] = &[
    ("(implicit)", ModKind::Implicit),
    ("(rune)", ModKind::Rune),
    ("(enchant)", ModKind::Enchant),
    ("(crafted)", ModKind::Crafted),
    ("(fractured)", ModKind::Fractured),
    ("(desecrated)", ModKind::Desecrated),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AffixKind {
    Prefix,
    Suffix,
    Implicit,
    Unique,
    Other,
}

/// Affix header from the advanced copy (`Ctrl+Alt+C`), e.g.
/// `{ Prefix Modifier "Hale" (Tier: 7) — Life }`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AffixInfo {
    pub kind: AffixKind,
    pub name: Option<String>,
    pub tier: Option<u32>,
}

impl AffixInfo {
    pub(crate) fn parse(line: &str) -> Option<Self> {
        let inner = line.strip_prefix('{')?.strip_suffix('}')?.trim();
        let kind = if inner.starts_with("Prefix") {
            AffixKind::Prefix
        } else if inner.starts_with("Suffix") {
            AffixKind::Suffix
        } else if inner.starts_with("Implicit") {
            AffixKind::Implicit
        } else if inner.starts_with("Unique") {
            AffixKind::Unique
        } else {
            AffixKind::Other
        };
        let name = inner
            .split('"')
            .nth(1)
            .map(str::to_string)
            .filter(|s| !s.is_empty());
        let tier = inner
            .split("Tier:")
            .nth(1)
            .and_then(|s| s.trim_start().split(|c: char| !c.is_ascii_digit()).next())
            .and_then(|s| s.parse().ok());
        Some(Self { kind, name, tier })
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Modifier {
    /// Line as shown in game, without the kind suffix and roll ranges.
    pub text: String,
    /// Text with every number replaced by `#`, e.g. `+# to maximum Life`.
    /// This matches the stat text used by the trade site and Path of Building.
    pub template: String,
    pub values: Vec<f64>,
    pub kind: ModKind,
    pub affix: Option<AffixInfo>,
}

impl Modifier {
    pub fn parse(line: &str) -> Self {
        let mut text = line.trim().to_string();
        let mut kind = ModKind::Explicit;
        for (suffix, k) in KIND_SUFFIXES {
            if let Some(stripped) = text.strip_suffix(suffix) {
                text = stripped.trim_end().to_string();
                kind = *k;
                break;
            }
        }
        let text = strip_roll_ranges(&text);
        let template = templatize(&text);
        let values = numbers(&text);
        Self {
            text,
            template,
            values,
            kind,
            affix: None,
        }
    }
}

/// Advanced copy shows rolls as `+92(80-99) to maximum Life`; drop the range.
fn strip_roll_ranges(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        if c == '(' {
            if let Some(end) = s[i..].find(')') {
                let inner = &s[i + 1..i + end];
                let is_range = !inner.is_empty()
                    && inner
                        .chars()
                        .all(|c| c.is_ascii_digit() || matches!(c, '-' | '.' | '+' | '—' | '–'));
                if is_range {
                    while let Some(&(j, _)) = chars.peek() {
                        if j > i + end {
                            break;
                        }
                        chars.next();
                    }
                    continue;
                }
            }
        }
        out.push(c);
    }
    out
}

fn templatize(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_number = false;
    for c in s.chars() {
        if c.is_ascii_digit() || (in_number && c == '.') {
            if !in_number {
                out.push('#');
                in_number = true;
            }
        } else {
            in_number = false;
            out.push(c);
        }
    }
    out
}

/// All numbers in a string, ignoring signs ("+20%" -> 20, "10-20" -> 10, 20).
pub(crate) fn numbers(s: &str) -> Vec<f64> {
    let mut out = Vec::new();
    let mut cur = String::new();
    for c in s.chars().chain(std::iter::once(' ')) {
        if c.is_ascii_digit() || (c == '.' && !cur.is_empty()) {
            cur.push(c);
        } else if !cur.is_empty() {
            if let Ok(v) = cur.trim_end_matches('.').parse() {
                out.push(v);
            }
            cur.clear();
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn template_and_values() {
        let m = Modifier::parse("Adds 10 to 21.5 Physical Damage to Attacks");
        assert_eq!(m.template, "Adds # to # Physical Damage to Attacks");
        assert_eq!(m.values, vec![10.0, 21.5]);
    }

    #[test]
    fn kind_suffix() {
        let m = Modifier::parse("+15 to maximum Life (implicit)");
        assert_eq!(m.kind, ModKind::Implicit);
        assert_eq!(m.template, "+# to maximum Life");
    }

    #[test]
    fn roll_ranges_removed() {
        let m = Modifier::parse("+92(80-99) to maximum Life");
        assert_eq!(m.text, "+92 to maximum Life");
        assert_eq!(m.values, vec![92.0]);
    }

    #[test]
    fn affix_header() {
        let a = AffixInfo::parse("{ Prefix Modifier \"Hale\" (Tier: 7) — Life }").unwrap();
        assert_eq!(a.kind, AffixKind::Prefix);
        assert_eq!(a.name.as_deref(), Some("Hale"));
        assert_eq!(a.tier, Some(7));
    }
}
