use laravel::config::Section;
use laravel::container::Inject;
use laravel::http::{Next, Request, Response, middleware};
use laravel::prelude::*;

use crate::config::MonitorConfig;
use crate::monitor::Monitor;
use crate::sampler::read_others;
use crate::snapshot::{Overview, Snapshot};

/// Lets a request through when it presents `MONITOR_TOKEN`, or while `APP_DEBUG` is on. Anyone
/// else gets a 404, which doesn't tell them that there is a monitor.
#[middleware]
pub async fn authorize(
    config: Section<MonitorConfig>,
    request: Request,
    next: Next,
) -> laravel::Result<Response> {
    let token = config.token.as_deref().filter(|token| !token.is_empty());
    let presented = request.bearer_token().or_else(|| token_in_query(&request));
    let allowed = match (token, presented) {
        (Some(token), Some(presented)) => same(token, presented),
        _ => false,
    };

    if !allowed && !laravel::config::config().app.debug {
        laravel::abort!(404);
    }

    Ok(next.run(request).await)
}

/// `GET /_monitor`: the dashboard.
pub async fn show() -> Response {
    Response::new(include_str!("../public/monitor.html"))
        .with_header("content-type", "text/html; charset=utf-8")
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

fn token_in_query(request: &Request) -> Option<&str> {
    request
        .uri()
        .query()?
        .split('&')
        .find_map(|pair| pair.strip_prefix("token="))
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
