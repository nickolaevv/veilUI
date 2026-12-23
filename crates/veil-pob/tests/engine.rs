//! Runs a real Path of Building 2. Set `VEIL_POB_DIR` to its folder.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use veil_pob::{Comparison, PobEngine, SlotResult, Unsupported};

const BUILD: &str = include_str!("fixtures/monk.xml");

const RING: &str = "Item Class: Rings
Rarity: Rare
Gale Loop
Sapphire Ring
--------
Requires: Level 40
--------
Item Level: 75
--------
+24% to Cold Resistance (implicit)
--------
+52 to maximum Life
+12% to all Elemental Resistances
+31% to Fire Resistance
Adds 5 to 9 Cold damage to Attacks
";

const NEW_RING: &str = "Item Class: Rings
Rarity: Rare
Dread Knot
Ruby Ring
--------
Requires: Level 90
--------
Item Level: 85
--------
+30% to Fire Resistance (implicit)
--------
+200 to maximum Life
+40% to Cold Resistance
+40% to Lightning Resistance
Frobnicates the wibble
";

/// The ring the fixture wears in Ring 1.
const OWN_RING: &str = "Item Class: Rings
Rarity: Rare
Gale Loop
Sapphire Ring
--------
Requires: Level 12
--------
Item Level: 75
--------
+24% to Cold Resistance (implicit)
--------
+30 to maximum Life
";

const MINION_RING: &str = "Item Class: Rings
Rarity: Rare
Grave Knot
Sapphire Ring
--------
Item Level: 75
--------
Minions deal 80% increased Damage
";

/// The fixture with a minion skill as the main one.
fn minion_build() -> String {
    let gem = BUILD
        .lines()
        .find(|l| l.contains("nameSpec=\"Falling Thunder\""))
        .unwrap();
    BUILD.replace(
        gem,
        r#"<Gem count="1" enabled="true" enableGlobal1="true" enableGlobal2="true" gemId="Metadata/Items/Gems/SkillGemSkeletalSniper" level="10" quality="0" nameSpec="Skeletal Sniper" skillId="SummonSkeletalSnipersPlayer" variantId="SkeletalSniper"/>"#,
    )
}

const POISON_RING: &str = "Item Class: Rings
Rarity: Rare
Venom Knot
Sapphire Ring
--------
Item Level: 75
--------
80% increased Magnitude of Poison you inflict
";

/// The fixture with a dagger and a skill that PoB rates per use.
fn poison_build() -> String {
    let gem = BUILD
        .lines()
        .find(|l| l.contains("nameSpec=\"Falling Thunder\""))
        .unwrap();
    BUILD
        .replace(
            gem,
            r#"<Gem count="1" enabled="true" enableGlobal1="true" enableGlobal2="true" gemId="Metadata/Items/Gems/SkillGemViperStrike" level="10" quality="0" nameSpec="Viper Strike"/>"#,
        )
        .replace("Wrapped Quarterstaff", "Honed Dagger")
}

const STAFF: &str = "Item Class: Quarterstaves
Rarity: Rare
Doom Spire
Wrapped Quarterstaff
--------
Quality: +20% (augmented)
Physical Damage: 40-60 (augmented)
Critical Hit Chance: 10.00%
Attacks per Second: 1.40
--------
Requires: Level 11
--------
Item Level: 40
--------
{ Prefix Modifier \"Heavy\" (Tier: 7) — Damage, Physical }
90(80-99)% increased Physical Damage
{ Suffix Modifier \"of Skill\" (Tier: 5) }
12(10-13)% increased Attack Speed
";

const FLASK: &str = "Item Class: Life Flasks
Rarity: Normal
Lesser Life Flask
--------
Recovers 50 Life over 3 Seconds
";

const CURRENCY: &str = "Item Class: Stackable Currency
Rarity: Currency
Exalted Orb
--------
Stack Size: 1/20
";

fn pob_dir() -> Option<PathBuf> {
    let Some(dir) = std::env::var_os("VEIL_POB_DIR") else {
        eprintln!("skipped: VEIL_POB_DIR is not set");
        return None;
    };
    let dir = veil_pob::resolve_dir(Path::new(&dir)).expect("VEIL_POB_DIR is not a PoB2 folder");
    Some(std::path::absolute(dir).unwrap())
}

fn snapshot(dir: &Path) -> BTreeMap<PathBuf, (u64, SystemTime)> {
    let mut files = BTreeMap::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(dir).unwrap() {
            let entry = entry.unwrap();
            let meta = entry.metadata().unwrap();
            if meta.is_dir() {
                stack.push(entry.path());
            } else {
                files.insert(entry.path(), (meta.len(), meta.modified().unwrap()));
            }
        }
    }
    files
}

fn diff(slot: &SlotResult, key: &str) -> f64 {
    slot.stats
        .iter()
        .find(|s| s.key == key)
        .map_or(0.0, |s| s.diff)
}

fn slot<'a>(comparison: &'a Comparison, name: &str) -> &'a SlotResult {
    comparison.slots.iter().find(|s| s.slot == name).unwrap()
}

// One test: the engine takes seconds to boot and owns the working directory.
#[test]
fn compares_items_against_a_build() {
    let Some(dir) = pob_dir() else { return };
    let before = snapshot(&dir);
    let mut engine = PobEngine::new(&dir).unwrap();
    assert!(!engine.version().is_empty());

    let error = engine.compare(RING).unwrap_err();
    assert!(error.contains("не загружен"), "{error}");

    engine.load_build("Monk", BUILD).unwrap();

    let ring = engine.compare(RING).unwrap();
    assert_eq!(ring.unsupported, None);
    assert_eq!(ring.item_name, "Gale Loop, Sapphire Ring");
    assert_eq!(ring.character_level, 60);
    assert_eq!(ring.level_required, Some(40));
    assert!(!ring.no_main_skill);
    let names: Vec<&str> = ring.slots.iter().map(|s| s.slot.as_str()).collect();
    assert_eq!(names.len(), 2, "{names:?}");
    let other = slot(&ring, "Ring 2");
    assert!(diff(other, "Life") > 0.0 && diff(other, "TotalEHP") > 0.0);
    assert!(diff(other, "FireResist") > 0.0 && diff(other, "ColdResist") > 0.0);
    assert!(other.ehp_percent.unwrap() > 0.0);
    assert!(other.damage_percent.unwrap() > 0.0);
    assert!(other.replaced.as_deref().unwrap().contains("Old Loop"));
    assert!(other.unmet.iter().all(|u| u.what != "Level"));

    let strong = engine.compare(NEW_RING).unwrap();
    assert_eq!(strong.unparsed, ["Frobnicates the wibble"]);
    assert_eq!(strong.level_required, Some(90));
    assert!(strong.slots[0].unmet.iter().any(|u| u.what == "Level"));

    let own = engine.compare(OWN_RING).unwrap();
    assert!(own.slots[0].already_equipped);
    assert_eq!(own.slots[0].slot, "Ring 1");

    let staff = engine.compare(STAFF).unwrap();
    let weapon = slot(&staff, "Weapon 1");
    assert!(weapon.damage_percent.unwrap().abs() > 0.5);
    let key = weapon.damage_key.as_deref().unwrap();
    assert!(diff(weapon, key) != 0.0);

    let flask = engine.compare(FLASK).unwrap();
    assert_eq!(flask.unsupported, Some(Unsupported::FlaskOrCharm));
    let currency = engine.compare(CURRENCY).unwrap();
    assert_eq!(currency.unsupported, Some(Unsupported::UnknownBase));

    for broken in ["<PathOfBuilding2><Build", "not xml", "<Other/>"] {
        assert!(engine.load_build("Broken", broken).is_err(), "{broken}");
        assert!(engine.compare(RING).is_err(), "{broken}");
    }
    engine.load_build("Monk", BUILD).unwrap();
    assert_eq!(engine.compare(RING).unwrap(), ring);

    engine.load_build("Minions", &minion_build()).unwrap();
    let minion = engine.compare(MINION_RING).unwrap();
    assert!(!minion.no_main_skill);
    let best = &minion.slots[0];
    assert!(best.damage_key.as_deref().unwrap().starts_with("Minion."));
    assert!(best.damage_percent.unwrap() > 0.0);

    engine.load_build("Poison", &poison_build()).unwrap();
    let poison = engine.compare(POISON_RING).unwrap();
    let best = &poison.slots[0];
    assert_eq!(best.damage_key.as_deref(), Some("CombinedAvg"));
    assert!(best.damage_percent.unwrap() > 10.0);

    assert!(before == snapshot(&dir), "PoB files were changed");
}
