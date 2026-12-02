# Changelog

All notable changes to this package are documented here. The package follows [semantic versioning](https://semver.org).

## 0.3.0

Security changes. Two of them change how the dashboard is opened.

- The token is only accepted as a bearer token. `?token=` is gone: in an address, the token ended up in access logs, the browser's history, and the `Referer` of the next page. The dashboard's page now asks for the token and keeps it for the tab, or takes it from `/_monitor#token=...`.
- `MONITOR_TOKEN` must have at least 32 characters. A shorter one is ignored, with a warning in the log.
- The page is sent with `Cache-Control: no-store`, `Referrer-Policy: no-referrer`, and `X-Frame-Options: DENY`.

## 0.2.0

- `monitor:report` prints a summary of every process: requests, error rate, percentiles, slowest routes and queries, failing jobs, and memory. With `--mail`, it is sent to the addresses in `MONITOR_MAIL_TO`, through the framework's notifications. `monitor::summary()` returns it in code.
- `Histogram::merge`.
- Tools for AI agents through `mcp-for-laravel-rust`: `monitor_summary`, `monitor_slow_requests`.
- An agent skill, installed by `mcp:install`.

## 0.1.0

- The first version: requests, errors, and latency percentiles per minute and per route; time on the thread and blocking requests; queries by statement; jobs and scheduled tasks; samples of memory and the runtime; a dashboard, a JSON endpoint, and a Prometheus endpoint.
