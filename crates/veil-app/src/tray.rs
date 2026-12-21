//! Tray icon: the only visible part of VeilUI when no panel is shown.
//! Release builds have no console, so this is how a player picks their
//! build, finds the settings and quits.

use std::sync::mpsc::Sender;

use eframe::egui;

#[cfg_attr(not(windows), allow(dead_code))] // only sent by the Windows tray
pub enum TrayCommand {
    PickBuild,
    OpenSettingsFolder,
    Quit,
}

#[cfg(windows)]
pub use imp::Tray;

#[cfg(windows)]
mod imp {
    use super::*;
    use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
    use tray_icon::{Icon, TrayIcon, TrayIconBuilder};

    pub struct Tray {
        _icon: TrayIcon,
        build_label: MenuItem,
    }

    impl Tray {
        pub fn new(ctx: egui::Context, tx: Sender<TrayCommand>) -> Option<Self> {
            let build_label = MenuItem::new("Билд: не выбран", false, None);
            let pick = MenuItem::new("Выбрать билд PoB…", true, None);
            let open = MenuItem::new("Открыть папку настроек", true, None);
            let quit = MenuItem::new("Выход", true, None);
            let menu = Menu::new();
            menu.append_items(&[
                &build_label,
                &PredefinedMenuItem::separator(),
                &pick,
                &open,
                &PredefinedMenuItem::separator(),
                &quit,
            ])
            .ok()?;

            let (pick_id, open_id, quit_id) =
                (pick.id().clone(), open.id().clone(), quit.id().clone());
            MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |event: MenuEvent| {
                let cmd = if event.id == pick_id {
                    TrayCommand::PickBuild
                } else if event.id == open_id {
                    TrayCommand::OpenSettingsFolder
                } else if event.id == quit_id {
                    TrayCommand::Quit
                } else {
                    return;
                };
                let _ = tx.send(cmd);
                ctx.request_repaint();
            })));

            let icon = TrayIconBuilder::new()
                .with_menu(Box::new(menu))
                .with_tooltip("VeilUI")
                .with_icon(icon())
                .build()
                .ok()?;
            Some(Self {
                _icon: icon,
                build_label,
            })
        }

        pub fn set_build(&self, text: &str) {
            self.build_label.set_text(format!("Билд: {text}"));
        }
    }

    /// 32x32 violet ring, drawn in code so no image asset is needed.
    fn icon() -> Icon {
        const N: u32 = 32;
        let mut rgba = Vec::with_capacity((N * N * 4) as usize);
        for y in 0..N {
            for x in 0..N {
                let (dx, dy) = (x as f32 - 15.5, y as f32 - 15.5);
                let r = (dx * dx + dy * dy).sqrt();
                let alpha = if (9.0..=15.0).contains(&r) {
                    255
                } else if r < 5.0 {
                    220
                } else {
                    0
                };
                rgba.extend_from_slice(&[150, 110, 255, alpha]);
            }
        }
        Icon::from_rgba(rgba, N, N).expect("valid icon size")
    }
}

/// No tray outside Windows (development builds): run without it.
#[cfg(not(windows))]
pub struct Tray;

#[cfg(not(windows))]
impl Tray {
    pub fn new(_ctx: egui::Context, _tx: Sender<TrayCommand>) -> Option<Self> {
        None
    }

    pub fn set_build(&self, _text: &str) {}
}
