use veil_item::{parse, AffixKind, ModKind, ParseError, Rarity};

fn fixture(name: &str) -> String {
    std::fs::read_to_string(format!(
        "{}/tests/fixtures/{name}",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap()
}

#[test]
fn rare_body_armour() {
    let item = parse(&fixture("rare_body.txt")).unwrap();
    assert_eq!(item.item_class.as_deref(), Some("Body Armours"));
    assert_eq!(item.rarity, Rarity::Rare);
    assert_eq!(item.title(), "Doom Shell, Chain Mail");
    assert_eq!(item.property("Armour").unwrap().number(), Some(423.0));
    assert!(item.property("Armour").unwrap().augmented);
    assert_eq!(item.requirements.level, Some(54));
    assert_eq!(item.requirements.str, Some(46));
    assert_eq!(item.requirements.dex, Some(46));
    assert_eq!(item.requirements.int, None);
    assert_eq!(item.item_level, Some(79));
    assert_eq!(item.sockets.as_deref(), Some("S S"));
    assert!(item.corrupted);
    assert_eq!(item.mods.len(), 5);
    assert_eq!(item.mods[0].kind, ModKind::Rune);
    assert_eq!(item.mods[1].template, "+# to maximum Life");
    assert_eq!(item.mods[1].values, vec![92.0]);
}

#[test]
fn advanced_copy_has_affix_info() {
    let item = parse(&fixture("rare_advanced.txt")).unwrap();
    assert_eq!(item.mods.len(), 4);
    let implicit = &item.mods[0];
    assert_eq!(implicit.kind, ModKind::Implicit);
    assert_eq!(implicit.values, vec![24.0]);
    let life = &item.mods[1];
    assert_eq!(life.text, "+52 to maximum Life");
    let affix = life.affix.as_ref().unwrap();
    assert_eq!(affix.kind, AffixKind::Prefix);
    assert_eq!(affix.tier, Some(7));
    assert_eq!(
        item.mods[3].affix.as_ref().unwrap().name.as_deref(),
        Some("of Skill")
    );
}

#[test]
fn unique_weapon_keeps_flavour_separate() {
    let item = parse(&fixture("unique_weapon.txt")).unwrap();
    assert_eq!(item.rarity, Rarity::Unique);
    assert_eq!(item.name.as_deref(), Some("The Blood Thorn"));
    assert_eq!(item.property("Physical Damage").unwrap().value, "15-28");
    assert_eq!(
        item.property("Attacks per Second").unwrap().number(),
        Some(1.4)
    );
    assert_eq!(item.mods.len(), 2);
    assert_eq!(item.other.len(), 2);
}

#[test]
fn currency_parses() {
    let item = parse(&fixture("currency.txt")).unwrap();
    assert_eq!(item.rarity, Rarity::Currency);
    assert_eq!(item.base_type, "Exalted Orb");
    assert!(item.name.is_none());
}

#[test]
fn crlf_line_endings() {
    let item = parse(&fixture("rare_body.txt").replace('\n', "\r\n")).unwrap();
    assert_eq!(item.mods.len(), 5);
}

#[test]
fn rejects_non_items() {
    assert_eq!(parse("hello world"), Err(ParseError::NotAnItem));
    assert_eq!(
        parse(&fixture("russian.txt")),
        Err(ParseError::NonEnglishClient)
    );
}

#[test]
fn flavour_before_corrupted_and_note() {
    let text =
        fixture("unique_weapon.txt") + "--------\nCorrupted\n--------\nNote: ~price 1 exalted\n";
    let item = parse(&text).unwrap();
    assert!(item.corrupted);
    assert_eq!(item.mods.len(), 2);
    assert_eq!(item.other.len(), 3);
}

#[test]
fn gem_tag_line_keeps_properties() {
    let text = "Item Class: Skill Gems\nRarity: Gem\nFireball\n--------\nSpell, Projectile, AoE, Fire\nLevel: 1\nMana Cost: 12\nCast Time: 1.20 sec\n--------\nLaunches a fiery sphere.\n";
    let item = parse(text).unwrap();
    assert_eq!(item.property("Level").unwrap().number(), Some(1.0));
    assert_eq!(item.property("Mana Cost").unwrap().number(), Some(12.0));
    assert!(item.mods.iter().all(|m| !m.text.starts_with("Level")));
}
