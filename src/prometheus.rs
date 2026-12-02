use std::fmt::Write;

use crate::histogram::{BOUNDS_MS, Histogram};
use crate::snapshot::{Snapshot, WorkKind};

/// The snapshots in the Prometheus text format, each sample labeled with its process.
pub(crate) fn render(snapshots: &[Snapshot]) -> String {
    let mut page = Page::default();

    for snapshot in snapshots {
        let process = format!(
            r#"pid="{}",role="{}""#,
            snapshot.process.pid,
            escaped(&snapshot.process.role)
        );

        page.gauge(
            "laravel_http_requests_in_flight",
            "Requests being handled.",
            &process,
            snapshot.in_flight as f64,
        );
        page.counter(
            "laravel_db_queries_total",
            "Queries run.",
            &process,
            snapshot.totals.queries as f64,
        );
        page.counter(
            "laravel_db_slow_queries_total",
            "Queries over the slow limit.",
            &process,
            snapshot.totals.slow_queries as f64,
        );
        page.gauge(
            "laravel_process_start_time_seconds",
            "When the process started.",
            &process,
            snapshot.process.started_at as f64 / 1000.0,
        );

        for route in &snapshot.routes {
            let labels = format!(r#"{process},route="{}""#, escaped(&route.route));

            page.counter(
                "laravel_http_requests_total",
                "Requests finished.",
                &labels,
                route.requests as f64,
            );
            page.counter(
                "laravel_http_request_errors_total",
                "Requests answered with a 5xx status.",
                &labels,
                route.errors as f64,
            );
            page.counter(
                "laravel_http_requests_blocking_total",
                "Requests that held a thread past the blocking limit.",
                &labels,
                route.blocking as f64,
            );
            page.counter(
                "laravel_http_request_busy_seconds_total",
                "Time requests held a thread.",
                &labels,
                route.busy_ms / 1000.0,
            );
            page.counter(
                "laravel_http_request_db_seconds_total",
                "Time the database worked for requests.",
                &labels,
                route.db_ms / 1000.0,
            );
            page.histogram(
                "laravel_http_request_duration_seconds",
                "How long requests took.",
                &labels,
                &route.duration,
            );
        }

        for work in &snapshot.work {
            let kind = match work.kind {
                WorkKind::Job => "job",
                WorkKind::ScheduledTask => "scheduled_task",
            };
            let labels = format!(r#"{process},kind="{kind}",name="{}""#, escaped(&work.name));

            page.counter(
                "laravel_work_runs_total",
                "Jobs and scheduled tasks finished.",
                &labels,
                work.runs as f64,
            );
            page.counter(
                "laravel_work_failures_total",
                "Jobs and scheduled tasks that failed.",
                &labels,
                work.failed as f64,
            );
            page.histogram(
                "laravel_work_duration_seconds",
                "How long jobs and scheduled tasks took.",
                &labels,
                &work.duration,
            );
        }

        if let Some(sample) = snapshot.samples.last() {
            if let Some(bytes) = sample.memory_bytes {
                page.gauge(
                    "laravel_process_resident_memory_bytes",
                    "Memory held in RAM.",
                    &process,
                    bytes as f64,
                );
            }
            page.gauge(
                "laravel_runtime_alive_tasks",
                "Tasks alive on the runtime.",
                &process,
                sample.alive_tasks as f64,
            );
            page.gauge(
                "laravel_runtime_queue_depth",
                "Tasks waiting for a free thread.",
                &process,
                sample.queue_depth as f64,
            );
            page.gauge(
                "laravel_runtime_workers",
                "Threads the runtime runs tasks on.",
                &process,
                sample.workers as f64,
            );
            page.gauge(
                "laravel_runtime_scheduler_delay_seconds",
                "How long a new task waited for a thread.",
                &process,
                sample.scheduler_delay_ms / 1000.0,
            );
        }
    }

    page.text
}

/// A metric's samples must follow its `# TYPE` line together, so each metric gathers its own lines.
#[derive(Default)]
struct Page {
    text: String,
    metrics: Vec<(String, String)>,
}

impl Page {
    fn gauge(&mut self, name: &str, help: &str, labels: &str, value: f64) {
        self.sample(name, "gauge", help, &format!("{name}{{{labels}}} {value}"));
    }

    fn counter(&mut self, name: &str, help: &str, labels: &str, value: f64) {
        self.sample(
            name,
            "counter",
            help,
            &format!("{name}{{{labels}}} {value}"),
        );
    }

    fn histogram(&mut self, name: &str, help: &str, labels: &str, histogram: &Histogram) {
        let mut lines = String::new();
        let mut cumulative = 0;

        for (count, bound) in histogram.counts.iter().zip(BOUNDS_MS) {
            cumulative += count;
            let _ = writeln!(
                lines,
                r#"{name}_bucket{{{labels},le="{}"}} {cumulative}"#,
                bound / 1000.0
            );
        }
        let _ = writeln!(
            lines,
            r#"{name}_bucket{{{labels},le="+Inf"}} {}"#,
            histogram.count()
        );
        let _ = writeln!(
            lines,
            "{name}_sum{{{labels}}} {}",
            histogram.sum_ms / 1000.0
        );
        let _ = write!(lines, "{name}_count{{{labels}}} {}", histogram.count());

        self.sample(name, "histogram", help, &lines);
    }

    fn sample(&mut self, name: &str, kind: &str, help: &str, lines: &str) {
        let index = match self.metrics.iter().position(|(known, _)| known == name) {
            Some(index) => index,
            None => {
                self.metrics.push((
                    name.to_owned(),
                    format!("# HELP {name} {help}\n# TYPE {name} {kind}\n"),
                ));
                self.metrics.len() - 1
            }
        };

        let _ = writeln!(self.metrics[index].1, "{lines}");
        self.text = self.metrics.iter().map(|(_, text)| text.as_str()).collect();
    }
}

fn escaped(label: &str) -> String {
    label
        .replace('\\', r"\\")
        .replace('"', r#"\""#)
        .replace('\n', r"\n")
}
