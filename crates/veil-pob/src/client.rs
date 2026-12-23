//! The overlay's side: starts the worker and never blocks on it.

use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStderr, ChildStdout, Command as Process, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::Duration;

use crate::protocol::{Command, Comparison, Request, Response};

const STDERR_LINES: usize = 10;

#[derive(Debug, Clone, PartialEq)]
pub enum PobEvent {
    Ready { version: String },
    Loaded { id: u64 },
    Comparison { id: u64, comparison: Comparison },
    Error { id: u64, message: String },
    Exited { reason: String },
}

pub struct PobClient {
    child: Arc<Mutex<Child>>,
    dropped: Arc<AtomicBool>,
    requests: Sender<Request>,
    next_id: u64,
}

impl PobClient {
    /// Starts `exe --pob-worker dir`. Events arrive on a background thread;
    /// requests may be sent before `Ready`.
    pub fn spawn(
        exe: &Path,
        dir: &Path,
        on_event: impl Fn(PobEvent) + Send + 'static,
    ) -> std::io::Result<Self> {
        let mut command = Process::new(exe);
        command
            .arg(crate::WORKER_FLAG)
            .arg(dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);
        }
        let mut child = command.spawn()?;
        let (Some(mut stdin), Some(stdout), Some(stderr)) =
            (child.stdin.take(), child.stdout.take(), child.stderr.take())
        else {
            return Err(std::io::Error::other("worker pipes are missing"));
        };
        let child = Arc::new(Mutex::new(child));
        let dropped = Arc::new(AtomicBool::new(false));

        let (requests, queue) = mpsc::channel::<Request>();
        thread::Builder::new()
            .name("pob-writer".into())
            .spawn(move || {
                for request in queue {
                    let sent = serde_json::to_writer(&mut stdin, &request)
                        .map_err(std::io::Error::from)
                        .and_then(|()| stdin.write_all(b"\n"))
                        .and_then(|()| stdin.flush());
                    if sent.is_err() {
                        break;
                    }
                }
            })?;

        let tail = thread::Builder::new()
            .name("pob-stderr".into())
            .spawn(move || last_lines(stderr))?;
        let (reader_child, reader_dropped) = (child.clone(), dropped.clone());
        thread::Builder::new()
            .name("pob-reader".into())
            .spawn(move || {
                let emit = |event| {
                    if !reader_dropped.load(Ordering::SeqCst) {
                        on_event(event);
                    }
                };
                let fatal = read_responses(stdout, &emit);
                let status = wait(&reader_child);
                let tail = tail.join().unwrap_or_default();
                let mut reason = fatal.unwrap_or(status);
                if !tail.is_empty() {
                    reason = format!("{reason}\n{tail}");
                }
                emit(PobEvent::Exited { reason });
            })?;

        Ok(Self {
            child,
            dropped,
            requests,
            next_id: 0,
        })
    }

    pub fn load(&mut self, name: String, xml: String) -> u64 {
        self.send(Command::Load { name, xml })
    }

    pub fn compare(&mut self, text: String) -> u64 {
        self.send(Command::Compare { text })
    }

    /// A dead worker drops the request; `Exited` tells the caller.
    fn send(&mut self, command: Command) -> u64 {
        self.next_id += 1;
        let _ = self.requests.send(Request {
            id: self.next_id,
            command,
        });
        self.next_id
    }
}

impl Drop for PobClient {
    fn drop(&mut self) {
        self.dropped.store(true, Ordering::SeqCst);
        let mut child = self.child.lock().unwrap_or_else(PoisonError::into_inner);
        let _ = child.kill();
        let _ = child.wait();
    }
}

/// Returns the worker's own explanation if it gave up.
fn read_responses(stdout: ChildStdout, emit: &impl Fn(PobEvent)) -> Option<String> {
    for line in BufReader::new(stdout).lines() {
        let Ok(line) = line else { break };
        let event = match serde_json::from_str::<Response>(&line) {
            Ok(Response::Ready { version }) => PobEvent::Ready { version },
            Ok(Response::Fatal { message }) => return Some(message),
            Ok(Response::Loaded { id }) => PobEvent::Loaded { id },
            Ok(Response::Comparison { id, comparison }) => PobEvent::Comparison { id, comparison },
            Ok(Response::Error { id, message }) => PobEvent::Error { id, message },
            Err(e) => return Some(format!("bad reply from worker: {e}")),
        };
        emit(event);
    }
    None
}

/// Polls so that `Drop` can take the lock and kill a worker that hangs.
fn wait(child: &Mutex<Child>) -> String {
    loop {
        let status = child
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .try_wait();
        match status {
            Ok(Some(status)) => return format!("worker exited: {status}"),
            Ok(None) => thread::sleep(Duration::from_millis(20)),
            Err(e) => return format!("worker lost: {e}"),
        }
    }
}

fn last_lines(stderr: ChildStderr) -> String {
    let mut reader = BufReader::new(stderr);
    let mut lines = VecDeque::new();
    let mut line = Vec::new();
    // Bytes, not `lines()`: a non-UTF-8 message must not stop the draining.
    while reader.read_until(b'\n', &mut line).is_ok_and(|n| n > 0) {
        if lines.len() == STDERR_LINES {
            lines.pop_front();
        }
        lines.push_back(String::from_utf8_lossy(&line).trim_end().to_string());
        line.clear();
    }
    Vec::from(lines).join("\n")
}
