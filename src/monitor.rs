use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::config::MonitorConfig;
use crate::histogram::Histogram;
use crate::snapshot::{
    Minute, Process, QueryStats, RouteStats, Sample, SlowRequest, Snapshot, Totals, WorkKind,
    WorkStats,
};

const MOST_ROUTES: usize = 500;
#[cfg(feature = "database")]
const MOST_STATEMENTS: usize = 300;
const MOST_WORK: usize = 300;
const MOST_SLOW_REQUESTS: usize = 50;
const OTHER: &str = "(other)";

/// What one process has measured. The provider registers one, and handlers may inject it.
#[derive(Clone)]
pub struct Monitor {
    inner: Arc<Inner>,
}

struct Inner {
    limits: Limits,
    directory: Option<PathBuf>,
    in_flight: AtomicU64,
    state: Mutex<State>,
}

#[derive(Debug, Clone, Copy)]
struct Limits {
    slow_request_ms: f64,
    #[cfg(feature = "database")]
    slow_query_ms: f64,
    blocking_ms: f64,
    minutes: usize,
    samples: usize,
    record_paths: bool,
    fresh_for: Duration,
}

struct State {
    process: Process,
    totals: Totals,
    minutes: VecDeque<Minute>,
    routes: HashMap<String, RouteStats>,
    slow_requests: VecDeque<SlowRequest>,
    queries: HashMap<String, QueryStats>,
    work: HashMap<(WorkKind, String), WorkStats>,
    samples: VecDeque<Sample>,
}

/// One finished request, as the middleware measured it.
pub(crate) struct Finished {
    pub(crate) method: String,
    pub(crate) route: Option<String>,
    pub(crate) path: Option<String>,
    pub(crate) status: u16,
    pub(crate) duration_ms: f64,
    pub(crate) busy_ms: f64,
    pub(crate) longest_poll_ms: f64,
    pub(crate) queries: u32,
    pub(crate) db_ms: f64,
}

/// Counts a request as being handled until it is dropped.
pub(crate) struct InFlight(Arc<Inner>);

impl Drop for InFlight {
    fn drop(&mut self) {
        self.0.in_flight.fetch_sub(1, Ordering::Relaxed);
    }
}

impl Monitor {
    pub(crate) fn new(config: &MonitorConfig, directory: Option<PathBuf>) -> Self {
        let sample_seconds = config.sample_seconds.max(1);
        let minutes = config.retention_minutes.max(1);
        let pid = std::process::id();
        let started_at = now_ms();

        Self {
            inner: Arc::new(Inner {
                limits: Limits {
                    slow_request_ms: config.slow_request_ms as f64,
                    #[cfg(feature = "database")]
                    slow_query_ms: config.slow_query_ms as f64,
                    blocking_ms: config.blocking_ms as f64,
                    minutes,
                    samples: (minutes * 60 / usize::try_from(sample_seconds).unwrap_or(usize::MAX))
                        .max(1),
                    record_paths: config.record_paths,
                    fresh_for: Duration::from_secs((sample_seconds * 3).max(30)),
                },
                directory,
                in_flight: AtomicU64::new(0),
                state: Mutex::new(State {
                    process: Process {
                        id: format!("{pid}-{started_at:x}"),
                        pid,
                        role: "process".to_owned(),
                        started_at,
                        debug_build: cfg!(debug_assertions),
                    },
                    totals: Totals::default(),
                    minutes: VecDeque::new(),
                    routes: HashMap::new(),
                    slow_requests: VecDeque::new(),
                    queries: HashMap::new(),
                    work: HashMap::new(),
                    samples: VecDeque::new(),
                }),
            }),
        }
    }

    /// Everything this process measured since it started.
    pub fn snapshot(&self) -> Snapshot {
        let state = self.state();

        let mut routes: Vec<RouteStats> = state.routes.values().cloned().collect();
        routes.sort_by(|a, b| b.duration.sum_ms.total_cmp(&a.duration.sum_ms));
        let mut queries: Vec<QueryStats> = state.queries.values().cloned().collect();
        queries.sort_by(|a, b| b.total_ms.total_cmp(&a.total_ms));
        let mut work: Vec<WorkStats> = state.work.values().cloned().collect();
        work.sort_by(|a, b| b.duration.sum_ms.total_cmp(&a.duration.sum_ms));

        Snapshot {
            process: state.process.clone(),
            taken_at: now_ms(),
            in_flight: self.in_flight(),
            totals: state.totals.clone(),
            minutes: state.minutes.iter().cloned().collect(),
            routes,
            slow_requests: state.slow_requests.iter().rev().cloned().collect(),
            queries,
            work,
            samples: state.samples.iter().cloned().collect(),
        }
    }

    pub(crate) fn records_paths(&self) -> bool {
        self.inner.limits.record_paths
    }

    pub(crate) fn directory(&self) -> Option<PathBuf> {
        self.inner.directory.clone()
    }

    pub(crate) fn fresh_for(&self) -> Duration {
        self.inner.limits.fresh_for
    }

    pub(crate) fn in_flight(&self) -> u64 {
        self.inner.in_flight.load(Ordering::Relaxed)
    }

    pub(crate) fn enter(&self) -> InFlight {
        self.inner.in_flight.fetch_add(1, Ordering::Relaxed);

        InFlight(Arc::clone(&self.inner))
    }

    pub(crate) fn name_role(&self, role: String) {
        self.state().process.role = role;
    }

    pub(crate) fn record_request(&self, request: Finished) {
        let limits = self.inner.limits;
        let failed = request.status >= 500;
        let blocking = request.longest_poll_ms > limits.blocking_ms;
        let route = match &request.route {
            Some(uri) => format!("{} {uri}", request.method),
            None => format!("{} (no route)", request.method),
        };
        let at = now_ms();
        let mut state = self.state();

        state.totals.requests += 1;
        state.totals.errors += u64::from(failed);
        state.totals.blocking += u64::from(blocking);

        let minute = state.minute(at, limits.minutes);
        minute.requests += 1;
        minute.errors += u64::from(failed);
        minute.blocking += u64::from(blocking);
        minute.duration.record(request.duration_ms);
        minute.busy_ms += request.busy_ms;
        minute.queries += u64::from(request.queries);
        minute.db_ms += request.db_ms;

        let stats = entry_within(&mut state.routes, route.clone(), MOST_ROUTES, |route| {
            RouteStats {
                route,
                ..RouteStats::default()
            }
        });
        stats.requests += 1;
        stats.errors += u64::from(failed);
        stats.blocking += u64::from(blocking);
        stats.duration.record(request.duration_ms);
        stats.busy_ms += request.busy_ms;
        stats.longest_poll_ms = stats.longest_poll_ms.max(request.longest_poll_ms);
        stats.queries += u64::from(request.queries);
        stats.db_ms += request.db_ms;

        if request.duration_ms > limits.slow_request_ms {
            if state.slow_requests.len() == MOST_SLOW_REQUESTS {
                state.slow_requests.pop_front();
            }
            state.slow_requests.push_back(SlowRequest {
                at,
                route,
                path: request.path,
                status: request.status,
                duration_ms: request.duration_ms,
                busy_ms: request.busy_ms,
                longest_poll_ms: request.longest_poll_ms,
                queries: request.queries,
                db_ms: request.db_ms,
            });
        }
    }

    #[cfg(feature = "database")]
    pub(crate) fn record_query(
        &self,
        sql: &str,
        connection: &str,
        location: String,
        elapsed_ms: f64,
    ) {
        let slow = elapsed_ms > self.inner.limits.slow_query_ms;
        let mut state = self.state();

        state.totals.queries += 1;
        state.totals.slow_queries += u64::from(slow);

        let stats = entry_within(&mut state.queries, sql.to_owned(), MOST_STATEMENTS, |sql| {
            QueryStats {
                sql,
                connection: String::new(),
                location: String::new(),
                count: 0,
                slow: 0,
                total_ms: 0.0,
                max_ms: 0.0,
            }
        });
        if stats.connection != connection {
            connection.clone_into(&mut stats.connection);
        }
        stats.location = location;
        stats.count += 1;
        stats.slow += u64::from(slow);
        stats.total_ms += elapsed_ms;
        stats.max_ms = stats.max_ms.max(elapsed_ms);
    }

    pub(crate) fn record_work(&self, kind: WorkKind, name: String, duration_ms: f64, failed: bool) {
        let minutes = self.inner.limits.minutes;
        let mut state = self.state();

        state.totals.work += 1;
        state.totals.failed_work += u64::from(failed);

        let minute = state.minute(now_ms(), minutes);
        minute.work += 1;
        minute.failed_work += u64::from(failed);

        let key =
            if state.work.len() >= MOST_WORK && !state.work.contains_key(&(kind, name.clone())) {
                (kind, OTHER.to_owned())
            } else {
                (kind, name)
            };
        let stats = state
            .work
            .entry(key)
            .or_insert_with_key(|(kind, name)| WorkStats {
                kind: *kind,
                name: name.clone(),
                runs: 0,
                failed: 0,
                duration: Histogram::default(),
            });
        stats.runs += 1;
        stats.failed += u64::from(failed);
        stats.duration.record(duration_ms);
    }

    pub(crate) fn record_sample(&self, mut sample: Sample) {
        sample.at = now_ms();
        sample.in_flight = self.in_flight();

        let most = self.inner.limits.samples;
        let mut state = self.state();

        while state.samples.len() >= most {
            state.samples.pop_front();
        }
        state.samples.push_back(sample);
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.inner
            .state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }
}

impl State {
    fn minute(&mut self, at: u64, most: usize) -> &mut Minute {
        let start = at - at % 60_000;

        if self.minutes.back().is_none_or(|minute| minute.at != start) {
            while self.minutes.len() >= most {
                self.minutes.pop_front();
            }
            self.minutes.push_back(Minute {
                at: start,
                ..Minute::default()
            });
        }

        self.minutes.back_mut().expect("a minute was just pushed")
    }
}

/// The entry for `key`, or the one that collects the rest once the map holds `most` keys, so a
/// flood of distinct keys can't grow the map without bound.
fn entry_within<V>(
    map: &mut HashMap<String, V>,
    key: String,
    most: usize,
    create: impl FnOnce(String) -> V,
) -> &mut V {
    let key = if map.len() >= most && !map.contains_key(&key) {
        OTHER.to_owned()
    } else {
        key
    };

    map.entry(key).or_insert_with_key(|key| create(key.clone()))
}

pub(crate) fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| {
            u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
        })
}
