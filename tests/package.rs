use laravel::config::database::{ConnectionConfig, Database};
use laravel::db;
use laravel::foundation::ApplicationBuilder;
use laravel::http::Json;
use laravel::queue::{Queueable, job};
use laravel::testing::prelude::*;
use monitor::MonitorServiceProvider;
use serde_json::Value;

fn configure(envs: &[(&'static str, &'static str)]) -> ApplicationBuilder {
    let mut all = vec![("APP_DEBUG", "true"), ("DB_CONNECTION", "sqlite")];
    all.extend_from_slice(envs);

    Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_envs(all)
        .with_config(|config, _| {
            config.section_mut::<Database>().add_connection(
                "sqlite",
                ConnectionConfig::new("sqlite::memory:".to_owned()),
            );
        })
        .with_providers(|providers| {
            providers.add(MonitorServiceProvider);
        })
        .with_routing(|routing, _| {
            routing.web(|route| {
                route.get("/users/{user}", user);
                route.get("/blocking", blocking);
                route.get("/waiting", waiting);
                route.get("/failing", failing);
            });
        })
}

fn create() -> Application {
    configure(&[]).create()
}

fn impatient() -> Application {
    configure(&[("MONITOR_SLOW_REQUEST_MS", "20")]).create()
}

const TOKEN: &str = "monitor-monitor-monitor-monitor-1";

fn guarded_by_a_short_token() -> Application {
    configure(&[("APP_DEBUG", "false"), ("MONITOR_TOKEN", "s3cret")]).create()
}

fn guarded() -> Application {
    configure(&[("APP_DEBUG", "false"), ("MONITOR_TOKEN", TOKEN)]).create()
}

fn sharing() -> Application {
    configure(&[("MONITOR_STORAGE", "monitor-test")]).create()
}

async fn user() -> laravel::Result<Json<i64>> {
    let first = db::query!("SELECT CAST(1 AS BIGINT)")
        .scalar::<i64>()
        .await?;
    let second = db::query!("SELECT CAST(1 AS BIGINT)")
        .scalar::<i64>()
        .await?;

    Ok(Json(first.unwrap_or_default() + second.unwrap_or_default()))
}

async fn blocking() -> &'static str {
    std::thread::sleep(std::time::Duration::from_millis(80));

    "done"
}

async fn waiting() -> &'static str {
    laravel::task::sleep(std::time::Duration::from_millis(60)).await;

    "done"
}

async fn failing() -> laravel::Result<&'static str> {
    Err(laravel::Error::msg("the payment gateway timed out"))
}

#[derive(Queueable)]
struct SendReceipt {
    order_id: i64,
}

#[job]
impl SendReceipt {
    async fn handle(self) -> laravel::Result<()> {
        tracing::info!(order = self.order_id, "Sending the receipt");

        Ok(())
    }
}

async fn snapshot_of(app: &Application) -> Value {
    app.get("/_monitor/data").await.assert_ok().json()["processes"][0].clone()
}

fn route<'a>(snapshot: &'a Value, name: &str) -> &'a Value {
    snapshot["routes"]
        .as_array()
        .and_then(|routes| routes.iter().find(|route| route["route"] == name))
        .unwrap_or_else(|| panic!("the route {name} is measured, among {}", snapshot["routes"]))
}

#[laravel::test(app = create)]
async fn requests_are_counted_by_their_route_and_not_by_their_path(app: Application) {
    app.get("/users/7").await.assert_ok();
    app.get("/users/9").await.assert_ok();

    let snapshot = snapshot_of(&app).await;
    let users = route(&snapshot, "GET /users/{user}");

    assert_eq!(
        (&users["requests"], &users["errors"], &users["queries"]),
        (&2.into(), &0.into(), &4.into())
    );
    assert_eq!(snapshot["totals"]["requests"], 2);
    assert_eq!(snapshot["totals"]["queries"], 4);
    assert_eq!(snapshot["minutes"][0]["requests"], 2);
    assert_eq!(snapshot["in_flight"], 0);

    let statement = &snapshot["queries"][0];
    assert_eq!(
        (&statement["sql"], &statement["count"]),
        (&"SELECT CAST(1 AS BIGINT)".into(), &4.into())
    );
    assert!(
        statement["location"]
            .as_str()
            .is_some_and(|location| location.contains("tests/package.rs"))
    );
}

#[laravel::test(app = create)]
async fn the_monitor_does_not_measure_itself(app: Application) {
    snapshot_of(&app).await;

    assert_eq!(snapshot_of(&app).await["totals"]["requests"], 0);
}

#[laravel::test(app = create)]
async fn requests_that_match_no_route_are_counted_together(app: Application) {
    app.get("/nothing/1").await;
    app.get("/nothing/2").await;

    assert_eq!(
        route(&snapshot_of(&app).await, "GET (no route)")["requests"],
        2
    );
}

#[laravel::test(app = create)]
async fn a_request_that_holds_its_thread_counts_as_blocking(app: Application) {
    app.get("/blocking").await.assert_ok();
    app.get("/waiting").await.assert_ok();

    let snapshot = snapshot_of(&app).await;
    let blocking = route(&snapshot, "GET /blocking");
    let waiting = route(&snapshot, "GET /waiting");

    assert_eq!(
        (&blocking["blocking"], &waiting["blocking"]),
        (&1.into(), &0.into())
    );
    assert!(blocking["longest_poll_ms"].as_f64() >= Some(70.0));
    assert!(waiting["duration"]["sum_ms"].as_f64() >= Some(50.0));
    assert!(
        waiting["busy_ms"].as_f64() < Some(30.0),
        "a request that waits doesn't hold its thread"
    );
    assert_eq!(snapshot["totals"]["blocking"], 1);
}

#[laravel::test(app = create)]
async fn a_failed_request_counts_as_an_error(app: Application) {
    app.get("/failing").await;

    let snapshot = snapshot_of(&app).await;

    assert_eq!(route(&snapshot, "GET /failing")["errors"], 1);
    assert_eq!(snapshot["minutes"][0]["errors"], 1);
}

#[laravel::test(app = impatient)]
async fn slow_requests_are_listed_without_their_path(app: Application) {
    app.get("/users/7").await.assert_ok();
    app.get("/waiting?token=private").await.assert_ok();

    let snapshot = snapshot_of(&app).await;
    let slow = snapshot["slow_requests"]
        .as_array()
        .expect("slow requests are listed");

    assert_eq!(slow.len(), 1);
    assert_eq!(
        (&slow[0]["route"], &slow[0]["status"]),
        (&"GET /waiting".into(), &200.into())
    );
    assert!(slow[0]["path"].is_null());
    assert!(slow[0]["duration_ms"].as_f64() >= Some(50.0));
}

#[laravel::test(app = create)]
async fn jobs_are_counted_by_their_type(app: Application) -> laravel::Result<()> {
    let _logging = app
        .init_logging()
        .expect("logging starts once in this test binary");
    SendReceipt { order_id: 7 }.dispatch().await?;

    let snapshot = snapshot_of(&app).await;
    let work = &snapshot["work"][0];

    assert_eq!(
        (&work["kind"], &work["runs"], &work["failed"]),
        (&"job".into(), &1.into(), &0.into())
    );
    assert!(
        work["name"]
            .as_str()
            .is_some_and(|name| name.contains("SendReceipt"))
    );
    assert_eq!(snapshot["totals"]["work"], 1);

    Ok(())
}

#[laravel::test(app = create)]
async fn the_tick_samples_memory_and_the_runtime(app: Application) -> laravel::Result<()> {
    app.tick("monitor:sample").await?;

    let snapshot = snapshot_of(&app).await;
    let sample = &snapshot["samples"][0];

    assert!(sample["memory_bytes"].as_u64() > Some(1_000_000));
    assert!(sample["workers"].as_u64() >= Some(1));
    assert!(sample["at"].as_u64() > Some(0));

    Ok(())
}

#[laravel::test(app = create)]
async fn metrics_are_served_in_the_prometheus_format(app: Application) -> laravel::Result<()> {
    app.get("/users/7").await.assert_ok();
    app.tick("monitor:sample").await?;

    app.get("/_monitor/metrics")
        .await
        .assert_ok()
        .assert_see("# TYPE laravel_http_request_duration_seconds histogram")
        .assert_see(r#"route="GET /users/{user}",le="+Inf"} 1"#)
        .assert_see("laravel_db_queries_total{")
        .assert_see("laravel_process_resident_memory_bytes{");

    Ok(())
}

#[laravel::test(app = guarded)]
async fn the_measurements_answer_only_to_the_token_in_the_header(app: Application) {
    app.get("/_monitor/data").await.assert_not_found();
    app.get(format!("/_monitor/data?token={TOKEN}"))
        .await
        .assert_not_found();
    app.get("/_monitor/metrics")
        .header("authorization", "Bearer nope")
        .await
        .assert_not_found();

    app.get("/_monitor/data")
        .header("authorization", format!("Bearer {TOKEN}"))
        .await
        .assert_ok();
    app.get("/_monitor/metrics")
        .header("authorization", format!("Bearer {TOKEN}"))
        .await
        .assert_ok();
    // The page holds no measurements. It asks for the token.
    app.get("/_monitor")
        .await
        .assert_ok()
        .assert_see("Monitor")
        .assert_header("cache-control", "no-store");
}

fn left_in_debug() -> Application {
    configure(&[("APP_ENV", "production")]).create()
}

#[laravel::test(app = create)]
async fn without_a_token_only_the_developers_own_browser_is_answered(app: Application) {
    app.get("/_monitor/data")
        .header("host", "attacker.example")
        .await
        .assert_not_found();
    app.get("/_monitor/data")
        .header("sec-fetch-site", "cross-site")
        .await
        .assert_not_found();
    app.get("/_monitor/metrics")
        .header("origin", "https://attacker.example")
        .await
        .assert_not_found();

    app.get("/_monitor/data")
        .header("host", "localhost:8000")
        .await
        .assert_ok();
}

#[laravel::test(app = left_in_debug)]
async fn debug_left_on_in_production_opens_nothing(app: Application) {
    app.get("/_monitor").await.assert_not_found();
    app.get("/_monitor/data").await.assert_not_found();
    app.get("/_monitor/metrics").await.assert_not_found();
}

#[laravel::test(app = create)]
async fn a_made_up_method_is_not_a_route_of_its_own(app: Application) {
    app.get("/nowhere").await;

    let snapshot = snapshot_of(&app).await;

    assert!(
        snapshot["routes"]
            .as_array()
            .expect("routes")
            .iter()
            .all(|route| route["route"].as_str().is_some_and(|name| {
                [
                    "GET ", "HEAD ", "POST ", "PUT ", "PATCH ", "DELETE ", "OPTIONS ", "OTHER ",
                ]
                .iter()
                .any(|method| name.starts_with(method))
                    || name == "(other)"
            }))
    );
}

#[laravel::test(app = guarded_by_a_short_token)]
async fn a_token_that_could_be_guessed_opens_nothing(app: Application) {
    app.get("/_monitor").await.assert_not_found();
    app.get("/_monitor/data")
        .header("authorization", "Bearer s3cret")
        .await
        .assert_not_found();
}

#[laravel::test(app = sharing)]
async fn processes_share_their_snapshots_through_the_storage_directory(
    app: Application,
) -> laravel::Result<()> {
    app.tick("monitor:sample").await?;

    let directory = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("storage/monitor-test");
    let own = snapshot_of(&app).await;
    let mut worker = own.clone();
    worker["process"]["id"] = "another".into();
    worker["process"]["role"] = "worker redis:default".into();
    std::fs::write(directory.join("another.json"), worker.to_string())?;

    let overview = app.get("/_monitor/data").await.assert_ok().json();
    let roles: Vec<&str> = overview["processes"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|process| process["process"]["role"].as_str())
        .collect();

    assert_eq!(overview["current"], own["process"]["id"]);
    assert_eq!(roles.len(), 2);
    assert_eq!(roles[1], "worker redis:default");

    std::fs::remove_dir_all(directory)?;

    Ok(())
}

fn reporting() -> Application {
    configure(&[
        ("APP_NAME", "Shop"),
        ("MONITOR_MAIL_TO", "ops@shop.example"),
        ("MCP_TOKEN", "agent-agent-agent-agent-agent-agent"),
    ])
    .with_providers(|providers| {
        providers.add(mcp::McpServiceProvider);
    })
    .create()
}

#[laravel::test(app = reporting)]
async fn the_summary_is_printed_mailed_and_told_to_agents(app: Application) {
    let notifications = laravel::notification::fake();
    app.get("/users/1").await.assert_ok();
    app.get("/users/2").await.assert_ok();

    let report = app.command("monitor:report --mail").await;
    let answer: serde_json::Value = app
        .post("/api/mcp")
        .header("authorization", "Bearer agent-agent-agent-agent-agent-agent")
        .json(serde_json::json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": "monitor_summary" } }))
        .await
        .assert_ok()
        .json();

    report.assert_successful();
    report.assert_output_contains("requests");
    report.assert_output_contains("95th percentile");
    notifications.assert_sent_where::<monitor::SummaryNotification>(|sent| {
        let mail = sent.mail().expect("an email");

        mail.subject().starts_with("[Shop] Monitor: ")
            && mail
                .text()
                .is_some_and(|text| text.contains("median duration"))
            && mail
                .html()
                .is_some_and(|html| html.contains("95th percentile"))
    });
    assert!(
        answer["result"]["structuredContent"]["requests"]
            .as_u64()
            .expect("requests")
            >= 2
    );
    assert!(mcp::skills().iter().any(|(name, _)| name == "monitor"));
}
