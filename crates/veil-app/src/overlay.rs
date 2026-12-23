use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, RichText};
use veil_build::BuildInfo;
use veil_eval::{Evaluation, QuickEvaluator};
use veil_item::{Item, Rarity};
use veil_pob::PobEvent;

use crate::clipboard::{self, ClipEvent};
use crate::config::{self, Settings};
use crate::pob::Session;
use crate::tray::{Tray, TrayCommand};
use crate::{fonts, platform};

pub const WINDOW_SIZE: [f32; 2] = [340.0, 360.0];
/// Where the window waits while there is nothing to show: off every monitor,
/// so an idle VeilUI is invisible even if window transparency is unavailable.
pub const PARKED_POS: [f32; 2] = [-10_000.0, -10_000.0];
const PANEL_MAX_WIDTH: f32 = 320.0;
const NOTICE_FOR: Duration = Duration::from_secs(5);
/// Path of Building may still be starting: keep the panel until it answers.
const PENDING_FOR: Duration = Duration::from_secs(20);
const CURSOR_GAP: f32 = 24.0;

enum Content {
    Item {
        item: Box<Item>,
        eval: Evaluation,
        /// Id of the PoB comparison that will replace `eval`.
        pending: Option<u64>,
    },
    Error(String),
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
    pob: Session,
    shown: Option<Shown>,
    pending_demo: Option<String>,
    /// Set when a new item arrived and the window must move to the cursor
    /// once the panel size is known.
    needs_placement: bool,
    /// Where the panel was put, to keep it on screen when it grows.
    placement: Option<Placement>,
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
        let pob_dir = veil_pob::find_install(settings.pob_dir.as_deref());
        config::log(&match &pob_dir {
            Some(dir) => format!("Path of Building: {}", dir.display()),
            None => "Path of Building 2 not found".to_string(),
        });
        let mut pob = Session::new(cc.egui_ctx.clone(), pob_dir);
        // Start now so that the first item does not wait for PoB to boot.
        if let Some(build) = &build {
            if let Err(e) = pob.sync_build(build) {
                config::log(&e);
            }
        }
        let mut overlay = Self {
            rx,
            tray_rx,
            tray,
            settings,
            build: None,
            pob,
            shown: None,
            pending_demo: demo_item,
            needs_placement: false,
            placement: None,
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
        if self.pob.dir().is_none() {
            lines.push("Path of Building 2 не найден: укажи папку в меню трея".into());
        }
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
                        if let Err(e) = self.pob.sync_build(&build) {
                            config::log(&e);
                        }
                        self.set_build(Some(build), "Билд выбран");
                    }
                    Err(e) => self.show(Content::Error(format!("{}: {e}", path.display()))),
                }
            }
            TrayCommand::PickPobDir => self.pick_pob_dir(),
        }
    }

    fn pick_pob_dir(&mut self) {
        let Some(picked) = platform::pick_folder("Папка Path of Building (PoE2)") else {
            return;
        };
        let Some(dir) = veil_pob::resolve_dir(&picked) else {
            self.show(Content::Error(format!(
                "{}: это не папка Path of Building 2 (в ней нет Launch.lua и Modules)",
                picked.display()
            )));
            return;
        };
        config::log(&format!("Path of Building: {}", dir.display()));
        self.settings.pob_dir = Some(dir.clone());
        self.settings.save();
        self.pob.set_dir(dir);
        if let Some(build) = &self.build {
            if let Err(e) = self.pob.sync_build(build) {
                config::log(&e);
            }
        }
        self.show_for(
            Content::Notice(vec!["Папка PoB2 выбрана".into()]),
            NOTICE_FOR,
        );
    }

    /// The player may have saved the build, or their first one, since we
    /// last looked.
    fn refresh_build(&mut self) {
        self.build = match self.build.take() {
            // PoB may be writing the file right now: keep the player's choice.
            Some(b) if b.path.is_file() => Some(veil_build::load(&b.path).unwrap_or(b)),
            _ => resolve_build(&mut self.settings),
        };
        if let Some(tray) = &self.tray {
            tray.set_build(&build_line(self.build.as_ref()));
        }
    }

    fn request_comparison(&mut self, text: &str) -> Result<u64, String> {
        self.refresh_build();
        let build = self
            .build
            .as_ref()
            .ok_or("Билд не найден: сохрани его в Path of Building")?;
        self.pob.sync_build(build)?;
        self.pob.compare(text)
    }

    fn quick_eval(&self, item: &Item, note: String) -> Evaluation {
        let mut eval = QuickEvaluator.evaluate(item);
        eval.notes.push(note);
        eval
    }

    fn with_build_note(&self, mut eval: Evaluation) -> Evaluation {
        eval.notes
            .insert(0, format!("Билд: {}", build_line(self.build.as_ref())));
        eval
    }

    fn show_text(&mut self, text: &str) {
        let item = match veil_item::parse(text) {
            Ok(item) => item,
            Err(e) => return self.show(Content::Error(e.to_string())),
        };
        let (note, pending) = match self.request_comparison(text) {
            Ok(id) if self.pob.is_ready() => ("Считаю в Path of Building…".into(), Some(id)),
            Ok(id) => ("Path of Building загружается…".into(), Some(id)),
            Err(reason) => (reason, None),
        };
        let eval = self.with_build_note(self.quick_eval(&item, note));
        let mut duration = Duration::from_secs(self.settings.show_seconds.max(1));
        if pending.is_some() {
            duration = duration.max(PENDING_FOR);
        }
        let content = Content::Item {
            item: Box::new(item),
            eval,
            pending,
        };
        self.show_for(content, duration);
    }

    fn handle_pob(&mut self, event: PobEvent) {
        match event {
            PobEvent::Ready { version } => config::log(&format!("PoB {version} ready")),
            PobEvent::Loaded { .. } => config::log("PoB loaded the build"),
            PobEvent::Comparison { id, comparison } => self.answer(Some(id), |_, item| {
                veil_pob::evaluation(&comparison, QuickEvaluator.evaluate(item))
            }),
            PobEvent::Error { id, message } => {
                config::log(&format!("PoB error: {message}"));
                self.answer(Some(id), |this, item| {
                    this.quick_eval(item, format!("Path of Building: {message}"))
                });
            }
            PobEvent::Exited { reason } => {
                config::log(&format!("PoB stopped: {reason}"));
                let short = reason.lines().next().unwrap_or_default().to_string();
                self.answer(None, |this, item| {
                    this.quick_eval(item, format!("Path of Building остановился: {short}"))
                });
            }
        }
    }

    /// Replaces a waiting panel in place. `id: None` answers any of them;
    /// replies for items no longer shown are dropped.
    fn answer(&mut self, id: Option<u64>, make: impl FnOnce(&Self, &Item) -> Evaluation) {
        let Some(mut shown) = self.shown.take() else {
            return;
        };
        if let Content::Item {
            item,
            eval,
            pending,
        } = &mut shown.content
        {
            if pending.is_some() && (id.is_none() || *pending == id) {
                *eval = self.with_build_note(make(self, item));
                *pending = None;
                shown.since = Instant::now();
                shown.duration = Duration::from_secs(self.settings.show_seconds.max(1));
            }
        }
        self.shown = Some(shown);
    }
}

impl eframe::App for Overlay {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0; 4]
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
        for event in self.pob.poll() {
            self.handle_pob(event);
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
            let expired = self.shown.take().map(|s| s.content);
            if let Some(Content::Item {
                pending: Some(_), ..
            }) = expired
            {
                if self.pob.is_ready() {
                    config::log("PoB did not answer in time, restarting it");
                    self.pob.abandon();
                }
            }
        }
        let Some(shown) = &self.shown else {
            if !self.parked {
                ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(PARKED_POS.into()));
                self.parked = true;
            }
            return;
        };
        ctx.request_repaint_after(shown.duration.saturating_sub(shown.since.elapsed()));

        let panel = panel_frame(&shown.content).show(ui, |ui| {
            ui.set_max_width(PANEL_MAX_WIDTH);
            match &shown.content {
                Content::Item { item, eval, .. } => item_ui(ui, item, eval),
                Content::Error(e) => {
                    ui.label(RichText::new(e).color(Color32::from_rgb(240, 110, 100)));
                }
                Content::Notice(lines) => notice_ui(ui, lines),
            }
        });

        // +1 point for the border stroke.
        let size = panel.response.rect.max.to_vec2() + egui::vec2(1.0, 1.0);
        if (ctx.content_rect().size() - size).length() > 1.0 {
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(size));
        }
        if std::mem::take(&mut self.needs_placement) {
            self.placement = move_near_cursor(&ctx, size);
            self.parked = false;
        } else if let Some(placement) = &mut self.placement {
            placement.keep_inside(&ctx, size);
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

    for warning in &eval.warnings {
        ui.label(
            RichText::new(warning)
                .strong()
                .color(Color32::from_rgb(240, 110, 100)),
        );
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

/// Window position and monitor work area, in physical pixels like the Win32
/// coordinates.
struct Placement {
    pos: egui::Pos2,
    area: egui::Rect,
}

impl Placement {
    fn keep_inside(&mut self, ctx: &egui::Context, size: egui::Vec2) {
        let ppp = pixels_per_point(ctx);
        let pos = inside(self.pos, size * ppp, self.area);
        if pos != self.pos {
            self.pos = pos;
            move_window(ctx, pos);
        }
    }
}

/// Shift a window that sticks out of the bottom or right edge back in.
fn inside(pos: egui::Pos2, size: egui::Vec2, area: egui::Rect) -> egui::Pos2 {
    egui::pos2(
        pos.x.min(area.right() - size.x).max(area.left()),
        pos.y.min(area.bottom() - size.y).max(area.top()),
    )
}

fn pixels_per_point(ctx: &egui::Context) -> f32 {
    ctx.input(|i| i.viewport().native_pixels_per_point.unwrap_or(1.0))
}

fn move_window(ctx: &egui::Context, physical: egui::Pos2) {
    let ppp = pixels_per_point(ctx);
    ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(egui::pos2(
        physical.x / ppp,
        physical.y / ppp,
    )));
}

fn move_near_cursor(ctx: &egui::Context, size: egui::Vec2) -> Option<Placement> {
    let Some((x, y)) = platform::cursor_position() else {
        ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(egui::pos2(
            100.0, 100.0,
        )));
        return None;
    };
    let ppp = pixels_per_point(ctx);
    let size = size * ppp;
    let gap = CURSOR_GAP * ppp;
    let (cx, cy) = (x as f32, y as f32);

    let mut pos = egui::pos2(cx + gap, cy + gap);
    let area = platform::monitor_work_area(x, y).map(|r| {
        let [left, top, right, bottom] = r.map(|v| v as f32);
        egui::Rect::from_min_max(egui::pos2(left, top), egui::pos2(right, bottom))
    });
    if let Some(area) = area {
        if pos.x + size.x > area.right() {
            pos.x = cx - gap - size.x;
        }
        pos = inside(pos, size, area);
    }
    move_window(ctx, pos);
    area.map(|area| Placement { pos, area })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grown_panel_stays_on_screen() {
        let area = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1000.0, 800.0));
        let pos = egui::pos2(100.0, 600.0);
        assert_eq!(inside(pos, egui::vec2(300.0, 100.0), area), pos);
        assert_eq!(
            inside(pos, egui::vec2(300.0, 400.0), area),
            egui::pos2(100.0, 400.0)
        );
        assert_eq!(
            inside(pos, egui::vec2(300.0, 900.0), area),
            egui::pos2(100.0, 0.0)
        );
    }
}
