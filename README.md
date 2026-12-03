# Monitor for Laravel Rust

[![crates.io](https://img.shields.io/crates/v/monitor-for-laravel-rust.svg)](https://crates.io/crates/monitor-for-laravel-rust)
[![docs.rs](https://img.shields.io/docsrs/monitor-for-laravel-rust)](https://docs.rs/monitor-for-laravel-rust)
[![tests](https://github.com/swissrust/monitor-for-laravel-rust/actions/workflows/tests.yml/badge.svg)](https://github.com/swissrust/monitor-for-laravel-rust/actions/workflows/tests.yml)
[![license](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE.md)

A production monitor for [Laravel for Rust](https://github.com/laravel/rust-framework) applications.

A PHP process lives for one request. A Rust process serves requests for weeks, so the questions change: does its memory grow, does code block its threads, which routes are slow at the 99th percentile? The monitor answers them from inside the process, and it aggregates instead of recording each request, so you can leave it on.

![The monitor's dashboard](https://raw.githubusercontent.com/swissrust/monitor-for-laravel-rust/main/art/dashboard.png)

The screenshots show a release build of a small application under generated traffic, with one route that blocks, one that fails every sixth time, and one that is slow.

Register the provider, and the monitor measures every request, query, job, and scheduled task of the process. Ask for the numbers at any time, or have them mailed each morning:

```rust
// src/app.rs
providers.add(monitor::MonitorServiceProvider);

// Where you define your schedule, with MONITOR_MAIL_TO=ops@shop.example
// and MONITOR_RETENTION_MINUTES=1440
schedule.command("monitor:report --mail").daily_at("07:00");
```

```text
Subject: [Shop] Monitor: 48210 requests, 0.12 % errors, p95 132 ms

The last 1440 minutes, 3 processes

             48210  requests
       58 (0.12 %)  server errors
             21 ms  median duration
            132 ms  95th percentile
            260 ms  99th percentile
                37  requests that blocked a worker thread
            204878  database queries
          2 of 318  jobs and scheduled tasks failed
            142 MB  most memory of a process

Slowest routes (95th percentile)

           2288 ms  GET /export (37 requests, 0 errors)
            450 ms  GET /reports/{report} (1204 requests, 3 errors)
            227 ms  POST /checkout (2140 requests, 55 errors)
            101 ms  GET /orders/{order} (9310 requests, 0 errors)
             84 ms  GET /search (5200 requests, 0 errors)

Slowest queries (longest run)

           1310 ms  SELECT * FROM line_items WHERE created_at >= ? ORDER BY order_id (37x, src/http/handlers/export.rs:31:10)
            213 ms  SELECT product_id, SUM(quantity) FROM line_items GROUP BY product_id (1204x, src/http/handlers/reports.rs:44:14)
             61 ms  SELECT id, name FROM products WHERE name LIKE ? (5200x, src/http/handlers/search.rs:19:10)
             38 ms  select `total` from `orders` where `id` = ? limit 1 (9310x, src/http/handlers/orders.rs:24:74)
             10 ms  select `stock` from `products` where `id` = ? limit 1 (18319x, src/http/handlers/products.rs:15:78)

Failing jobs and scheduled tasks

                 2  app::jobs::SendReceipt (of 264 runs)
```

Here the median is fine and `GET /export` is not. It has 37 requests, and 37 requests blocked a thread: the dashboard's routes table confirms that they are the same, and tells whether the route computes or waits. The email also names the query to look at, and the job that failed. Each list holds at most five lines.

What you gain over an access log and a look at `top`:

- **Blocked threads are counted.** A handler that computes for a tenth of a second without an `.await` stalls every other request on its worker thread. No log line says so; the monitor names the route.
- **Percentiles per route**, by the route's pattern, so the slow one in a hundred requests is not hidden in an average.
- **Memory and tasks over hours**, which is the only way to see a leak before the process is killed.
- **One provider, no agent, no second service.** The numbers live in the process, and `/_monitor/metrics` hands them to Prometheus if you run one.

The monitor aggregates: it tells you that `GET /export` is slow, not what one slow request did. Pick by the question you have:

| Your question | Package | Where it runs |
| --- | --- | --- |
| Why is the page I am working on slow, and which line is it? | [Debugbar](https://github.com/swissrust/debugbar-for-laravel-rust) | Development: one request in depth |
| What did the application do at about three, and why did that job fail? | [Mini Scope](https://github.com/swissrust/mini-scope-for-laravel-rust) | Development and production: every request, job, and command of the last 24 hours |
| Is the application getting slower, blocking its threads, or leaking memory? | **Monitor** | Production: numbers per minute and per route |
| How many people visit, from where, and which pages do they read? | [Analytics](https://github.com/swissrust/analytics-for-laravel-rust) | Production: visitors, not requests |

- [Installation](#installation)
- [What it measures](#what-it-measures)
- [The four tables](#the-four-tables)
- [Reading the dashboard](#reading-the-dashboard)
- [Prometheus](#prometheus)
- [Summary](#summary): [by email](#by-email)
- [Several processes](#several-processes)
- [Configuration](#configuration)
- [What it costs](#what-it-costs)
- [Privacy](#privacy)
- [Limits](#limits)
- [Development](#development)
- [AI agents](#ai-agents)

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

`GET /_monitor/metrics` serves the same numbers in the Prometheus text format. The credentials are your `MONITOR_TOKEN`:

```yaml
scrape_configs:
  - job_name: app
    metrics_path: /_monitor/metrics
    authorization:
      credentials: a-long-random-string-of-32-or-more-characters
    static_configs:
      - targets: ["app.example.com"]
```

The answer, shortened to one route and two of its metrics:

```text
# HELP laravel_http_requests_blocking_total Requests that held a thread past the blocking limit.
# TYPE laravel_http_requests_blocking_total counter
laravel_http_requests_blocking_total{pid="4182",role="server",route="GET /export"} 37
# HELP laravel_http_request_duration_seconds How long requests took.
# TYPE laravel_http_request_duration_seconds histogram
laravel_http_request_duration_seconds_bucket{pid="4182",role="server",route="GET /export",le="1"} 0
laravel_http_request_duration_seconds_bucket{pid="4182",role="server",route="GET /export",le="2.5"} 37
laravel_http_request_duration_seconds_bucket{pid="4182",role="server",route="GET /export",le="+Inf"} 37
laravel_http_request_duration_seconds_sum{pid="4182",role="server",route="GET /export"} 58.86633416379707
laravel_http_request_duration_seconds_count{pid="4182",role="server",route="GET /export"} 37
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
| `laravel_process_resident_memory_bytes`, `laravel_process_start_time_seconds` | gauge | |
| `laravel_runtime_alive_tasks`, `laravel_runtime_queue_depth`, `laravel_runtime_workers` | gauge | |
| `laravel_runtime_scheduler_delay_seconds` | gauge | |

Every sample also carries `pid` and `role`. The role is `server`, `worker <connection>:<queues>`, or `command <name>`. A histogram has a bucket for each of 0.001, 0.0025, 0.005, 0.01, 0.025, 0.05, 0.1, 0.25, 0.5, 1, 2.5, 5, and 10 seconds, and `+Inf`.

## Summary

`monitor:report` prints what the monitor measured, over all processes and the time it remembers (`MONITOR_RETENTION_MINUTES`): requests, error rate, median and percentiles, queries, failed jobs, memory, and the five slowest routes. `--json` prints the same numbers as JSON instead, with the slowest queries and the failing jobs.

```sh
laravel monitor:report
laravel monitor:report --json
```

```text
The last 1440 minutes, 3 processes

┌─────────────┬───────────────────────────────────────┐
│             ┆                                       │
╞═════════════╪═══════════════════════════════════════╡
│ 48210       ┆ requests                              │
│ 58 (0.12 %) ┆ server errors                         │
│ 21 ms       ┆ median duration                       │
│ 132 ms      ┆ 95th percentile                       │
│ 260 ms      ┆ 99th percentile                       │
│ 37          ┆ requests that blocked a worker thread │
│ 204878      ┆ database queries                      │
│ 2 of 318    ┆ jobs and scheduled tasks failed       │
│ 142 MB      ┆ most memory of a process              │
└─────────────┴───────────────────────────────────────┘

┌─────────────────┬───────────────────────┬──────────┐
│ 95th percentile ┆ Route                 ┆ Requests │
╞═════════════════╪═══════════════════════╪══════════╡
│ 2288 ms         ┆ GET /export           ┆ 37       │
│ 450 ms          ┆ GET /reports/{report} ┆ 1204     │
│ 227 ms          ┆ POST /checkout        ┆ 2140     │
│ 101 ms          ┆ GET /orders/{order}   ┆ 9310     │
│ 84 ms           ┆ GET /search           ┆ 5200     │
└─────────────────┴───────────────────────┴──────────┘
```

The first line counts the minutes in which a process had work, and the processes that report. The process that runs the command is one of them. The totals are of those minutes. The routes, queries, and jobs are counted since each process started.

The same summary in your code:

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

A process keeps the last `MONITOR_RETENTION_MINUTES` minutes in which it had work. With 1440, the summary covers a day of a process that is busy every minute, and reaches further back for one that is idle at times. It covers the processes that are running when it is sent: what a process measured is gone when it restarts. `--mail-to a@example.com,b@example.com` sends to other addresses. With nobody to send to, the command exits with 1.

With `MONITOR_ENABLED=false` the command doesn't exist, and an application that schedules it doesn't start. Take the line out of the schedule first. To notify your own `User`, write a notification in your application and build its email with `monitor::SummaryNotification::new(summary).message()`.

## Several processes

Each process measures itself. Every ten seconds it writes its snapshot to `storage/monitor`, so the server that answers the dashboard also shows the queue workers and other servers that share that directory, and serves their metrics. Pick the process in the dashboard's header.

Processes on other machines don't share a directory. Scrape each machine with Prometheus, or open each machine's dashboard.

## Configuration

| Variable | Default | |
| --- | --- | --- |
| `MONITOR_ENABLED` | `true` | Whether the monitor measures anything. Off, it registers nothing: no routes, no command. |
| `MONITOR_TOKEN` | | What a visitor presents, as a bearer token. At least 32 characters: a shorter one is ignored, with a warning in the log. |
| `MONITOR_SAMPLE_SECONDS` | `10` | How often a process samples its memory and runtime. |
| `MONITOR_RETENTION_MINUTES` | `180` | How many minutes with work a process keeps. |
| `MONITOR_SLOW_REQUEST_MS` | `500` | Past this, a request is listed as slow. |
| `MONITOR_SLOW_QUERY_MS` | `100` | Past this, a query counts as slow. |
| `MONITOR_BLOCKING_MS` | `50` | Past this without yielding, a request counts as blocking. |
| `MONITOR_RECORD_PATHS` | `false` | Whether slow requests are listed with their path. |
| `MONITOR_STORAGE` | `monitor` | Where processes share snapshots, under the storage directory. `memory` shares nothing. |
| `MONITOR_MAIL_TO` | | Who gets the summary of `monitor:report --mail`: addresses, separated by commas. |

## What it costs

Per request: two clock readings for each time the runtime polls the request, and one short lock to add the request to its minute and its route. Per query: one lock and one lookup by the statement's text. Nothing is written to disk on a request.

Memory is bounded: 180 minutes, 500 routes, 300 statements, 300 jobs, 50 slow requests, and 1,080 samples by default. Past 500 routes, 300 statements, or 300 jobs, the rest is counted together as `(other)`. Of minutes, slow requests, and samples, the oldest go first.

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
| `monitor_slow_requests` | The slowest recent requests, each with its time on the thread and in the database. Takes a `limit` |

Asked *why is the application slow?*, an agent reads `monitor_summary` for the route with the highest 95th percentile, then `monitor_slow_requests` to tell whether that route's requests computed, queried, or waited.

A caller with a token of its own (`MCP_TOKENS`) needs an ability for these tools: `monitor.read` for `monitor_summary`, `monitor_slow_requests`. The owner of `MCP_TOKEN` and `mcp:serve` at the terminal may call them all.

`mcp:install` also writes a [skill](skills/monitor/SKILL.md) that tells coding agents how to use this package.

## License

Monitor for Laravel Rust is open-sourced software licensed under the [MIT license](LICENSE.md). It is a community package and is not affiliated with Laravel.
