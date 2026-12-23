//! The side that hosts Lua. It owns the whole process: it changes the
//! working directory and speaks the protocol on stdin/stdout.

use std::io::{BufRead, Write};
use std::path::Path;

use mlua::{Function, Lua, LuaSerdeExt, Table};

use crate::protocol::{Command, Comparison, Request, Response};

const HOST: &str = include_str!("../lua/host.lua");
const BRIDGE: &str = include_str!("../lua/bridge.lua");

pub struct PobEngine {
    lua: Lua,
    load: Function,
    compare: Function,
    version: String,
}

impl PobEngine {
    /// `dir` must hold `Launch.lua`. Changes the process working directory,
    /// because PoB opens all its files by relative paths.
    pub fn new(dir: &Path) -> Result<Self, String> {
        std::env::set_current_dir(dir)
            .map_err(|e| format!("cannot open {}: {e}", dir.display()))?;
        // SAFETY: the safe constructor withholds `jit`, `io` and `os`, which
        // PoB needs. The code we run is the player's own PoB install.
        let lua = unsafe { Lua::unsafe_new() };
        lua.load(HOST)
            .set_name("@veil/host.lua")
            .exec()
            .map_err(message)?;
        let bridge: Table = lua
            .load(BRIDGE)
            .set_name("@veil/bridge.lua")
            .eval()
            .map_err(message)?;
        Ok(Self {
            load: bridge.get("load").map_err(message)?,
            compare: bridge.get("compare").map_err(message)?,
            version: bridge.get("version").map_err(message)?,
            lua,
        })
    }

    pub fn version(&self) -> &str {
        &self.version
    }

    pub fn load_build(&mut self, name: &str, xml: &str) -> Result<(), String> {
        self.load.call((name, xml)).map_err(message)
    }

    pub fn compare(&mut self, text: &str) -> Result<Comparison, String> {
        let value: mlua::Value = self.compare.call(text).map_err(message)?;
        self.lua.from_value(value).map_err(message)
    }

    fn handle(&mut self, request: Request) -> Response {
        let id = request.id;
        let result = match request.command {
            Command::Load { name, xml } => self
                .load_build(&name, &xml)
                .map(|()| Response::Loaded { id }),
            Command::Compare { text } => self
                .compare(&text)
                .map(|comparison| Response::Comparison { id, comparison }),
        };
        result.unwrap_or_else(|message| Response::Error { id, message })
    }
}

fn message(error: mlua::Error) -> String {
    let text = match error {
        mlua::Error::RuntimeError(text) => text,
        other => other.to_string(),
    };
    text.split("\nstack traceback:")
        .next()
        .unwrap_or_default()
        .trim()
        .to_string()
}

/// Serves requests until stdin closes. Returns the process exit code.
pub fn run_worker(dir: &Path) -> i32 {
    let mut out = std::io::stdout().lock();
    let mut send = |response: &Response| -> std::io::Result<()> {
        serde_json::to_writer(&mut out, response)?;
        out.write_all(b"\n")?;
        out.flush()
    };
    let mut engine = match PobEngine::new(dir) {
        Ok(engine) => engine,
        Err(message) => {
            let _ = send(&Response::Fatal { message });
            return 1;
        }
    };
    let ready = Response::Ready {
        version: engine.version().to_string(),
    };
    if send(&ready).is_err() {
        return 1;
    }
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else { break };
        let response = match serde_json::from_str::<Request>(&line) {
            Ok(request) => engine.handle(request),
            Err(e) => Response::Error {
                id: 0,
                message: format!("bad request: {e}"),
            },
        };
        if send(&response).is_err() {
            break;
        }
    }
    0
}
