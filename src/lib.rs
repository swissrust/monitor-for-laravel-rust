//! A production monitor for [Laravel for Rust](https://github.com/laravel/rust-framework) applications.
//!
//! A Rust process serves requests for weeks, so what matters is how it behaves over time: whether
//! its memory grows, whether code blocks its threads, which routes are slow at the 99th
//! percentile. The monitor aggregates instead of recording each request, so it is cheap enough to
//! leave on in production.
//!
//! # Getting started
//!
//! Register [`MonitorServiceProvider`] in `src/app.rs`, and set `MONITOR_TOKEN`:
//!
//! ```no_run
//! use laravel::Application;
//!
//! Application::configure().with_providers(|providers| {
//!     providers.add(monitor::MonitorServiceProvider);
//! });
//! ```
//!
//! The dashboard is at `/_monitor`, which asks for the token, the same data as JSON at `/_monitor/data`, and in
//! the Prometheus text format at `/_monitor/metrics`. [`MonitorConfig`] lists the `MONITOR_*`
//! variables.
//!
//! # What is measured
//!
//! Each process keeps a [`Snapshot`]:
//!
//! | Part | Type |
//! | --- | --- |
//! | Requests, errors, and latency per minute | [`Minute`] |
//! | Latency, time on the thread, and queries per route | [`RouteStats`] |
//! | Recent requests over the slow limit | [`SlowRequest`] |
//! | Queries by statement | [`QueryStats`] |
//! | Jobs and scheduled tasks | [`WorkStats`] |
//! | Memory, tasks, and scheduler delay over time | [`Sample`] |
//!
//! # Features
//!
//! - `database` (default): measures queries. Disable it in an application without a database.

#![warn(missing_docs)]

mod config;
/// The dashboard and the endpoints that serve what the monitor measured.
pub mod dashboard;
mod histogram;
mod layer;
mod local;
mod measure;
/// The middleware that measure each request. The provider registers them.
pub mod middleware;
mod monitor;
mod prometheus;
mod provider;
mod report;
mod sampler;
mod snapshot;
mod tools;

pub use config::MonitorConfig;
pub use histogram::{BOUNDS_MS, Histogram};
pub use monitor::Monitor;
pub use provider::MonitorServiceProvider;
pub use report::{Recipient, Summary, SummaryNotification, summary};
pub use snapshot::{
    Minute, Overview, Process, QueryStats, RouteStats, Sample, SlowRequest, Snapshot, Totals,
    WorkKind, WorkStats,
};
