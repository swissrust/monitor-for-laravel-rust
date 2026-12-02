# Changelog

All notable changes to this package are documented here. The package follows [semantic versioning](https://semver.org).

## 0.2.0

- `monitor:report` prints a summary of every process: requests, error rate, percentiles, slowest routes and queries, failing jobs, and memory. With `--mail`, it is sent to the addresses in `MONITOR_MAIL_TO`, through the framework's notifications. `monitor::summary()` returns it in code.
- `Histogram::merge`.
- Tools for AI agents through `mcp-for-laravel-rust`: `monitor_summary`, `monitor_slow_requests`.
- An agent skill, installed by `mcp:install`.

## 0.1.0

- The first version: requests, errors, and latency percentiles per minute and per route; time on the thread and blocking requests; queries by statement; jobs and scheduled tasks; samples of memory and the runtime; a dashboard, a JSON endpoint, and a Prometheus endpoint.
