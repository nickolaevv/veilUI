use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, RichText};
use veil_build::BuildInfo;
use veil_eval::{Evaluation, Evaluator, QuickEvaluator};
use veil_item::{Item, Rarity};

use crate::clipboard::{self, ClipEvent};
use crate::config::{self, Settings};
use crate::tray::{Tray, TrayCommand};
use crate::{fonts, platform};

/// Initial window size. After each item the window shrinks to the panel, so
/// nothing but the panel is ever on screen.
pub const WINDOW_SIZE: [f32; 2] = [340.0, 360.0];
/// Where the window waits while there is nothing to show: off every monitor,
/// so an idle VeilUI is invisible even if window transparency is unavailable.
pub const PARKED_POS: [f32; 2] = [-10_000.0, -10_000.0];
const PANEL_MAX_WIDTH: f32 = 320.0;
/// How long the startup / build-changed notice stays on screen.
const NOTICE_FOR: Duration = Duration::from_secs(5);
/// Gap between the cursor and the panel, in points.
const CURSOR_GAP: f32 = 24.0;

enum Content {
    Item {
        item: Box<Item>,
        eval: Evaluation,
    },
    Error(String),
    /// Short notice from VeilUI itself (started, build changed).
    Notice(Vec<String>),
}

struct Shown {
    content: Content,
    since: Instant,
    duration: Duration,
}

pub struct Overlay {
    rx: Receiver<ClipEvent>,
    tray_rx: Receiver<TrayCommand>,
    tray: Option<Tray>,
    settings: Settings,
    build: Option<BuildInfo>,
    evaluator: Box<dyn Evaluator>,
    shown: Option<Shown>,
    pending_demo: Option<String>,
    /// Set when a new item arrived and the window must move to the cursor
    /// once the panel size is known.
    needs_placement: bool,
    parked: bool,
    /// See `platform::fix_layered_window`.
    layered_fixed: bool,
}

impl Overlay {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        mut settings: Settings,
        demo_item: Option<String>,
    ) -> Self {
        config::log(&fonts::install(&cc.egui_ctx));
        let (tx, rx) = mpsc::channel();
        clipboard::spawn_watcher(tx, cc.egui_ctx.clone(), !settings.any_window);
        let (tray_tx, tray_rx) = mpsc::channel();
        let tray = Tray::new(cc.egui_ctx.clone(), tray_tx);
        let build = resolve_build(&mut settings);
        let mut overlay = Self {
            rx,
            tray_rx,
            tray,
            settings,
            build: None,
            evaluator: Box::new(QuickEvaluator),
            shown: None,
            pending_demo: demo_item,
            needs_placement: false,
            parked: true,
            layered_fixed: false,
        };
        overlay.set_build(build, "VeilUI запущен");
        overlay
    }

    fn show_for(&mut self, content: Content, duration: Duration) {
        self.shown = Some(Shown {
            content,
            since: Instant::now(),
            duration,
        });
        self.needs_placement = true;
    }

    fn show(&mut self, content: Content) {
        self.show_for(
            content,
            Duration::from_secs(self.settings.show_seconds.max(1)),
        );
    }

    /// Switch to a build and tell the player which one is in use.
    fn set_build(&mut self, build: Option<BuildInfo>, headline: &str) {
        let line = build_line(build.as_ref());
        config::log(&format!("Build: {line}"));
        if let Some(tray) = &self.tray {
            tray.set_build(&line);
        }
        let mut lines = vec![headline.to_string(), format!("Билд: {line}")];
        lines.push(match (&build, &self.tray) {
            (None, Some(_)) => "Выбери билд PoB в меню иконки в трее".into(),
            _ => "Наведи на предмет в игре и нажми Ctrl+C".into(),
        });
        self.build = build;
        self.show_for(Content::Notice(lines), NOTICE_FOR);
    }

    fn handle_tray(&mut self, ctx: &egui::Context, cmd: TrayCommand) {
        match cmd {
            TrayCommand::Quit => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            TrayCommand::OpenSettingsFolder => {
                if let Some(dir) = config::dir() {
                    platform::open_folder(&dir);
                }
            }
            TrayCommand::PickBuild => {
                let start = self
                    .build
                    .as_ref()
                    .and_then(|b| b.path.parent().map(|p| p.to_path_buf()))
                    .or_else(|| {
                        veil_build::default_build_dirs()
                            .into_iter()
                            .find(|d| d.is_dir())
                    });
                let Some(path) = platform::pick_build_file(start.as_deref()) else {
                    return;
                };
                match veil_build::load(&path) {
                    Ok(build) => {
                        self.settings.build_path = Some(path);
                        self.settings.save();
                        self.set_build(Some(build), "Билд выбран");
                    }
                    Err(e) => self.show(Content::Error(format!("{}: {e}", path.display()))),
                }
            }
        }
    }

    fn show_text(&mut self, text: &str) {
        let content = match veil_item::parse(text) {
            Ok(item) => {
                let mut eval = self.evaluator.evaluate(&item);
                eval.notes
                    .insert(0, format!("Build: {}", build_line(self.build.as_ref())));
                Content::Item {
                    item: Box::new(item),
                    eval,
                }
            }
            Err(e) => Content::Error(e.to_string()),
        };
        self.show(content);
    }
}

impl eframe::App for Overlay {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0; 4] // fully transparent window background
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();

        if !self.layered_fixed {
            self.layered_fixed = platform::fix_layered_window(crate::WINDOW_TITLE);
            if !self.layered_fixed {
                // The native window may not exist yet: try again shortly.
                ctx.request_repaint_after(Duration::from_millis(50));
            }
        }

        while let Ok(cmd) = self.tray_rx.try_recv() {
            self.handle_tray(&ctx, cmd);
        }
        if let Some(text) = self.pending_demo.take() {
            self.show_text(&text);
        }
        while let Ok(event) = self.rx.try_recv() {
            match event {
                ClipEvent::Item(text) => self.show_text(&text),
                ClipEvent::Error(e) => self.show(Content::Error(e)),
            }
        }

        if self
            .shown
            .as_ref()
            .is_some_and(|s| s.since.elapsed() >= s.duration)
        {
            self.shown = None;
        }
        let Some(shown) = &self.shown else {
            if !self.parked {
                ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(PARKED_POS.into()));
                self.parked = true;
            }
            return;
        };
        // Wake up again to hide the panel when its time is up.
        ctx.request_repaint_after(shown.duration.saturating_sub(shown.since.elapsed()));

        let panel = panel_frame(&shown.content).show(ui, |ui| {
            ui.set_max_width(PANEL_MAX_WIDTH);
            match &shown.content {
                Content::Item { item, eval } => item_ui(ui, item, eval),
                Content::Error(e) => {
                    ui.label(RichText::new(e).color(Color32::from_rgb(240, 110, 100)));
                }
                Content::Notice(lines) => notice_ui(ui, lines),
            }
        });

        // Shrink the window to the panel (+1 point for the border).
        let size = panel.response.rect.max.to_vec2() + egui::vec2(1.0, 1.0);
        if (ctx.content_rect().size() - size).length() > 1.0 {
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(size));
        }
        if std::mem::take(&mut self.needs_placement) {
            move_near_cursor(&ctx, size);
            self.parked = false;
        }
    }
}

fn panel_frame(content: &Content) -> egui::Frame {
    let border = match content {
        Content::Item { item, .. } => rarity_color(item.rarity),
        Content::Error(_) => Color32::from_rgb(200, 80, 70),
        Content::Notice(_) => Color32::from_rgb(150, 110, 255),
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
        ui.label(
            RichText::new(name)
                .family(fonts::heading())
                .size(18.0)
                .color(color),
        );
    }
    ui.label(
        RichText::new(&item.base_type)
            .family(fonts::heading())
            .size(16.0)
            .color(color),
    );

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

fn notice_ui(ui: &mut egui::Ui, lines: &[String]) {
    let mut lines = lines.iter();
    if let Some(head) = lines.next() {
        let color = Color32::from_rgb(190, 165, 255);
        ui.label(
            RichText::new(head)
                .family(fonts::heading())
                .size(17.0)
                .color(color),
        );
    }
    for line in lines {
        ui.label(line);
    }
}

fn build_line(build: Option<&BuildInfo>) -> String {
    match build {
        Some(b) => format!("{} ({})", b.name, b.describe()),
        None => "не выбран".to_string(),
    }
}

/// The saved build, or on first launch the newest build in the PoB2 folder
/// (saved so the choice sticks). `None` when the player has no PoB builds.
fn resolve_build(settings: &mut Settings) -> Option<BuildInfo> {
    if let Some(path) = &settings.build_path {
        match veil_build::load(path) {
            Ok(b) => return Some(b),
            Err(e) => config::log(&format!("Saved build {} unusable: {e}", path.display())),
        }
    }
    let path = veil_build::find_latest_build()?;
    let build = veil_build::load(&path).ok()?;
    settings.build_path = Some(path);
    settings.save();
    Some(build)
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
/// other side when it would leave the monitor the cursor is on.
fn move_near_cursor(ctx: &egui::Context, size: egui::Vec2) {
    let Some((x, y)) = platform::cursor_position() else {
        // No cursor position (non-Windows dev builds): show at a fixed spot.
        ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(egui::pos2(
            100.0, 100.0,
        )));
        return;
    };
    let ppp = ctx.input(|i| i.viewport().native_pixels_per_point.unwrap_or(1.0));
    // Work in physical pixels, like the Win32 coordinates, and convert at the end.
    let (w, h) = (size.x * ppp, size.y * ppp);
    let gap = CURSOR_GAP * ppp;
    let (cx, cy) = (x as f32, y as f32);

    let mut px = cx + gap;
    let mut py = cy + gap;
    if let Some([left, top, right, bottom]) =
        platform::monitor_work_area(x, y).map(|r| r.map(|v| v as f32))
    {
        if px + w > right {
            px = cx - gap - w;
        }
        px = px.max(left);
        if py + h > bottom {
            py = bottom - h;
        }
        py = py.max(top);
    }
    ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(egui::pos2(
        px / ppp,
        py / ppp,
    )));
}
