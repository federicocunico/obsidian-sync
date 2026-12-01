//! Configuration model, on-disk persistence, paths, filters and rclone.conf rendering (design D2, D3, D9).

pub mod filters;
pub mod import;
pub mod model;
pub mod paths;
pub mod rclone_conf;
pub mod store;
pub mod v1;

pub use model::*;
