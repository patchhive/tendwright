// pipeline.rs — SignalHive pipeline (modular)

mod analysis;
mod routes;
mod scanning;
mod scoring;
pub(crate) mod utils;

// Re-export route handlers for main.rs
pub use routes::{
    capabilities, history, history_detail, overview, report, runs, scan, smoke_check, timeline,
};

// Re-export for schedule/scheduler endpoints in main.rs
pub use scanning::{run_schedule_now, start_scheduler};
pub(crate) use scoring::weigh;
