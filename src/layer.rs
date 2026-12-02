use std::fmt::Debug;
use std::time::Instant;

use tracing::field::{Field, Visit};
use tracing::span::{Attributes, Id, Record};
use tracing::{Metadata, Subscriber};
use tracing_subscriber::Layer;
use tracing_subscriber::filter::LevelFilter;
use tracing_subscriber::layer::Context;
use tracing_subscriber::registry::LookupSpan;

use crate::monitor::Monitor;
use crate::snapshot::WorkKind;

/// Times jobs and scheduled tasks, which Laravel runs inside a span each.
pub(crate) struct TimeWork {
    pub(crate) monitor: Monitor,
}

struct Running {
    kind: WorkKind,
    name: String,
    opened: Instant,
    failed: bool,
}

impl<S: Subscriber + for<'span> LookupSpan<'span>> Layer<S> for TimeWork {
    // Without a hint, the layer would ask for every level and make `trace!` cost something.
    fn max_level_hint(&self) -> Option<LevelFilter> {
        Some(LevelFilter::INFO)
    }

    fn on_new_span(&self, attributes: &Attributes<'_>, id: &Id, context: Context<'_, S>) {
        let (Some(span), Some(kind)) = (context.span(id), kind_of(attributes.metadata())) else {
            return;
        };

        let mut running = Running {
            kind,
            name: attributes.metadata().name().to_owned(),
            opened: Instant::now(),
            failed: false,
        };
        attributes.record(&mut running);
        span.extensions_mut().insert(running);
    }

    fn on_record(&self, id: &Id, values: &Record<'_>, context: Context<'_, S>) {
        if let Some(span) = context.span(id)
            && let Some(running) = span.extensions_mut().get_mut::<Running>()
        {
            values.record(running);
        }
    }

    fn on_close(&self, id: Id, context: Context<'_, S>) {
        if let Some(span) = context.span(&id)
            && let Some(running) = span.extensions_mut().remove::<Running>()
        {
            let duration_ms = running.opened.elapsed().as_secs_f64() * 1000.0;

            self.monitor
                .record_work(running.kind, running.name, duration_ms, running.failed);
        }
    }
}

impl Visit for Running {
    fn record_debug(&mut self, field: &Field, value: &dyn Debug) {
        self.record_str(field, &format!("{value:?}"));
    }

    fn record_str(&mut self, field: &Field, value: &str) {
        match field.name() {
            "otel.name" => value.clone_into(&mut self.name),
            "otel.status_code" => {
                self.failed = value.trim_matches('"').eq_ignore_ascii_case("error")
            }
            _ => {}
        }
    }
}

fn kind_of(metadata: &Metadata<'_>) -> Option<WorkKind> {
    match (metadata.target(), metadata.name()) {
        ("laravel::queue", "job") => Some(WorkKind::Job),
        ("laravel::schedule", "scheduled_task") => Some(WorkKind::ScheduledTask),
        _ => None,
    }
}
