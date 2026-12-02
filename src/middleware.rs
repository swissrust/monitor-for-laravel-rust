use std::sync::Arc;
use std::time::Instant;

use laravel::container::Inject;
use laravel::http::{Next, Request, Response, middleware};
use laravel::routing::CurrentRoute;

use crate::measure::{Current, Measured};
use crate::monitor::{Finished, Monitor};

/// Measures the request: how long it took, how long it held a thread, and what it asked of the
/// database.
#[middleware]
pub async fn measure_request(monitor: Inject<Monitor>, request: Request, next: Next) -> Response {
    if request.path() == "/_monitor" || request.path().starts_with("/_monitor/") {
        return next.run(request).await;
    }

    let current = Arc::new(Current::default());
    // A request may name any method it likes, and each new one would be a new route to count.
    let method = match request.method().as_str() {
        known @ ("GET" | "HEAD" | "POST" | "PUT" | "PATCH" | "DELETE" | "OPTIONS") => known,
        _ => "OTHER",
    }
    .to_owned();
    let path = monitor.records_paths().then(|| request.path().to_owned());
    let in_flight = monitor.enter();
    let started = Instant::now();

    let (response, polls) = Measured::new(current.scope(next.run(request))).await;

    drop(in_flight);
    monitor.record_request(Finished {
        method,
        route: current.route(),
        path,
        status: response.status().as_u16(),
        duration_ms: started.elapsed().as_secs_f64() * 1000.0,
        busy_ms: polls.busy.as_secs_f64() * 1000.0,
        longest_poll_ms: polls.longest.as_secs_f64() * 1000.0,
        queries: current.queries(),
        db_ms: current.db_ms(),
    });

    response
}

/// Tells the monitor which route the request matched, which only the innermost middleware knows.
#[middleware]
pub async fn name_route(request: Request, next: Next) -> Response {
    if let (Some(current), Some(route)) =
        (Current::of_this_task(), request.extension::<CurrentRoute>())
    {
        current.name_route(route.uri());
    }

    next.run(request).await
}
