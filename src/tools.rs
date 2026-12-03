//! What AI agents can do with the monitor, through the application's MCP server.

use mcp::Tool;
use serde_json::json;

use crate::monitor::Monitor;

pub(crate) fn register() {
    mcp::register(
        Tool::new(
            "monitor_summary",
            "How the application is doing: its requests, error rate, and response times (median, 95th and 99th \
             percentile), database queries, failed jobs, memory, and its slowest routes and queries, over the \
             time the monitor remembers and all of its processes.",
        )
        .requires("monitor.read")
        .handle(|_| async move { Ok(json!(crate::summary().await.map_err(|error| error.to_string())?)) }),
    );

    mcp::register(
        Tool::new(
            "monitor_slow_requests",
            "The slowest recent requests, each with its route, status, duration, the time it kept a worker thread \
             busy, and its database queries. Use it to find out why the application is slow.",
        )
        .optional_number("limit", "How many at most. 20 when left out.")
        .requires("monitor.read")
        .handle(|arguments| async move {
            let monitor = laravel::container::resolve::<Monitor>().await.map_err(|error| error.to_string())?;
            let snapshots = crate::dashboard::every_process(&monitor).await.map_err(|error| error.to_string())?;
            let mut requests: Vec<_> = snapshots.into_iter().flat_map(|snapshot| snapshot.slow_requests).collect();
            requests.sort_by(|a, b| b.duration_ms.total_cmp(&a.duration_ms));
            requests.truncate(arguments["limit"].as_u64().unwrap_or(20).clamp(1, 200) as usize);

            Ok(json!({ "count": requests.len(), "requests": requests }))
        }),
    );
}
