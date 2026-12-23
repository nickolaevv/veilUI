//! Polls the clipboard instead of hooking Ctrl+C: a global hotkey would
//! swallow the keypress, and no keyboard hook keeps us far from bot-like
//! behaviour. We never read game memory or inject input.

use std::sync::mpsc::Sender;
use std::thread;
use std::time::Duration;

const POLL_INTERVAL: Duration = Duration::from_millis(120);

pub enum ClipEvent {
    Item(String),
    Error(String),
}

pub fn spawn_watcher(tx: Sender<ClipEvent>, ctx: eframe::egui::Context, require_game_focus: bool) {
    thread::Builder::new()
        .name("clipboard-watcher".into())
        .spawn(move || {
            let mut clipboard = match arboard::Clipboard::new() {
                Ok(c) => c,
                Err(e) => {
                    let _ = tx.send(ClipEvent::Error(format!("clipboard unavailable: {e}")));
                    ctx.request_repaint();
                    return;
                }
            };
            // Ignore whatever was on the clipboard before we started.
            let mut last_seq = crate::platform::clipboard_sequence();
            let mut last_text = clipboard.get_text().unwrap_or_default();
            loop {
                thread::sleep(POLL_INTERVAL);
                let seq = crate::platform::clipboard_sequence();
                if seq.is_some() && seq == last_seq {
                    continue;
                }
                // The game may still hold the clipboard open: retry this
                // sequence number on the next tick instead of skipping it.
                let Ok(text) = clipboard.get_text() else {
                    continue;
                };
                last_seq = seq;
                // Without a sequence number (non-Windows) fall back to comparing text.
                if seq.is_none() && text == last_text {
                    continue;
                }
                last_text.clone_from(&text);
                if !veil_item::looks_like_item(&text) {
                    continue;
                }
                if require_game_focus && !crate::platform::game_is_focused() {
                    continue;
                }
                if tx.send(ClipEvent::Item(text)).is_err() {
                    return; // app closed
                }
                ctx.request_repaint();
            }
        })
        .expect("failed to spawn clipboard thread");
}
