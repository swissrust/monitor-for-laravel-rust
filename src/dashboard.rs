use laravel::config::Section;
use laravel::container::Inject;
use laravel::http::{Next, Request, Response, middleware};
use laravel::prelude::*;

use crate::config::MonitorConfig;
use crate::local::is_asked_locally;
use crate::monitor::Monitor;
use crate::sampler::read_others;
use crate::snapshot::{Overview, Snapshot};

/// Lets a request read the measurements when it presents `MONITOR_TOKEN` as a bearer token, or
/// while the application runs on its developer's machine. Anyone else gets a 404, which doesn't
/// tell them that there is a monitor.
///
/// The token is only read from the `Authorization` header. In an address it would end up in
/// access logs, the browser's history, and the `Referer` of the next page.
#[middleware]
pub async fn authorize(
    config: Section<MonitorConfig>,
    request: Request,
    next: Next,
) -> laravel::Result<Response> {
    let presented = match (config.usable_token(), request.bearer_token()) {
        (Some(token), Some(presented)) => same(token, presented),
        _ => false,
    };

    if !presented && !(opens_without_a_token() && is_asked_locally(&request, "")) {
        laravel::abort!(404);
    }

    Ok(next.run(request).await)
}

/// Whether the application runs where only its developer reaches it: `APP_DEBUG` on, in the
/// `local` or `testing` environment. `APP_DEBUG` alone isn't enough, since it gets left on.
pub(crate) fn opens_without_a_token() -> bool {
    let app = &laravel::config::config().app;

    app.debug && matches!(app.env.as_str(), "local" | "testing")
}

/// Lets a request reach the dashboard's page when there is a way in at all. The page holds no
/// measurements: it asks for the token and reads them with it.
#[middleware]
pub async fn reach(
    config: Section<MonitorConfig>,
    request: Request,
    next: Next,
) -> laravel::Result<Response> {
    if config.usable_token().is_none() && !opens_without_a_token() {
        laravel::abort!(404);
    }

    Ok(next.run(request).await)
}

/// `GET /_monitor`: the dashboard.
pub async fn show() -> Response {
    Response::new(include_str!("../public/monitor.html"))
        .with_header("content-type", "text/html; charset=utf-8")
        .with_header("cache-control", "no-store")
        .with_header("referrer-policy", "no-referrer")
        .with_header("x-frame-options", "DENY")
}

/// `GET /_monitor/data`: the snapshot of every process, as JSON.
pub async fn data(monitor: Inject<Monitor>) -> laravel::Result<Json<Overview>> {
    let processes = every_process(&monitor).await?;

    Ok(Json(Overview {
        current: processes[0].process.id.clone(),
        processes,
    }))
}

/// `GET /_monitor/metrics`: the snapshot of every process, in the Prometheus text format.
pub async fn metrics(monitor: Inject<Monitor>) -> laravel::Result<Response> {
    let page = crate::prometheus::render(&every_process(&monitor).await?);

    Ok(Response::new(page).with_header("content-type", "text/plain; version=0.0.4; charset=utf-8"))
}

/// This process's snapshot first, then those the other processes shared.
pub(crate) async fn every_process(monitor: &Monitor) -> laravel::Result<Vec<Snapshot>> {
    let own = monitor.snapshot();
    let Some(directory) = monitor.directory() else {
        return Ok(vec![own]);
    };

    let fresh_for = monitor.fresh_for();
    let own_id = own.process.id.clone();
    let others =
        laravel::task::spawn_blocking(move || read_others(&directory, &own_id, fresh_for)).await?;

    Ok(std::iter::once(own).chain(others).collect())
}

/// Compares in the same time wherever the first difference is.
fn same(expected: &str, presented: &str) -> bool {
    expected.len() == presented.len()
        && expected
            .bytes()
            .zip(presented.bytes())
            .fold(0, |differences, (a, b)| differences | (a ^ b))
            == 0
}
