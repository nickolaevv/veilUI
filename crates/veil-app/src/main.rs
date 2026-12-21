//! VeilUI: a Path of Exile 2 overlay that evaluates items for your build.
//!
//! Usage:
//!   veilui            normal mode, reacts to Ctrl+C in the game window
//!   veilui --any-window   also react to item text copied in other windows
//!   veilui --demo     show a sample item right away (no game needed)

mod clipboard;
mod fonts;
mod overlay;
mod platform;

use eframe::egui;

/// Native window title; `platform::fix_layered_window` finds our window by it.
pub const WINDOW_TITLE: &str = "VeilUI";

const DEMO_ITEM: &str = "Item Class: Rings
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
7% increased Attack Speed
";

fn main() -> eframe::Result {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |flag: &str| args.iter().any(|a| a == flag);
    let config = overlay::Config {
        require_game_focus: !has("--any-window") && !has("--demo"),
        demo_item: has("--demo").then(|| DEMO_ITEM.to_string()),
    };

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(WINDOW_TITLE)
            .with_inner_size(overlay::WINDOW_SIZE)
            .with_position(overlay::PARKED_POS)
            .with_decorations(false)
            .with_transparent(true)
            .with_always_on_top()
            // Clicks go straight to the game: the overlay can never steal input.
            .with_mouse_passthrough(true)
            .with_resizable(false)
            .with_taskbar(false)
            .with_active(false),
        ..Default::default()
    };

    println!(
        "VeilUI {} started. Hover an item in game and press Ctrl+C.",
        env!("CARGO_PKG_VERSION")
    );
    println!("Close this console window to quit.");

    eframe::run_native(
        "VeilUI",
        options,
        Box::new(move |cc| Ok(Box::new(overlay::Overlay::new(cc, config)))),
    )
}
