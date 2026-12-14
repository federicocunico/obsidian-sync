//! Everything that talks to the bundled rclone binary (design D5, D7).

pub mod args;
pub mod errors;
pub mod events;
pub mod pids;
pub mod redact;
pub mod runner;
#[cfg(windows)]
pub mod winproc;
