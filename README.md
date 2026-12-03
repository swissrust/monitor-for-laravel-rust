# Monitor for Laravel Rust

[![crates.io](https://img.shields.io/crates/v/monitor-for-laravel-rust.svg)](https://crates.io/crates/monitor-for-laravel-rust)
[![docs.rs](https://img.shields.io/docsrs/monitor-for-laravel-rust)](https://docs.rs/monitor-for-laravel-rust)
[![tests](https://github.com/swissrust/monitor-for-laravel-rust/actions/workflows/tests.yml/badge.svg)](https://github.com/swissrust/monitor-for-laravel-rust/actions/workflows/tests.yml)
[![license](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE.md)

A production monitor for [Laravel for Rust](https://github.com/laravel/rust-framework) applications.

A PHP process lives for one request. A Rust process serves requests for weeks, so the questions change: does its memory grow, does code block its threads, which routes are slow at the 99th percentile? The monitor answers them from inside the process, and it aggregates instead of recording each request, so you can leave it on.

![The monitor's dashboard](https://raw.githubusercontent.com/swissrust/monitor-for-laravel-rust/main/art/dashboard.png)

The screenshots show a release build of a small application under generated traffic, with one route that blocks, one that fails every sixth time, and one that is slow.

- [Installation](#installation)
- [What it measures](#what-it-measures)
- [The four tables](#the-four-tables)
- [Reading the dashboard](#reading-the-dashboard)
- [Prometheus](#prometheus)
- [Several processes](#several-processes)
- [Configuration](#configuration)
- [What it costs](#what-it-costs)
- [Privacy](#privacy)
- [Limits](#limits)
- [Development](#development)

## Installation

Add the crate:

```shell
cargo add monitor-for-laravel-rust
```

Register the provider in `src/app.rs`:

```rust
Application::configure()
    .with_providers(|providers| {
        providers.add(monitor::MonitorServiceProvider);
    })
```

Set a token of at least 32 characters in production, and open `/_monitor`, which asks for it:

```ini
MONITOR_TOKEN=a-long-random-string-of-32-or-more-characters
```

The endpoints take the token as a bearer token only, so it never ends up in an access log. A link can carry it after a `#`, which browsers don't send to the server: `/_monitor#token=...`.

Without a token, the dashboard answers only on your own machine: while `APP_DEBUG` is on, `APP_ENV` is `local` or `testing`, and the request was made to `localhost`, an IP address, or the host of `APP_URL`, and not by a page on another site. Everyone else gets a 404. `APP_DEBUG` alone opens nothing, since it gets left on.

An application without a database disables the default feature:

```toml
monitor-for-laravel-rust = { version = "1", default-features = false }
```

## What it measures

| | Per minute | Per route | Since the process started |
| --- | --- | --- | --- |
| Requests and 5xx responses | ✓ | ✓ | ✓ |
| Latency: p50, p95, p99, and the longest | ✓ | ✓ | |
| Time on the thread, as opposed to waiting | ✓ | ✓ | |
| Requests that held a thread too long | ✓ | ✓ | ✓ |
| Queries and time in the database | ✓ | ✓ | ✓ |

It also keeps:

- **Slow requests:** the latest 50 over `MONITOR_SLOW_REQUEST_MS`, each with its duration, time on the thread, and queries.
- **Queries by statement:** how often each ran, its average and longest time, and where your code builds it.
- **Jobs and scheduled tasks:** runs, failures, and durations by name.
- **Samples of the process**, every ten seconds: memory, alive tasks, the runtime's queue, and the scheduler delay.

Routes are counted by their pattern, such as `GET /users/{user}`, so a million users don't make a million rows.

## The four tables

### Routes

Each route's percentiles, and what a query log can't tell you: how much of the time the route held a thread. Below, `/export` spends 98% of its time on the thread and held it for 125 ms at a stretch, so it is flagged as blocking. `/reports/{report}` takes as long but waits the whole time, which is harmless.

![The routes table](https://raw.githubusercontent.com/swissrust/monitor-for-laravel-rust/main/art/routes.png)

### Slow requests

The latest requests over the limit. A slow request with almost no time on the thread and little time in the database, as here, waited for something else: an outgoing request, a lock, a sleep.

![The slow requests table](https://raw.githubusercontent.com/swissrust/monitor-for-laravel-rust/main/art/slow.png)

### Queries

Statements by the total time the database spent on them, with the line of your code that builds each. The top of this list is where an index or a cache pays off most. Here the session's own statements lead, which is what the database session driver costs.

![The queries table](https://raw.githubusercontent.com/swissrust/monitor-for-laravel-rust/main/art/queries.png)

### Jobs and tasks

Runs, failures, and durations of each job and scheduled task.

![The jobs table](https://raw.githubusercontent.com/swissrust/monitor-for-laravel-rust/main/art/work.png)

## Reading the dashboard

| You see | It means |
| --- | --- |
| Memory that climbs and never comes back | A leak: a cache without a limit, a collection that only grows. |
| Alive tasks that climb without traffic | Spawned tasks that never finish. |
| Scheduler delay above a few milliseconds | Something blocks the runtime's threads. Look at **Blocking** in the routes table. |
| A route with a high share **on the thread** | The route computes rather than waits. Move the work to `task::spawn_blocking`. |
| A high **longest hold** | One stretch of code ran that long without an `.await`, and stalled its thread's other requests. |
| p99 far above p50 | Most requests are fine and a few are not: look at the slow requests of that route. |
| Many queries per request | Likely an N+1 query. The [debugbar](https://github.com/swissrust/debugbar-for-laravel-rust) names the line. |

## Prometheus

`GET /_monitor/metrics` serves the same numbers in the Prometheus text format:

```yaml
scrape_configs:
  - job_name: app
    metrics_path: /_monitor/metrics
    authorization:
      credentials: a-long-random-string
    static_configs:
      - targets: ["app.example.com"]
```

| Metric | Type | Labels |
| --- | --- | --- |
| `laravel_http_requests_total` | counter | `route` |
| `laravel_http_request_errors_total` | counter | `route` |
| `laravel_http_request_duration_seconds` | histogram | `route` |
| `laravel_http_request_busy_seconds_total` | counter | `route` |
| `laravel_http_request_db_seconds_total` | counter | `route` |
| `laravel_http_requests_blocking_total` | counter | `route` |
| `laravel_http_requests_in_flight` | gauge | |
| `laravel_db_queries_total`, `laravel_db_slow_queries_total` | counter | |
| `laravel_work_runs_total`, `laravel_work_failures_total` | counter | `kind`, `name` |
| `laravel_work_duration_seconds` | histogram | `kind`, `name` |
| `laravel_process_resident_memory_bytes` | gauge | |
| `laravel_runtime_alive_tasks`, `laravel_runtime_queue_depth`, `laravel_runtime_workers` | gauge | |
| `laravel_runtime_scheduler_delay_seconds` | gauge | |

Every sample also carries `pid` and `role`.

## Summary

`monitor:report` prints what the monitor measured, over all processes and the time it remembers (`MONITOR_RETENTION_MINUTES`): requests, error rate, median and percentiles, queries, failed jobs, memory, and the slowest routes and queries.

```sh
laravel monitor:report
laravel monitor:report --json
```

```rust
let summary = monitor::summary().await?;

summary.error_rate();   // in percent
summary.p95_ms;
summary.slowest_routes; // by their 95th percentile
```

### By email

With `--mail`, the summary is sent to the addresses in `MONITOR_MAIL_TO`, through the framework's [notifications](https://laravel.com/rust/docs/notifications) and your application's mailer:

```ini
MONITOR_MAIL_TO=ops@example.com
MONITOR_RETENTION_MINUTES=1440
```

```rust
schedule.command("monitor:report --mail").daily_at("07:00");
```

With a retention of 1440 minutes, the summary covers a day. It covers the processes that are running when it is sent: what a process measured is gone when it restarts. `--mail-to` sends to other addresses. To notify your own `User`, write a notification in your application and build its email with `monitor::SummaryNotification::new(summary).message()`.

## Several processes

Each process measures itself. Every ten seconds it writes its snapshot to `storage/monitor`, so the server that answers the dashboard also shows the queue workers and other servers that share that directory, and serves their metrics. Pick the process in the dashboard's header.

Processes on other machines don't share a directory. Scrape each machine with Prometheus, or open each machine's dashboard.

## Configuration

| Variable | Default | |
| --- | --- | --- |
| `MONITOR_ENABLED` | `true` | Whether the monitor measures anything. |
| `MONITOR_TOKEN` | | What a visitor presents, as a bearer token. At least 32 characters. |
| `MONITOR_SAMPLE_SECONDS` | `10` | How often a process samples its memory and runtime. |
| `MONITOR_RETENTION_MINUTES` | `180` | How much history a process keeps. |
| `MONITOR_SLOW_REQUEST_MS` | `500` | Past this, a request is listed as slow. |
| `MONITOR_SLOW_QUERY_MS` | `100` | Past this, a query counts as slow. |
| `MONITOR_BLOCKING_MS` | `50` | Past this without yielding, a request counts as blocking. |
| `MONITOR_RECORD_PATHS` | `false` | Whether slow requests are listed with their path. |
| `MONITOR_STORAGE` | `monitor` | Where processes share snapshots, under the storage directory. `memory` shares nothing. |

## What it costs

Per request: two clock readings for each time the runtime polls the request, and one short lock to add the request to its minute and its route. Per query: one lock and one lookup by the statement's text. Nothing is written to disk on a request.

Memory is bounded: 180 minutes, 500 routes, 300 statements, 300 jobs, 50 slow requests, and 1,080 samples by default. Past a limit, the rest is counted together as `(other)`.

The overhead has not been benchmarked yet. Measure it in your application before you rely on a number.

## Privacy

The monitor never stores bound query values, headers, bodies, or the session. It stores route patterns, SQL with placeholders, the place in the code that builds each statement, and the names of jobs. A place inside a dependency is stored without the directory of the machine that built the binary. A request's path is stored only with `MONITOR_RECORD_PATHS=true`, and never with its query string.

## Limits

- History lives in the process's memory and ends when the process restarts. For history across deploys, scrape the Prometheus endpoint.
- A minute without work is left out, so a line in a chart connects the minutes around it.
- The connection pool's usage is not measured: the framework doesn't expose it to packages yet.
- The dashboard's routes run in the `web` group, so a scrape starts a session like any other visit.
- Percentiles are estimated from fixed buckets, as in Prometheus. They are exact to the bucket, not to the millisecond.

## Development

```shell
cargo test
cargo clippy --all-targets -- -D warnings
```

## AI agents

With [MCP for Laravel Rust](https://github.com/swissrust/mcp-for-laravel-rust) in your application, Claude Code and other agents can use the package:

```sh
cargo add mcp-for-laravel-rust
laravel mcp:install
```

| Tool | |
| --- | --- |
| `monitor_summary` | Requests, errors, response times, and the slowest routes and queries |
| `monitor_slow_requests` | The slowest recent requests |

A caller with a token of its own (`MCP_TOKENS`) needs an ability for these tools: `monitor.read` for `monitor_summary`, `monitor_slow_requests`. The owner of `MCP_TOKEN` and `mcp:serve` at the terminal may call them all.

`mcp:install` also writes a [skill](skills/monitor/SKILL.md) that tells coding agents how to use this package.

## License

Monitor for Laravel Rust is open-sourced software licensed under the [MIT license](LICENSE.md). It is a community package and is not affiliated with Laravel.
