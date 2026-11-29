//! Sync orchestration around `rclone bisync` (design D6, D7, D10).

pub mod accumulator;
pub mod classify;
pub mod coordinator;
pub mod preflight;
pub mod runs;
