//! Runs an installed Path of Building (PoE2) headless in a worker process
//! and asks it what an item would change for the current build.

mod client;
mod install;
mod protocol;
mod report;
mod worker;

pub use client::{PobClient, PobEvent};
pub use install::{find_install, resolve_dir};
pub use protocol::{
    Command, Comparison, Request, Response, SlotResult, StatChange, Unmet, Unsupported,
};
pub use report::evaluation;
pub use worker::{run_worker, PobEngine};

/// Command line flag that turns the executable into a worker.
pub const WORKER_FLAG: &str = "--pob-worker";
