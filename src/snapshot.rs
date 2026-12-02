//! What the monitor measured, as the dashboard, the JSON endpoint, and each process's file hold it.

use serde::{Deserialize, Serialize};

use crate::histogram::Histogram;

/// What the dashboard reads: the snapshot of every process that shares the storage directory.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Overview {
    /// The ID of the process that answered.
    pub current: String,
    /// The process that answered first, then the others that reported lately.
    pub processes: Vec<Snapshot>,
}

/// Everything one process measured since it started.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Snapshot {
    /// The process the snapshot is of.
    pub process: Process,
    /// When the snapshot was taken, in milliseconds since the Unix epoch.
    pub taken_at: u64,
    /// How many requests the process is handling right now.
    pub in_flight: u64,
    /// The counts since the process started.
    pub totals: Totals,
    /// The last minutes, oldest first. A minute without work is left out.
    pub minutes: Vec<Minute>,
    /// Each route, by the time spent in it, longest first.
    pub routes: Vec<RouteStats>,
    /// The latest requests over the slow limit, newest first.
    pub slow_requests: Vec<SlowRequest>,
    /// Each statement, by the time spent in it, longest first.
    pub queries: Vec<QueryStats>,
    /// Each job and scheduled task, by the time spent in it, longest first.
    pub work: Vec<WorkStats>,
    /// The samples of memory and runtime, oldest first.
    pub samples: Vec<Sample>,
}

/// One running process of the application.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Process {
    /// Unique among the processes that share a storage directory.
    pub id: String,
    /// The operating system's process ID.
    pub pid: u32,
    /// What the process does, such as `server` or `worker redis:default`.
    pub role: String,
    /// When the process started, in milliseconds since the Unix epoch.
    pub started_at: u64,
    /// Whether the process is a debug build, which runs several times slower than a release build.
    pub debug_build: bool,
}

/// The counts since the process started.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Totals {
    /// How many requests finished.
    pub requests: u64,
    /// How many of them answered with a 5xx status.
    pub errors: u64,
    /// How many of them held a thread longer than the blocking limit without yielding.
    pub blocking: u64,
    /// How many queries ran.
    pub queries: u64,
    /// How many of them took longer than the slow query limit.
    pub slow_queries: u64,
    /// How many jobs and scheduled tasks finished.
    pub work: u64,
    /// How many of them failed.
    pub failed_work: u64,
}

/// What happened in one minute.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Minute {
    /// The minute's start, in milliseconds since the Unix epoch.
    pub at: u64,
    /// How many requests finished.
    pub requests: u64,
    /// How many of them answered with a 5xx status.
    pub errors: u64,
    /// How many of them held a thread longer than the blocking limit without yielding.
    pub blocking: u64,
    /// How long the requests took.
    pub duration: Histogram,
    /// The time the requests held a thread, summed.
    pub busy_ms: f64,
    /// How many queries ran.
    pub queries: u64,
    /// The time the database worked, summed.
    pub db_ms: f64,
    /// How many jobs and scheduled tasks finished.
    pub work: u64,
    /// How many of them failed.
    pub failed_work: u64,
}

/// What one route did since the process started.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RouteStats {
    /// The method and the route's pattern, such as `GET /users/{user}`. Requests that matched no
    /// route are counted together, per method.
    pub route: String,
    /// How many requests finished.
    pub requests: u64,
    /// How many of them answered with a 5xx status.
    pub errors: u64,
    /// How many of them held a thread longer than the blocking limit without yielding.
    pub blocking: u64,
    /// How long the requests took.
    pub duration: Histogram,
    /// The time the requests held a thread, summed. The rest of their duration, they waited.
    pub busy_ms: f64,
    /// The longest a request held a thread without yielding.
    pub longest_poll_ms: f64,
    /// How many queries the requests ran.
    pub queries: u64,
    /// The time the database worked for them, summed.
    pub db_ms: f64,
}

/// One request that took longer than the slow limit.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SlowRequest {
    /// When the request finished, in milliseconds since the Unix epoch.
    pub at: u64,
    /// The method and the route's pattern.
    pub route: String,
    /// The request's path, without its query. `None` unless `MONITOR_RECORD_PATHS` is on.
    pub path: Option<String>,
    /// The response's status.
    pub status: u16,
    /// How long the request took.
    pub duration_ms: f64,
    /// The time the request held a thread.
    pub busy_ms: f64,
    /// The longest the request held a thread without yielding.
    pub longest_poll_ms: f64,
    /// How many queries the request ran.
    pub queries: u32,
    /// The time the database worked for it.
    pub db_ms: f64,
}

/// What one statement cost since the process started.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QueryStats {
    /// The SQL as sent, with placeholders and without bound values.
    pub sql: String,
    /// The name of the connection the statement last ran on.
    pub connection: String,
    /// Where the application last built the statement.
    pub location: String,
    /// How often the statement ran.
    pub count: u64,
    /// How often it took longer than the slow query limit.
    pub slow: u64,
    /// The time the database worked on it, summed.
    pub total_ms: f64,
    /// The longest it took.
    pub max_ms: f64,
}

/// What kind of work a [`WorkStats`] counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkKind {
    /// Attempts of a queued job.
    Job,
    /// Runs of a scheduled task.
    ScheduledTask,
}

/// What one job or scheduled task did since the process started.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkStats {
    /// What kind of work it is.
    pub kind: WorkKind,
    /// The job's type or the task's description.
    pub name: String,
    /// How often it ran.
    pub runs: u64,
    /// How often it failed.
    pub failed: u64,
    /// How long the runs took.
    pub duration: Histogram,
}

/// The process's memory and runtime at one moment.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Sample {
    /// When the sample was taken, in milliseconds since the Unix epoch.
    pub at: u64,
    /// The memory the process holds in RAM. `None` where the platform doesn't tell.
    pub memory_bytes: Option<u64>,
    /// The memory the process has reserved.
    pub virtual_bytes: Option<u64>,
    /// How many tasks are alive on the runtime.
    pub alive_tasks: u64,
    /// How many tasks wait in the runtime's shared queue for a free thread.
    pub queue_depth: u64,
    /// How many threads the runtime runs tasks on.
    pub workers: u64,
    /// How long a new task waited for a thread. It grows when code blocks the runtime's threads.
    pub scheduler_delay_ms: f64,
    /// How many requests the process was handling.
    pub in_flight: u64,
}
