use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, RichText};
use veil_eval::{Evaluation, Evaluator, QuickEvaluator};
use veil_item::{Item, Rarity};

use crate::clipboard::{self, ClipEvent};
use crate::platform;

/// Size of the (transparent, click-through) window. The visible panel is
/// drawn in its top-left corner and sized to its content.
pub const WINDOW_SIZE: [f32; 2] = [340.0, 360.0];
/// How long the panel stays visible after a copy.
const SHOW_FOR: Duration = Duration::from_secs(8);
/// Gap between the cursor and the panel, in points.
const CURSOR_GAP: f32 = 24.0;

pub struct Config {
    pub require_game_focus: bool,
    pub demo_item: Option<String>,
}

enum Content {
    Item { item: Box<Item>, eval: Evaluation },
    Error(String),
}

struct Shown {
    content: Content,
    since: Instant,
}

pub struct Overlay {
    rx: Receiver<ClipEvent>,
    evaluator: Box<dyn Evaluator>,
    shown: Option<Shown>,
    pending_demo: Option<String>,
}

impl Overlay {
    pub fn new(cc: &eframe::CreationContext<'_>, config: Config) -> Self {
        let (tx, rx) = mpsc::channel();
        clipboard::spawn_watcher(tx, cc.egui_ctx.clone(), config.require_game_focus);
        Self {
            rx,
            evaluator: Box::new(QuickEvaluator),
            shown: None,
            pending_demo: config.demo_item,
        }
    }

    fn show_text(&mut self, ctx: &egui::Context, text: &str) {
        let content = match veil_item::parse(text) {
            Ok(item) => {
                let eval = self.evaluator.evaluate(&item);
                Content::Item {
                    item: Box::new(item),
                    eval,
                }
            }
            Err(e) => Content::Error(e.to_string()),
        };
        self.shown = Some(Shown {
            content,
            since: Instant::now(),
        });
        move_near_cursor(ctx);
    }
}

impl eframe::App for Overlay {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0; 4] // fully transparent window background
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();

        if let Some(text) = self.pending_demo.take() {
            self.show_text(&ctx, &text);
        }
        while let Ok(event) = self.rx.try_recv() {
            match event {
                ClipEvent::Item(text) => self.show_text(&ctx, &text),
                ClipEvent::Error(e) => {
                    self.shown = Some(Shown {
                        content: Content::Error(e),
                        since: Instant::now(),
                    });
                }
            }
        }

        let Some(shown) = &self.shown else { return };
        let elapsed = shown.since.elapsed();
        if elapsed >= SHOW_FOR {
            self.shown = None;
            return;
        }
        // Wake up again to hide the panel when its time is up.
        ctx.request_repaint_after(SHOW_FOR - elapsed);

        panel_frame(&shown.content).show(ui, |ui| {
            ui.set_max_width(WINDOW_SIZE[0] - 24.0);
            match &shown.content {
                Content::Item { item, eval } => item_ui(ui, item, eval),
                Content::Error(e) => {
                    ui.label(RichText::new(e).color(Color32::from_rgb(240, 110, 100)));
                }
            }
        });
    }
}

fn panel_frame(content: &Content) -> egui::Frame {
    let border = match content {
        Content::Item { item, .. } => rarity_color(item.rarity),
        Content::Error(_) => Color32::from_rgb(200, 80, 70),
    };
    egui::Frame::new()
        .fill(Color32::from_rgba_unmultiplied(14, 14, 18, 235))
        .stroke(egui::Stroke::new(1.5, border))
        .corner_radius(6.0)
        .inner_margin(10.0)
}

fn item_ui(ui: &mut egui::Ui, item: &Item, eval: &Evaluation) {
    let color = rarity_color(item.rarity);
    if let Some(name) = &item.name {
        ui.label(RichText::new(name).strong().size(16.0).color(color));
    }
    ui.label(RichText::new(&item.base_type).color(color));

    let mut meta = Vec::new();
    if let Some(class) = &item.item_class {
        meta.push(class.clone());
    }
    if let Some(ilvl) = item.item_level {
        meta.push(format!("ilvl {ilvl}"));
    }
    if item.corrupted {
        meta.push("Corrupted".into());
    }
    if !meta.is_empty() {
        ui.label(RichText::new(meta.join(" · ")).small().color(Color32::GRAY));
    }

    if let Some(verdict) = &eval.verdict {
        ui.separator();
        ui.label(RichText::new(verdict).strong().size(15.0));
    }

    if !eval.stats.is_empty() {
        ui.separator();
        egui::Grid::new("stats")
            .num_columns(2)
            .spacing([16.0, 2.0])
            .show(ui, |ui| {
                for s in &eval.stats {
                    let good = s.good.unwrap_or(s.value >= 0.0);
                    let value_color = if good {
                        Color32::from_rgb(120, 220, 120)
                    } else {
                        Color32::from_rgb(240, 110, 100)
                    };
                    ui.label(&s.label);
                    ui.label(
                        RichText::new(s.formatted_value())
                            .color(value_color)
                            .strong(),
                    );
                    ui.end_row();
                }
            });
    }

    for note in &eval.notes {
        ui.label(
            RichText::new(note)
                .small()
                .italics()
                .color(Color32::DARK_GRAY),
        );
    }
}

fn rarity_color(r: Rarity) -> Color32 {
    match r {
        Rarity::Normal => Color32::from_rgb(200, 200, 200),
        Rarity::Magic => Color32::from_rgb(136, 136, 255),
        Rarity::Rare => Color32::from_rgb(255, 255, 119),
        Rarity::Unique => Color32::from_rgb(175, 96, 37),
        Rarity::Currency => Color32::from_rgb(170, 158, 130),
        Rarity::Gem => Color32::from_rgb(27, 162, 155),
        Rarity::Other => Color32::LIGHT_GRAY,
    }
}

/// Move the overlay window next to the mouse cursor, flipping it to the
/// other side when it would leave the screen.
fn move_near_cursor(ctx: &egui::Context) {
    let Some((x, y)) = platform::cursor_position() else {
        return;
    };
    let (ppp, monitor) = ctx.input(|i| {
        let vp = i.viewport();
        (vp.native_pixels_per_point.unwrap_or(1.0), vp.monitor_size)
    });
    let cursor = egui::pos2(x as f32 / ppp, y as f32 / ppp);
    let [w, h] = WINDOW_SIZE;

    let mut pos = cursor + egui::vec2(CURSOR_GAP, CURSOR_GAP);
    if let Some(mon) = monitor {
        if pos.x + w > mon.x {
            pos.x = cursor.x - w - CURSOR_GAP;
        }
        if pos.y + h > mon.y {
            pos.y = (mon.y - h).max(0.0);
        }
    }
    ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(pos));
}
