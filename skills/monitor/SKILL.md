---
name: monitor
description: Reads how a Laravel for Rust application performs in production with the monitor-for-laravel-rust package, which measures requests, error rate, latency percentiles per route, slow requests and queries, handlers that block a worker thread, failed jobs and scheduled tasks, and memory. Use when the user says the application or a route is slow, asks for the error rate, p95 or p99, suspects a memory leak or blocking code, wants to know which query or job costs the most, or wants to set up the /_monitor dashboard, a Prometheus scrape, or a daily performance email.
---

# Monitor

The monitor aggregates what every request, query, job, and scheduled task of the process cost. It keeps numbers per minute and per route, not single requests, so it stays on in production. History is in memory: it reaches back `MONITOR_RETENTION_MINUTES` and ends when the process restarts.

Reach for it when the question is about the application over time: which route is slow, how many requests fail, whether memory grows. It is the wrong tool for:

- what one request did (its queries, log lines, error): Mini Scope, if installed, or the debugbar in development;
- a number of your own, such as orders per hour: the monitor has no API to record custom metrics;
- visitors and page views: the analytics package.

## Setup

```rust
// src/app.rs
Application::configure()
    .with_providers(|providers| {
        providers.add(monitor::MonitorServiceProvider);
    })
```

```ini
MONITOR_TOKEN=<at least 32 random characters, from `openssl rand -hex 32`>
```

The provider adds the middleware, the query listener, and the routes itself. Don't register `monitor::middleware::*` by hand. An application without a database needs `default-features = false`.

## Reading the numbers

| Where | What |
| --- | --- |
| `monitor_summary` (MCP) | `requests`, `errors`, `p50_ms`, `p95_ms`, `p99_ms`, the five slowest routes and queries, failing jobs |
| `monitor_slow_requests` (MCP, optional `limit`, 20 by default) | `count` and `requests`, the slowest first: requests over `MONITOR_SLOW_REQUEST_MS`, each with `route`, `status`, `duration_ms`, `busy_ms`, `longest_poll_ms`, `queries`, `db_ms` |
| `laravel monitor:report` | The summary in the terminal. `--json` prints the same fields as `monitor_summary` |
| `GET /_monitor/data` | Every process's full snapshot as JSON: `minutes`, `routes`, `slow_requests`, `queries`, `work`, `samples` |
| `GET /_monitor/metrics` | The same in the Prometheus text format |
| `/_monitor` | The dashboard, for a person |

The MCP tools exist when the application has `mcp-for-laravel-rust`; a caller with its own token needs the ability `monitor.read`. The two HTTP endpoints take `Authorization: Bearer $MONITOR_TOKEN`. Without a token they answer only when `APP_DEBUG=true`, `APP_ENV` is `local` or `testing`, and the request goes to `localhost`, an IP address, or the host of `APP_URL`. Everyone else gets a 404.

In code:

```rust
let summary = monitor::summary().await?;

if summary.error_rate() > 1.0 || summary.p95_ms > 500.0 {
    tracing::warn!(p95_ms = summary.p95_ms, errors = summary.errors, "the application is slow or failing");
}
for route in &summary.slowest_routes {
    println!("{} {:.0} ms ({} requests)", route.route, route.p95_ms, route.requests);
}
```

`Summary` also has `processes`, `minutes`, `requests`, `p50_ms`, `p99_ms`, `blocking`, `queries`, `work`, `failed_work`, `peak_memory_bytes`, `slowest_queries` (`sql`, `location`, `count`, `max_ms`), and `failing_work` (`name`, `runs`, `failed`). `minutes` counts the minutes in which a process had work, not the time since the first. `processes` includes the one that asks. The error rate is the method `error_rate()`, not a field of the JSON. A handler may inject `Inject<monitor::Monitor>` and call `.snapshot()` for this process's raw numbers.

## Answering "why is it slow"

1. Call `monitor_summary`. Compare `p95_ms` with `p50_ms`: a p95 far above the median means a few routes or requests are slow, not all. `slowest_routes` names them, as patterns such as `GET /orders/{order}`.
2. Call `monitor_slow_requests` and look at the requests of that route:
   - `busy_ms` close to `duration_ms`: the handler computes. If `longest_poll_ms` is over `MONITOR_BLOCKING_MS` it also stalls the other requests on its thread. Move the work into `laravel::task::spawn_blocking` or a queued job.
   - `db_ms` close to `duration_ms`: the database. Many `queries` in one request is an N+1: load the relationship up front. Few and slow: `slowest_queries` has the statement and the `location` in the code that builds it; add an index or rewrite it.
   - both small: the request waited for something else, such as an outgoing HTTP request or a lock.
3. `blocking` above zero in the summary means some route holds a worker thread. The routes of `/_monitor/data` have `blocking` and `longest_poll_ms` each.
4. A suspected leak: read `samples` from `/_monitor/data`. `memory_bytes` that climbs without coming back is a leak; `alive_tasks` that climbs without traffic is spawned tasks that never finish.
5. After a fix, the old requests stay in the numbers: the totals until they are older than `MONITOR_RETENTION_MINUTES`, the routes and queries until the process restarts. A deploy restarts it; otherwise compare the newest `minutes`.

Percentiles come from fixed buckets (`monitor::BOUNDS_MS`), so they are estimates, not exact milliseconds. A debug build is several times slower than a release build: don't judge production by local numbers.

## A daily summary by email

```rust
schedule.command("monitor:report --mail").daily_at("07:00");
```

```ini
MONITOR_MAIL_TO=ops@example.com, cto@example.com
MONITOR_RETENTION_MINUTES=1440
```

`--mail-to a@example.com,b@example.com` overrides the addresses for one run. The command exits with 1 when there is nobody to send to. The email lists at most five routes, queries, and failing jobs. To notify your own `User`, write a notification in the application and build its email with `monitor::SummaryNotification::new(summary).message()`.

## Configuration

| Variable | Default | |
| --- | --- | --- |
| `MONITOR_ENABLED` | `true` | Off, nothing is registered and `monitor::summary()` fails. `monitor:report` is gone too, and an application that still schedules it doesn't start |
| `MONITOR_TOKEN` | | Bearer token for the dashboard and endpoints. Shorter than 32 characters is ignored, with a warning in the log |
| `MONITOR_RETENTION_MINUTES` | `180` | How many minutes with work a process keeps |
| `MONITOR_SLOW_REQUEST_MS` | `500` | Past this, a request is listed as slow |
| `MONITOR_SLOW_QUERY_MS` | `100` | Past this, a query counts as slow |
| `MONITOR_BLOCKING_MS` | `50` | Past this without yielding, a request counts as blocking |
| `MONITOR_RECORD_PATHS` | `false` | Lists slow requests with their path. Off because a path can hold a token or an ID |
| `MONITOR_SAMPLE_SECONDS` | `10` | How often memory and the runtime are sampled |
| `MONITOR_STORAGE` | `monitor` | Directory under `storage/` where processes share snapshots; `memory` shares nothing |
| `MONITOR_MAIL_TO` | | Recipients of `monitor:report --mail` |

## Mistakes to avoid

- Don't put the token in a URL (`?token=` is not accepted). Send it as a bearer header; a link for a person may carry it as `/_monitor#token=...`.
- Don't tell the user to turn on `APP_DEBUG` in production to open the dashboard: it opens nothing there. Set `MONITOR_TOKEN`.
- Don't expect numbers from before the last restart or deploy. For history across deploys, scrape `/_monitor/metrics` with Prometheus.
- Don't look for a single request's SQL values, headers, or body: the monitor never stores them. SQL is kept with placeholders.
- Requests to `/_monitor` and the paths below it are not measured. Requests that match no route are counted together, per method, as `GET (no route)`.
- Processes on other machines are not in the summary unless they share `storage/monitor`.

## Testing

In the `testing` environment the monitor shares nothing on disk and still measures. Read what a test caused from the JSON endpoint (open under `APP_DEBUG=true`):

```rust
use laravel::testing::prelude::*;

#[laravel::test]
async fn the_order_page_is_counted_by_its_route(app: Application) {
    app.get("/orders/7").await.assert_ok();
    app.get("/orders/9").await.assert_ok();

    let data = app.get("/_monitor/data").await.assert_ok().json();
    let snapshot = &data["processes"][0];

    assert_eq!(snapshot["totals"]["requests"], 2);
    assert_eq!(snapshot["routes"][0]["route"], "GET /orders/{order}");
}
```

Fake notifications with `laravel::notification::fake()` and assert `assert_sent_where::<monitor::SummaryNotification>(...)` to test the email. See the README for the dashboard's tables and the Prometheus metrics.
