use laravel::config::Section;

/// The monitor's configuration, read from the `MONITOR_*` environment variables.
#[derive(Clone, Section)]
pub struct MonitorConfig {
    /// Whether the monitor measures anything.
    #[env("MONITOR_ENABLED", default = true)]
    pub enabled: bool,
    /// What a visitor presents to read the dashboard and its endpoints, as a bearer token. At
    /// least 32 characters; a shorter one is ignored. Without one, they answer only on
    /// the developer's own machine.
    #[env("MONITOR_TOKEN")]
    pub token: Option<String>,
    /// How often each process samples its memory and runtime, in seconds.
    #[env("MONITOR_SAMPLE_SECONDS", default = 10)]
    pub sample_seconds: u64,
    /// How many minutes of history each process keeps.
    #[env("MONITOR_RETENTION_MINUTES", default = 180)]
    pub retention_minutes: usize,
    /// How long a request may take before the monitor lists it as slow.
    #[env("MONITOR_SLOW_REQUEST_MS", default = 500)]
    pub slow_request_ms: u64,
    /// How long a query may take before the monitor counts it as slow.
    #[env("MONITOR_SLOW_QUERY_MS", default = 100)]
    pub slow_query_ms: u64,
    /// How long a request may hold its thread without yielding before the monitor counts it as
    /// blocking.
    #[env("MONITOR_BLOCKING_MS", default = 50)]
    pub blocking_ms: u64,
    /// Whether slow requests are listed with their path. Off by default, because a path may hold
    /// a token or a person's ID; the route's pattern is always listed.
    #[env("MONITOR_RECORD_PATHS", default = false)]
    pub record_paths: bool,
    /// Where processes share their snapshots, relative to the storage directory. `memory` shares
    /// nothing, which is also what tests do when this is unset.
    #[env("MONITOR_STORAGE")]
    pub storage: Option<String>,
    /// Who receives the summary by email when `monitor:report` runs with `--mail`: one or more
    /// addresses, separated by commas.
    #[env("MONITOR_MAIL_TO")]
    pub mail_to: Option<String>,
}

/// The fewest characters a token may have. A short one can be guessed by trying.
pub(crate) const SHORTEST_TOKEN: usize = 32;

impl MonitorConfig {
    /// The token, when it is long enough to be one.
    pub(crate) fn usable_token(&self) -> Option<&str> {
        self.token
            .as_deref()
            .map(str::trim)
            .filter(|token| token.len() >= SHORTEST_TOKEN)
    }
}

/// The configuration holds secrets, so its debug form names none of its values.
impl std::fmt::Debug for MonitorConfig {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("MonitorConfig")
            .finish_non_exhaustive()
    }
}
