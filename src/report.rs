//! The monitor's numbers in a few lines, to print, to mail, and to tell agents.

use std::collections::BTreeMap;

use laravel::config::Section;
use laravel::console::{Console, command};
use laravel::mail::{Address, Message};
use laravel::notification;
use laravel::notification::ReceivesMail;
use serde::{Deserialize, Serialize};

use crate::config::MonitorConfig;
use crate::histogram::Histogram;
use crate::monitor::Monitor;
use crate::snapshot::Snapshot;

/// How many routes, queries, and failing jobs a summary lists.
const LISTED: usize = 5;

/// What the application did in the time the monitor remembers, over all of its processes.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Summary {
    /// How many processes reported.
    pub processes: usize,
    /// How many minutes the numbers cover: the distinct minutes in which any process had work.
    /// Each process keeps `MONITOR_RETENTION_MINUTES` of its own, so across processes it can be more.
    pub minutes: usize,
    /// How many requests were answered.
    pub requests: u64,
    /// How many of them with a server error.
    pub errors: u64,
    /// The duration half of the requests stayed under, in milliseconds.
    pub p50_ms: f64,
    /// The duration 95 of 100 requests stayed under.
    pub p95_ms: f64,
    /// The duration 99 of 100 requests stayed under.
    pub p99_ms: f64,
    /// How many requests held a worker thread for longer than `MONITOR_BLOCKING_MS` at a time.
    pub blocking: u64,
    /// How many database queries ran.
    pub queries: u64,
    /// How many jobs and scheduled tasks ran.
    pub work: u64,
    /// How many of them failed.
    pub failed_work: u64,
    /// The most memory a process used, in bytes.
    pub peak_memory_bytes: u64,
    /// The routes whose requests took the longest, since their processes started.
    pub slowest_routes: Vec<RouteLine>,
    /// The queries that took the longest, since their processes started.
    pub slowest_queries: Vec<QueryLine>,
    /// The jobs and scheduled tasks that failed, since their processes started.
    pub failing_work: Vec<WorkLine>,
}

/// A route in a [`Summary`].
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct RouteLine {
    /// The route, such as `GET /posts/{post}`.
    pub route: String,
    /// How many requests it answered.
    pub requests: u64,
    /// How many of them with a server error.
    pub errors: u64,
    /// The duration 95 of 100 of its requests stayed under, in milliseconds.
    pub p95_ms: f64,
}

/// A query in a [`Summary`].
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct QueryLine {
    /// The query, without its values.
    pub sql: String,
    /// Where it was sent from.
    pub location: String,
    /// How many times it ran.
    pub count: u64,
    /// Its longest run, in milliseconds.
    pub max_ms: f64,
}

/// A job or scheduled task in a [`Summary`].
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct WorkLine {
    /// Its name.
    pub name: String,
    /// How many times it ran.
    pub runs: u64,
    /// How many times it failed.
    pub failed: u64,
}

impl Summary {
    /// The summary of the snapshots of every process.
    pub fn of(snapshots: &[Snapshot]) -> Self {
        let mut summary = Self {
            processes: snapshots.len(),
            ..Self::default()
        };
        let mut durations = Histogram::default();
        let mut minutes = BTreeMap::new();
        let mut routes: BTreeMap<&str, (RouteLine, Histogram)> = BTreeMap::new();
        let mut queries: BTreeMap<(&str, &str), QueryLine> = BTreeMap::new();
        let mut work: BTreeMap<&str, WorkLine> = BTreeMap::new();

        for snapshot in snapshots {
            for minute in &snapshot.minutes {
                minutes.insert(minute.at, ());
                summary.requests += minute.requests;
                summary.errors += minute.errors;
                summary.blocking += minute.blocking;
                summary.queries += minute.queries;
                summary.work += minute.work;
                summary.failed_work += minute.failed_work;
                durations.merge(&minute.duration);
            }
            for sample in &snapshot.samples {
                summary.peak_memory_bytes = summary
                    .peak_memory_bytes
                    .max(sample.memory_bytes.unwrap_or(0));
            }
            for route in &snapshot.routes {
                let (line, histogram) = routes.entry(&route.route).or_default();
                line.route.clone_from(&route.route);
                line.requests += route.requests;
                line.errors += route.errors;
                histogram.merge(&route.duration);
            }
            for query in &snapshot.queries {
                let line = queries.entry((&query.sql, &query.location)).or_default();
                line.sql.clone_from(&query.sql);
                line.location.clone_from(&query.location);
                line.count += query.count;
                line.max_ms = line.max_ms.max(query.max_ms);
            }
            for job in snapshot.work.iter().filter(|job| job.failed > 0) {
                let line = work.entry(&job.name).or_default();
                line.name.clone_from(&job.name);
                line.runs += job.runs;
                line.failed += job.failed;
            }
        }

        summary.minutes = minutes.len();
        summary.p50_ms = durations.quantile(0.5);
        summary.p95_ms = durations.quantile(0.95);
        summary.p99_ms = durations.quantile(0.99);

        summary.slowest_routes = routes
            .into_values()
            .map(|(line, histogram)| RouteLine {
                p95_ms: histogram.quantile(0.95),
                ..line
            })
            .collect();
        summary
            .slowest_routes
            .sort_by(|a, b| b.p95_ms.total_cmp(&a.p95_ms));
        summary.slowest_routes.truncate(LISTED);

        summary.slowest_queries = queries.into_values().collect();
        summary
            .slowest_queries
            .sort_by(|a, b| b.max_ms.total_cmp(&a.max_ms));
        summary.slowest_queries.truncate(LISTED);

        summary.failing_work = work.into_values().collect();
        summary
            .failing_work
            .sort_by_key(|job| std::cmp::Reverse(job.failed));
        summary.failing_work.truncate(LISTED);

        summary
    }

    /// The share of requests that were answered with a server error, in percent.
    pub fn error_rate(&self) -> f64 {
        match self.requests {
            0 => 0.0,
            requests => self.errors as f64 * 100.0 / requests as f64,
        }
    }

    fn lines(&self) -> Vec<(String, &'static str)> {
        vec![
            (self.requests.to_string(), "requests"),
            (
                format!("{} ({:.2} %)", self.errors, self.error_rate()),
                "server errors",
            ),
            (format!("{:.0} ms", self.p50_ms), "median duration"),
            (format!("{:.0} ms", self.p95_ms), "95th percentile"),
            (format!("{:.0} ms", self.p99_ms), "99th percentile"),
            (
                self.blocking.to_string(),
                "requests that blocked a worker thread",
            ),
            (self.queries.to_string(), "database queries"),
            (
                format!("{} of {}", self.failed_work, self.work),
                "jobs and scheduled tasks failed",
            ),
            (
                format!("{:.0} MB", self.peak_memory_bytes as f64 / 1_048_576.0),
                "most memory of a process",
            ),
        ]
    }

    fn span(&self) -> String {
        format!(
            "the last {} minutes, {} processes",
            self.minutes, self.processes
        )
    }
}

/// The summary of every process that reports to this machine's monitor.
///
/// # Errors
///
/// Fails when the monitor is turned off or [`crate::MonitorServiceProvider`] isn't registered.
pub async fn summary() -> laravel::Result<Summary> {
    let monitor = laravel::container::resolve::<Monitor>().await?;

    Ok(Summary::of(
        &crate::dashboard::every_process(&monitor).await?,
    ))
}

/// Someone who receives the summary by email.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Recipient {
    /// The email address.
    pub email: String,
}

impl Recipient {
    /// A recipient with an email address.
    pub fn new(email: impl Into<String>) -> Self {
        Self {
            email: email.into(),
        }
    }
}

impl ReceivesMail for Recipient {
    fn mail_address(&self) -> Option<Address> {
        Some(Address::new(&self.email))
    }
}

/// A summary as a notification, for [`Recipient`]s.
///
/// To notify a type of your own, such as your `User`, write a notification in your application
/// and build its email with [`SummaryNotification::message`].
#[derive(Debug, Clone)]
pub struct SummaryNotification {
    /// The numbers.
    pub summary: Summary,
    /// The application's name, for the subject. The default is `APP_NAME`.
    pub application: String,
}

impl SummaryNotification {
    /// A notification about this application.
    pub fn new(summary: Summary) -> Self {
        Self {
            summary,
            application: laravel::config::config().app.name.clone(),
        }
    }

    /// The summary as an email, with a text and an HTML body. It has no recipient yet.
    pub fn message(&self) -> Message {
        Message::new()
            .subject(self.subject())
            .text(self.text())
            .html(self.html())
    }

    fn subject(&self) -> String {
        let summary = &self.summary;

        format!(
            "[{}] Monitor: {} requests, {:.2} % errors, p95 {:.0} ms",
            self.application,
            summary.requests,
            summary.error_rate(),
            summary.p95_ms
        )
    }

    fn text(&self) -> String {
        let summary = &self.summary;
        let mut text = format!("{}\n\n", capitalized(&summary.span()));

        for (value, label) in summary.lines() {
            text.push_str(&format!("{value:>18}  {label}\n"));
        }
        if !summary.slowest_routes.is_empty() {
            text.push_str("\nSlowest routes (95th percentile)\n\n");
            for route in &summary.slowest_routes {
                text.push_str(&format!(
                    "{:>15.0} ms  {} ({} requests, {} errors)\n",
                    route.p95_ms, route.route, route.requests, route.errors
                ));
            }
        }
        if !summary.slowest_queries.is_empty() {
            text.push_str("\nSlowest queries (longest run)\n\n");
            for query in &summary.slowest_queries {
                text.push_str(&format!(
                    "{:>15.0} ms  {} ({}x, {})\n",
                    query.max_ms, query.sql, query.count, query.location
                ));
            }
        }
        if !summary.failing_work.is_empty() {
            text.push_str("\nFailing jobs and scheduled tasks\n\n");
            for job in &summary.failing_work {
                text.push_str(&format!(
                    "{:>18}  {} (of {} runs)\n",
                    job.failed, job.name, job.runs
                ));
            }
        }

        text
    }

    fn html(&self) -> String {
        let summary = &self.summary;
        let cell = "padding:6px 14px 6px 0;border-bottom:1px solid #d1d9e0";
        let heading = "font-size:13px;letter-spacing:.06em;text-transform:uppercase;color:#59636e;margin:28px 0 12px";
        let mut html = format!(
            "<div style=\"font-family:-apple-system,'Segoe UI',Helvetica,Arial,sans-serif;font-size:15px;line-height:1.5;color:#1f2328;max-width:720px\">\
             <p style=\"font-size:17px;margin:0 0 20px\"><strong>{}</strong></p><table style=\"border-collapse:collapse\">",
            escaped(&capitalized(&summary.span()))
        );
        for (value, label) in summary.lines() {
            html.push_str(&format!(
                "<tr><td style=\"{cell};text-align:right\"><strong>{}</strong></td><td style=\"{cell}\">{label}</td></tr>",
                escaped(&value)
            ));
        }
        html.push_str("</table>");

        let mut section = |title: &str, rows: Vec<(String, String)>| {
            if rows.is_empty() {
                return;
            }
            html.push_str(&format!(
                "<h2 style=\"{heading}\">{title}</h2><table style=\"border-collapse:collapse\">"
            ));
            for (value, what) in rows {
                html.push_str(&format!(
                    "<tr><td style=\"{cell};text-align:right;white-space:nowrap\">{}</td><td style=\"{cell};font-family:ui-monospace,Menlo,monospace;font-size:13px\">{}</td></tr>",
                    escaped(&value),
                    escaped(&what)
                ));
            }
            html.push_str("</table>");
        };
        section(
            "Slowest routes (95th percentile)",
            summary
                .slowest_routes
                .iter()
                .map(|route| (format!("{:.0} ms", route.p95_ms), route.route.clone()))
                .collect(),
        );
        section(
            "Slowest queries (longest run)",
            summary
                .slowest_queries
                .iter()
                .map(|query| (format!("{:.0} ms", query.max_ms), query.sql.clone()))
                .collect(),
        );
        section(
            "Failing jobs and scheduled tasks",
            summary
                .failing_work
                .iter()
                .map(|job| (format!("{} of {}", job.failed, job.runs), job.name.clone()))
                .collect(),
        );

        html.push_str("</div>");
        html
    }
}

#[notification]
impl SummaryNotification {
    fn mail(&self, _recipient: &Recipient) -> Message {
        self.message()
    }
}

/// Show what the monitor measured, or send it by email
#[command("monitor:report")]
pub async fn report(
    /// Print the summary as JSON.
    #[arg(long)]
    json: bool,
    /// Also send the summary by email, to the addresses in MONITOR_MAIL_TO.
    #[arg(long)]
    mail: bool,
    /// Send the summary to these addresses instead, separated by commas.
    #[arg(long)]
    mail_to: Option<String>,
    config: Section<MonitorConfig>,
    console: &mut Console,
) -> laravel::Result<u8> {
    let summary = summary().await?;

    if json {
        console.line(serde_json::to_string_pretty(&summary).unwrap_or_default());
    } else {
        console.line(capitalized(&summary.span()));
        console.new_line();
        let rows: Vec<[String; 2]> = summary
            .lines()
            .into_iter()
            .map(|(value, label)| [value, label.to_owned()])
            .collect();
        console.table(["", ""], rows);
        if !summary.slowest_routes.is_empty() {
            console.new_line();
            let rows: Vec<[String; 3]> = summary
                .slowest_routes
                .iter()
                .map(|route| {
                    [
                        format!("{:.0} ms", route.p95_ms),
                        route.route.clone(),
                        route.requests.to_string(),
                    ]
                })
                .collect();
            console.table(["95th percentile", "Route", "Requests"], rows);
        }
    }

    if mail || mail_to.is_some() {
        let addresses = mail_to
            .or_else(|| config.mail_to.clone())
            .unwrap_or_default();
        let recipients: Vec<Recipient> = addresses
            .split(',')
            .map(str::trim)
            .filter(|address| !address.is_empty())
            .map(Recipient::new)
            .collect();
        if recipients.is_empty() {
            console.error(
                "There is nobody to send the summary to. Set MONITOR_MAIL_TO, or pass --mail-to.",
            );
            return Ok(1);
        }

        laravel::notification::to(&recipients)
            .send(SummaryNotification::new(summary))
            .await?;
        console.success(format!(
            "The summary was sent to {} address(es).",
            recipients.len()
        ));
    }

    Ok(0)
}

fn capitalized(text: &str) -> String {
    let mut characters = text.chars();

    characters.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(characters).collect()
    })
}

fn escaped(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}
