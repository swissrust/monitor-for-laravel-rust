---
name: monitor
description: Reads how a Laravel for Rust application performs in production with the monitor-for-laravel-rust package: requests, error rate, response times, slow routes and queries, blocked worker threads, jobs, and memory. Use when investigating slowness or errors, setting up the dashboard or Prometheus, or mailing a performance summary.
---

# Monitor

The monitor measures every request, query, job, and scheduled task in the process, at a cost low enough for production. Each process shares a snapshot in `storage/monitor`, so the dashboard shows all of them.

## Where to look

- `/_monitor`: the dashboard. Open while `APP_DEBUG` is on; otherwise it needs `MONITOR_TOKEN` (at least 32 characters), which the page asks for. The endpoints take it as a bearer token only.
- `/_monitor/metrics`: the same numbers for Prometheus.
- `laravel monitor:report`: the summary on the command line. `--json` for tools, `--mail` to send it.
- `monitor::summary().await?`: the summary in code.

## Reading it

- **Duration vs. busy time.** A request's duration includes waiting (database, HTTP). Its busy time is how long it kept a worker thread. High busy time is CPU work in the handler.
- **Blocking.** A request that keeps a worker thread for longer than `MONITOR_BLOCKING_MS` at a stretch stalls every other request on that thread. Move such work into `laravel::task::spawn_blocking` or a queued job.
- **Queries.** The same query many times in one request is an N+1: load the relationship up front. One slow query needs an index or a rewrite.
- Compare the 95th percentile, not the average: the average hides the requests people complain about.

## Settings

`MONITOR_SLOW_REQUEST_MS` (500), `MONITOR_SLOW_QUERY_MS` (100), `MONITOR_BLOCKING_MS` (50), `MONITOR_RETENTION_MINUTES` (180: how far back the summary reaches), `MONITOR_RECORD_PATHS` (off: paths can hold tokens).

## Scheduled, by email

```rust
schedule.command("monitor:report --mail").daily_at("07:00");
```

with `MONITOR_MAIL_TO=ops@example.com`. The summary covers `MONITOR_RETENTION_MINUTES`; set it to `1440` for a summary of a day.

## Agents

With `mcp-for-laravel-rust` registered, agents get `monitor_summary` and `monitor_slow_requests`.
