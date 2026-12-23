//! Keeps the Path of Building worker running and fed with the current build.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::SystemTime;

use eframe::egui;
use veil_build::BuildInfo;
use veil_pob::{PobClient, PobEvent};

/// Restarting a worker that keeps dying would only burn CPU during the game.
const MAX_FAILURES: u32 = 3;

#[derive(PartialEq)]
struct Stamp {
    path: PathBuf,
    modified: Option<SystemTime>,
    len: u64,
}

pub struct Session {
    ctx: egui::Context,
    dir: Option<PathBuf>,
    client: Option<PobClient>,
    tx: Sender<(u64, PobEvent)>,
    rx: Receiver<(u64, PobEvent)>,
    /// Tells events of the current worker from those of a replaced one.
    generation: u64,
    ready: bool,
    failures: u32,
    loaded: Option<Stamp>,
}

impl Session {
    pub fn new(ctx: egui::Context, dir: Option<PathBuf>) -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            ctx,
            dir,
            client: None,
            tx,
            rx,
            generation: 0,
            ready: false,
            failures: 0,
            loaded: None,
        }
    }

    pub fn dir(&self) -> Option<&Path> {
        self.dir.as_deref()
    }

    pub fn is_ready(&self) -> bool {
        self.ready
    }

    pub fn set_dir(&mut self, dir: PathBuf) {
        self.stop();
        self.failures = 0;
        self.dir = Some(dir);
    }

    /// Kills a worker that hangs; the next item starts a new one.
    pub fn abandon(&mut self) {
        self.failures += 1;
        self.stop();
    }

    fn stop(&mut self) {
        self.client = None;
        self.generation += 1;
        self.ready = false;
        self.loaded = None;
    }

    fn client(&mut self) -> Result<&mut PobClient, String> {
        if self.client.is_none() {
            let dir = self
                .dir
                .as_ref()
                .ok_or("Path of Building 2 не найден: укажи папку в меню трея")?;
            if self.failures >= MAX_FAILURES {
                return Err("Path of Building не запускается, подробности в veilui.log".into());
            }
            let (tx, ctx, generation) = (self.tx.clone(), self.ctx.clone(), self.generation);
            let client = std::env::current_exe()
                .and_then(|exe| {
                    PobClient::spawn(&exe, dir, move |event| {
                        let _ = tx.send((generation, event));
                        ctx.request_repaint();
                    })
                })
                .map_err(|e| {
                    self.failures += 1;
                    format!("Не удалось запустить Path of Building: {e}")
                })?;
            self.client = Some(client);
        }
        self.client.as_mut().ok_or_else(String::new)
    }

    /// Sends the build unless the worker already has this version of it.
    pub fn sync_build(&mut self, build: &BuildInfo) -> Result<(), String> {
        let unreadable = |e: std::io::Error| format!("Не удалось прочитать билд: {e}");
        let meta = std::fs::metadata(&build.path).map_err(unreadable)?;
        let stamp = Stamp {
            path: build.path.clone(),
            modified: meta.modified().ok(),
            len: meta.len(),
        };
        self.client()?;
        if self.loaded.as_ref() == Some(&stamp) {
            return Ok(());
        }
        let xml = std::fs::read_to_string(&build.path).map_err(unreadable)?;
        self.client()?.load(build.name.clone(), xml);
        self.loaded = Some(stamp);
        Ok(())
    }

    pub fn compare(&mut self, text: &str) -> Result<u64, String> {
        Ok(self.client()?.compare(text.to_string()))
    }

    pub fn poll(&mut self) -> Vec<PobEvent> {
        let mut events = Vec::new();
        while let Ok((generation, event)) = self.rx.try_recv() {
            if generation != self.generation {
                continue;
            }
            match &event {
                PobEvent::Ready { .. } => self.ready = true,
                // Booting is not enough: a worker may die on every item.
                PobEvent::Comparison { .. } => self.failures = 0,
                PobEvent::Exited { .. } => self.abandon(),
                PobEvent::Loaded { .. } | PobEvent::Error { .. } => {}
            }
            events.push(event);
        }
        events
    }
}
