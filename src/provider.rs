use std::path::PathBuf;
use std::time::Duration;

use laravel::config::{Config, Env};
use laravel::container::Registrar;
use laravel::foundation::ServiceProvider;

use crate::config::MonitorConfig;
use crate::dashboard;
use crate::layer::TimeWork;
use crate::middleware::{measure_request, name_route};
use crate::monitor::Monitor;
use crate::sampler;

/// Registers the monitor: its middleware, its sampling tick, and its dashboard.
///
/// It registers nothing when `MONITOR_ENABLED` is off.
///
/// ```no_run
/// use laravel::Application;
///
/// Application::configure().with_providers(|providers| {
///     providers.add(monitor::MonitorServiceProvider);
/// });
/// ```
pub struct MonitorServiceProvider;

impl ServiceProvider for MonitorServiceProvider {
    fn config(&self, config: &mut Config, env: &Env) {
        config.discover(env!("CARGO_CRATE_NAME"), env);
    }

    fn register(&self, app: &mut Registrar) {
        let config = app.config().section::<MonitorConfig>().clone();
        if !config.enabled {
            return;
        }

        if config
            .token
            .as_deref()
            .is_some_and(|token| !token.trim().is_empty())
            && config.usable_token().is_none()
        {
            tracing::warn!(target: "monitor", "MONITOR_TOKEN is shorter than {} characters and is ignored. Use a long random one.", crate::config::SHORTEST_TOKEN);
        }

        app.discover(env!("CARGO_CRATE_NAME"));
        crate::tools::register();
        mcp::skill("monitor", include_str!("../skills/monitor/SKILL.md"));

        let monitor = Monitor::new(&config, directory_of(app.config(), &config));

        app.instance(monitor.clone());
        app.logging().layer(TimeWork { monitor });

        app.ticks()
            .every(
                Duration::from_secs(config.sample_seconds.max(1)),
                sampler::sample,
            )
            .name(sampler::TICK)
            .immediately();

        app.routing().web(|route| {
            route.middleware(dashboard::reach).group(|route| {
                route.get("/_monitor", dashboard::show);
            });
            route.middleware(dashboard::authorize).group(|route| {
                route.get("/_monitor/data", dashboard::data);
                route.get("/_monitor/metrics", dashboard::metrics);
            });
        });

        // Global, so requests that match no route are measured too.
        app.middleware()
            .prepend(measure_request)
            .web(|web| {
                web.append(name_route);
            })
            .api(|api| {
                api.append(name_route);
            });
    }

    #[cfg(feature = "database")]
    async fn boot(&self, app: &laravel::container::Container) -> laravel::Result<()> {
        if !app.config().section::<MonitorConfig>().enabled {
            return Ok(());
        }

        let monitor = app.resolve::<Monitor>().await?;

        laravel::db::listen(move |query| {
            let elapsed = Duration::from_secs_f64(query.elapsed.as_secs_f64());

            if let Some(current) = crate::measure::Current::of_this_task() {
                current.count_query(elapsed);
            }
            monitor.record_query(
                &query.sql,
                &query.connection,
                without_home(&query.location.to_string()),
                elapsed.as_secs_f64() * 1000.0,
            );
        });

        Ok(())
    }
}

/// A location inside a dependency, without the directory of the machine that built the binary,
/// which says nothing about the application and may name a person.
#[cfg(feature = "database")]
fn without_home(location: &str) -> String {
    const REGISTRY: &str = "/registry/src/";

    location
        .find(REGISTRY)
        .and_then(|at| location[at + REGISTRY.len()..].split_once('/'))
        .map_or_else(|| location.to_owned(), |(_index, inside)| inside.to_owned())
}

/// Where processes share their snapshots. Tests share nothing unless they name a directory.
fn directory_of(config: &Config, monitor: &MonitorConfig) -> Option<PathBuf> {
    match monitor.storage.as_deref() {
        Some("memory") => None,
        Some(directory) => Some(config.app.storage_path(directory)),
        None if config.app.env.as_str() == "testing" => None,
        None => Some(config.app.storage_path("monitor")),
    }
}

#[cfg(all(test, feature = "database"))]
mod tests {
    use super::without_home;

    #[test]
    fn a_location_inside_a_dependency_loses_the_builders_directory() {
        assert_eq!(
            without_home(
                "/Users/someone/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/laravel-rust-0.1.4/src/session/database.rs:97:26"
            ),
            "laravel-rust-0.1.4/src/session/database.rs:97:26"
        );
        assert_eq!(
            without_home("src/http/handlers/todos.rs:24:10"),
            "src/http/handlers/todos.rs:24:10"
        );
    }
}
