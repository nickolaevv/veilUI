//! Item evaluation for VeilUI.
//!
//! The goal is a build-specific answer: "this item gives +X% DPS and +Y EHP
//! compared to what you wear". That needs Path of Building (see
//! `docs/ARCHITECTURE.md`). Until it is wired in, [`QuickEvaluator`] gives a
//! build-agnostic summary of the defensive stats on the item, so the overlay
//! is useful from day one.

use veil_item::{Item, ModKind};

/// One row in the overlay, e.g. "Life +92" or "DPS +4.2%".
#[derive(Debug, Clone, PartialEq)]
pub struct StatLine {
    pub label: String,
    pub value: f64,
    /// Formatting hint: shown as `+12%` instead of `+12`.
    pub percent: bool,
    /// For build comparisons: `true` when higher is better for this build.
    pub good: Option<bool>,
}

impl StatLine {
    fn new(label: &str, value: f64, percent: bool) -> Self {
        Self {
            label: label.to_string(),
            value,
            percent,
            good: None,
        }
    }

    pub fn formatted_value(&self) -> String {
        let sign = if self.value >= 0.0 { "+" } else { "" };
        let pct = if self.percent { "%" } else { "" };
        if self.value.fract() == 0.0 {
            format!("{sign}{}{pct}", self.value as i64)
        } else {
            format!("{sign}{:.1}{pct}", self.value)
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Evaluation {
    /// Short verdict, e.g. "Upgrade: +6% DPS". `None` when not computed.
    pub verdict: Option<String>,
    pub stats: Vec<StatLine>,
    /// Hints shown in small text (what is not modelled, errors...).
    pub notes: Vec<String>,
}

pub trait Evaluator: Send {
    fn name(&self) -> &str;
    fn evaluate(&mut self, item: &Item) -> Evaluation;
}

/// Build-agnostic summary of life, energy shield, resistances and attributes.
#[derive(Debug, Default)]
pub struct QuickEvaluator;

#[derive(Default)]
struct Totals {
    life: f64,
    mana: f64,
    es: f64,
    fire: f64,
    cold: f64,
    lightning: f64,
    chaos: f64,
    str: f64,
    dex: f64,
    int: f64,
    move_speed: f64,
}

impl Evaluator for QuickEvaluator {
    fn name(&self) -> &str {
        "quick"
    }

    fn evaluate(&mut self, item: &Item) -> Evaluation {
        let mut t = Totals::default();
        for m in &item.mods {
            if m.kind == ModKind::Enchant {
                continue;
            }
            let Some(&v) = m.values.first() else { continue };
            let tpl = m.template.as_str();
            match tpl {
                "+# to maximum Life" => t.life += v,
                "+# to maximum Mana" => t.mana += v,
                "+# to maximum Energy Shield" => t.es += v,
                "#% increased Movement Speed" => t.move_speed += v,
                _ => {
                    if let Some(rest) = tpl.strip_prefix("+#% to ") {
                        add_resistances(&mut t, rest, v);
                    } else if let Some(rest) = tpl.strip_prefix("+# to ") {
                        add_attributes(&mut t, rest, v);
                    }
                }
            }
        }

        let mut stats = Vec::new();
        let mut push = |label: &str, v: f64, pct: bool| {
            if v != 0.0 {
                stats.push(StatLine::new(label, v, pct));
            }
        };
        push("Life", t.life, false);
        push("Energy Shield", t.es, false);
        push("Mana", t.mana, false);
        push("Fire Res", t.fire, true);
        push("Cold Res", t.cold, true);
        push("Lightning Res", t.lightning, true);
        push("Chaos Res", t.chaos, true);
        push("Total Ele Res", t.fire + t.cold + t.lightning, true);
        push("Strength", t.str, false);
        push("Dexterity", t.dex, false);
        push("Intelligence", t.int, false);
        push("Movement Speed", t.move_speed, true);

        Evaluation {
            verdict: None,
            stats,
            notes: vec!["Build not loaded: showing item stats only".to_string()],
        }
    }
}

fn add_resistances(t: &mut Totals, rest: &str, v: f64) {
    let Some(names) = rest
        .strip_suffix(" Resistances")
        .or_else(|| rest.strip_suffix(" Resistance"))
    else {
        return;
    };
    if names == "all Elemental" {
        t.fire += v;
        t.cold += v;
        t.lightning += v;
        return;
    }
    for name in names.split(" and ") {
        match name {
            "Fire" => t.fire += v,
            "Cold" => t.cold += v,
            "Lightning" => t.lightning += v,
            "Chaos" => t.chaos += v,
            _ => {}
        }
    }
}

fn add_attributes(t: &mut Totals, rest: &str, v: f64) {
    if rest == "all Attributes" {
        t.str += v;
        t.dex += v;
        t.int += v;
        return;
    }
    for name in rest.split(" and ") {
        match name {
            "Strength" => t.str += v,
            "Dexterity" => t.dex += v,
            "Intelligence" => t.int += v,
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RING: &str = "Item Class: Rings
Rarity: Rare
Gale Loop
Sapphire Ring
--------
Item Level: 75
--------
+24% to Cold Resistance (implicit)
--------
+52 to maximum Life
+12% to all Elemental Resistances
+10% to Fire and Lightning Resistances
+8 to Strength and Intelligence
";

    #[test]
    fn sums_defensive_stats() {
        let item = veil_item::parse(RING).unwrap();
        let eval = QuickEvaluator.evaluate(&item);
        let get = |l: &str| eval.stats.iter().find(|s| s.label == l).map(|s| s.value);
        assert_eq!(get("Life"), Some(52.0));
        assert_eq!(get("Cold Res"), Some(36.0));
        assert_eq!(get("Fire Res"), Some(22.0));
        assert_eq!(get("Lightning Res"), Some(22.0));
        assert_eq!(get("Total Ele Res"), Some(80.0));
        assert_eq!(get("Strength"), Some(8.0));
        assert_eq!(get("Dexterity"), None);
    }

    #[test]
    fn formats_values() {
        assert_eq!(StatLine::new("x", 12.0, true).formatted_value(), "+12%");
        assert_eq!(StatLine::new("x", -3.5, false).formatted_value(), "-3.5");
    }
}
