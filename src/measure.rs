use std::pin::Pin;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::task::{Context, Poll};
use std::time::{Duration, Instant};

tokio::task_local! {
    static CURRENT: Arc<Current>;
}

/// What the request being handled on this task has done so far.
#[derive(Default)]
pub(crate) struct Current {
    route: Mutex<Option<String>>,
    queries: AtomicU32,
    db_micros: AtomicU64,
}

impl Current {
    pub(crate) fn of_this_task() -> Option<Arc<Self>> {
        CURRENT.try_with(Arc::clone).ok()
    }

    pub(crate) fn scope<F: Future>(self: &Arc<Self>, future: F) -> impl Future<Output = F::Output> {
        CURRENT.scope(Arc::clone(self), future)
    }

    pub(crate) fn name_route(&self, uri: &str) {
        *self.route.lock().unwrap_or_else(PoisonError::into_inner) = Some(uri.to_owned());
    }

    pub(crate) fn route(&self) -> Option<String> {
        self.route
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
    }

    #[cfg(feature = "database")]
    pub(crate) fn count_query(&self, elapsed: Duration) {
        self.queries.fetch_add(1, Ordering::Relaxed);
        self.db_micros.fetch_add(
            u64::try_from(elapsed.as_micros()).unwrap_or(u64::MAX),
            Ordering::Relaxed,
        );
    }

    pub(crate) fn queries(&self) -> u32 {
        self.queries.load(Ordering::Relaxed)
    }

    pub(crate) fn db_ms(&self) -> f64 {
        self.db_micros.load(Ordering::Relaxed) as f64 / 1000.0
    }
}

/// How a future used its thread.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Polls {
    pub(crate) busy: Duration,
    pub(crate) longest: Duration,
}

/// A future that measures each of its polls: a poll is the time the future holds its thread.
pub(crate) struct Measured<F> {
    future: Pin<Box<F>>,
    polls: Polls,
}

impl<F: Future> Measured<F> {
    pub(crate) fn new(future: F) -> Self {
        Self {
            future: Box::pin(future),
            polls: Polls::default(),
        }
    }
}

impl<F: Future> Future for Measured<F> {
    type Output = (F::Output, Polls);

    fn poll(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Self::Output> {
        let started = Instant::now();
        let polled = self.future.as_mut().poll(context);
        let elapsed = started.elapsed();

        self.polls.busy += elapsed;
        self.polls.longest = self.polls.longest.max(elapsed);

        polled.map(|output| (output, self.polls))
    }
}
