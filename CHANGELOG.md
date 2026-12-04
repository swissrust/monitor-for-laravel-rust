# Changelog

## 2.0.0

- Needs Laravel for Rust 0.2 and MCP for Laravel Rust 2. An application on Laravel for Rust 0.1 stays on version 1 of this package. Nothing else changes: no code or configuration of an application needs to be touched for this package.

All notable changes to this package are documented here. The package follows [semantic versioning](https://semver.org).

## 1.1.0

- The tools for agents need an ability from callers with a token of their own: `monitor.read` for `monitor_summary`, `monitor_slow_requests`. Nothing changes for `MCP_TOKEN` and for `mcp:serve`.
- Needs MCP for Laravel Rust 1.2.

## 1.0.2

- Works with Laravel for Rust 0.1.5, which keeps the matched route in a new place: requests are counted under their route again, instead of under "(no route)".

## 1.0.1

Security fixes from an audit of the package, and the first version numbered as stable.

- `APP_DEBUG` alone opened `/_monitor/data` and `/_monitor/metrics` to everyone, on a server where it was left on and to any page in a developer's browser that pointed its own name at `127.0.0.1`. Without a token, the monitor now answers only in the `local` or `testing` environment, to a request made to `localhost`, an IP address, or the host of `APP_URL`, and not by another site.
- Requests are counted under the usual HTTP methods, and every other method as `OTHER`. Before, a visitor could fill the 500 routes the monitor keeps with made-up methods of any length.
- `MonitorConfig` no longer shows the token in its debug form.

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
