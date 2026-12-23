//! Turns PoB numbers into what the panel shows.

use veil_eval::{Evaluation, StatLine};

use crate::protocol::{Comparison, SlotResult, StatChange, Unmet, Unsupported};

/// Smaller relative changes do not affect the verdict.
const THRESHOLD: f64 = 0.5;
const MAX_ROWS: usize = 10;
const ROWS: &[&str] = &[
    "TotalEHP",
    "Life",
    "EnergyShield",
    "Mana",
    "Spirit",
    "Evasion",
    "Armour",
    "FireResist",
    "ColdResist",
    "LightningResist",
    "ChaosResist",
    "Str",
    "Dex",
    "Int",
    "EffectiveMovementSpeedMod",
];

/// `quick` is the build-agnostic summary, kept for items PoB cannot compare.
pub fn evaluation(comparison: &Comparison, quick: Evaluation) -> Evaluation {
    let reason = match comparison.unsupported {
        Some(Unsupported::UnknownBase) => Some("Path of Building не знает такую базу предмета"),
        Some(Unsupported::FlaskOrCharm) => Some("Фласки и чармы пока не сравниваются"),
        None if comparison.slots.is_empty() => Some("В билде нет подходящего слота"),
        None => None,
    };
    if let Some(reason) = reason {
        let mut eval = quick;
        eval.notes.push(reason.to_string());
        return eval;
    }

    let best = &comparison.slots[0];
    let mut eval = Evaluation {
        verdict: Some(verdict(best)),
        stats: rows(best),
        ..Default::default()
    };
    if !best.unmet.is_empty() {
        eval.warnings.push(unmet_line(&best.unmet));
    }
    if !best.already_equipped {
        eval.notes.push(match &best.replaced {
            Some(name) => format!("Заменяет: {name} ({})", best.slot),
            None => format!("В пустой слот: {}", best.slot),
        });
    }
    if let Some(second) = comparison.slots.get(1) {
        let replaced = second.replaced.as_deref().unwrap_or("пустой слот");
        eval.notes
            .push(format!("{} ({replaced}): {}", second.slot, verdict(second)));
    }
    if comparison.no_main_skill {
        eval.notes
            .push("В PoB не выбран основной навык, урон не посчитан".to_string());
    }
    if !comparison.unparsed.is_empty() {
        eval.notes.push(format!(
            "PoB не понял и не учёл: {}",
            comparison.unparsed.join("; ")
        ));
    }
    eval
}

fn verdict(slot: &SlotResult) -> String {
    if slot.already_equipped {
        return "Уже надето".to_string();
    }
    let changes = [slot.damage_percent, slot.ehp_percent].map(|p| p.unwrap_or(0.0));
    let up = changes.iter().any(|&p| p > THRESHOLD);
    let down = changes.iter().any(|&p| p < -THRESHOLD);
    let word = match (up, down) {
        (true, false) => "Лучше",
        (false, true) => "Хуже",
        (true, true) => "Размен",
        (false, false) => "Без изменений",
    };
    let details: Vec<String> = [
        ("урон", slot.damage_percent),
        ("живучесть", slot.ehp_percent),
    ]
    .into_iter()
    .filter_map(|(label, percent)| Some(format!("{label} {}", signed(percent?))))
    .collect();
    if details.is_empty() {
        word.to_string()
    } else {
        format!("{word}: {}", details.join(" · "))
    }
}

fn signed(percent: f64) -> String {
    let rounded = (percent * 10.0).round() / 10.0;
    let sign = if rounded < 0.0 { "−" } else { "+" };
    format!("{sign}{:.1}%", rounded.abs())
}

fn rows(slot: &SlotResult) -> Vec<StatLine> {
    let find = |key: &str| slot.stats.iter().find(|s| s.key == key);
    let damage = slot.damage_key.as_deref().and_then(find);
    damage
        .into_iter()
        .chain(ROWS.iter().filter_map(|key| find(key)))
        .take(MAX_ROWS)
        .map(row)
        .collect()
}

fn row(stat: &StatChange) -> StatLine {
    StatLine {
        label: stat.label.clone(),
        value: stat.diff,
        percent: stat.unit_percent,
        change: stat.percent,
        good: Some((stat.diff < 0.0) == stat.lower_is_better),
    }
}

fn unmet_line(unmet: &[Unmet]) -> String {
    let parts: Vec<String> = unmet
        .iter()
        .map(|u| {
            let what = match u.what.as_str() {
                "Level" => "уровень",
                other => other,
            };
            format!("{what} {:.0} (есть {:.0})", u.required, u.have)
        })
        .collect();
    format!("Не выполнены требования: {}", parts.join(", "))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slot(damage: Option<f64>, ehp: Option<f64>) -> SlotResult {
        SlotResult {
            slot: "Ring 1".into(),
            replaced: Some("Old".into()),
            damage_percent: damage,
            ehp_percent: ehp,
            ..Default::default()
        }
    }

    fn stat(key: &str, diff: f64) -> StatChange {
        StatChange {
            key: key.into(),
            label: key.into(),
            diff,
            ..Default::default()
        }
    }

    fn of(slots: Vec<SlotResult>) -> Comparison {
        Comparison {
            slots,
            ..Default::default()
        }
    }

    #[test]
    fn verdicts() {
        for (damage, ehp, expected) in [
            (
                Some(12.34),
                Some(0.0),
                "Лучше: урон +12.3% · живучесть +0.0%",
            ),
            (Some(0.2), Some(-4.0), "Хуже: урон +0.2% · живучесть −4.0%"),
            (
                Some(12.3),
                Some(-4.0),
                "Размен: урон +12.3% · живучесть −4.0%",
            ),
            (None, Some(0.4), "Без изменений: живучесть +0.4%"),
            (None, None, "Без изменений"),
        ] {
            assert_eq!(verdict(&slot(damage, ehp)), expected);
        }
        let equipped = SlotResult {
            already_equipped: true,
            ..slot(Some(0.0), Some(0.0))
        };
        assert_eq!(verdict(&equipped), "Уже надето");
    }

    #[test]
    fn damage_row_first_and_at_most_ten_rows() {
        let mut best = slot(Some(5.0), Some(1.0));
        best.damage_key = Some("TotalDPS".into());
        best.stats = ROWS.iter().map(|k| stat(k, 1.0)).collect();
        best.stats.push(stat("TotalDPS", 3.0));
        best.stats.push(stat("Unlisted", 3.0));
        let eval = evaluation(&of(vec![best]), Evaluation::default());
        assert_eq!(eval.stats.len(), MAX_ROWS);
        assert_eq!(eval.stats[0].label, "TotalDPS");
        assert_eq!(eval.stats[1].label, "TotalEHP");
    }

    #[test]
    fn lower_is_better_is_good_when_negative() {
        let mut cost = stat("x", -3.0);
        cost.lower_is_better = true;
        assert_eq!(row(&cost).good, Some(true));
        assert_eq!(row(&stat("x", -3.0)).good, Some(false));
    }

    #[test]
    fn notes_and_warnings() {
        let mut best = slot(Some(5.0), None);
        best.unmet = vec![Unmet {
            what: "Level".into(),
            required: 65.0,
            have: 60.0,
        }];
        let second = SlotResult {
            slot: "Ring 2".into(),
            replaced: None,
            ..slot(Some(-5.0), None)
        };
        let comparison = Comparison {
            unparsed: vec!["Strange mod".into()],
            no_main_skill: true,
            ..of(vec![best, second])
        };
        let eval = evaluation(&comparison, Evaluation::default());
        assert_eq!(
            eval.warnings,
            ["Не выполнены требования: уровень 65 (есть 60)"]
        );
        assert_eq!(
            eval.notes,
            [
                "Заменяет: Old (Ring 1)",
                "Ring 2 (пустой слот): Хуже: урон −5.0%",
                "В PoB не выбран основной навык, урон не посчитан",
                "PoB не понял и не учёл: Strange mod",
            ]
        );
    }

    #[test]
    fn unsupported_keeps_quick_summary() {
        let quick = Evaluation {
            notes: vec!["quick".into()],
            ..Default::default()
        };
        let comparison = Comparison {
            unsupported: Some(Unsupported::FlaskOrCharm),
            ..Default::default()
        };
        let eval = evaluation(&comparison, quick);
        assert_eq!(eval.verdict, None);
        assert_eq!(eval.notes.len(), 2);
    }
}
