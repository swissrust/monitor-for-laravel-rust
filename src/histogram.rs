use serde::{Deserialize, Serialize};

/// The upper bounds of a [`Histogram`]'s buckets, in milliseconds. One more bucket holds the rest.
pub const BOUNDS_MS: [f64; 13] = [
    1.0, 2.5, 5.0, 10.0, 25.0, 50.0, 100.0, 250.0, 500.0, 1000.0, 2500.0, 5000.0, 10000.0,
];

/// How durations are distributed, in fixed buckets, so it costs the same however many it counts.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Histogram {
    /// How many durations fell in each bucket of [`BOUNDS_MS`], and last, beyond them.
    pub counts: [u64; 14],
    /// The sum of the durations.
    pub sum_ms: f64,
    /// The longest duration.
    pub max_ms: f64,
}

impl Histogram {
    /// Counts one duration.
    pub fn record(&mut self, ms: f64) {
        let bucket = BOUNDS_MS
            .iter()
            .position(|bound| ms <= *bound)
            .unwrap_or(BOUNDS_MS.len());

        self.counts[bucket] += 1;
        self.sum_ms += ms;
        self.max_ms = self.max_ms.max(ms);
    }

    /// Adds what another histogram counted.
    pub fn merge(&mut self, other: &Self) {
        for (count, added) in self.counts.iter_mut().zip(other.counts) {
            *count += added;
        }
        self.sum_ms += other.sum_ms;
        self.max_ms = self.max_ms.max(other.max_ms);
    }

    /// How many durations were counted.
    pub fn count(&self) -> u64 {
        self.counts.iter().sum()
    }

    /// The duration that the given share of durations stayed under, such as `0.95`, estimated
    /// within its bucket and never above the longest duration.
    pub fn quantile(&self, share: f64) -> f64 {
        let total = self.count();
        if total == 0 {
            return 0.0;
        }

        let rank = share.clamp(0.0, 1.0) * total as f64;
        let mut below = 0.0;

        for (bucket, count) in self.counts.iter().enumerate() {
            let count = *count as f64;

            if count > 0.0 && below + count >= rank {
                let lower = if bucket == 0 {
                    0.0
                } else {
                    BOUNDS_MS[bucket - 1]
                };
                let upper = BOUNDS_MS
                    .get(bucket)
                    .copied()
                    .unwrap_or(self.max_ms)
                    .min(self.max_ms);
                let within = ((rank - below) / count).clamp(0.0, 1.0);

                return lower + (upper - lower).max(0.0) * within;
            }

            below += count;
        }

        self.max_ms
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_quantile_lies_in_the_bucket_that_holds_its_rank() {
        let mut histogram = Histogram::default();
        for _ in 0..90 {
            histogram.record(4.0);
        }
        for _ in 0..10 {
            histogram.record(800.0);
        }

        assert_eq!(histogram.count(), 100);
        assert!((2.5..=5.0).contains(&histogram.quantile(0.5)));
        assert!((500.0..=800.0).contains(&histogram.quantile(0.99)));
        assert_eq!(histogram.max_ms, 800.0);
    }

    #[test]
    fn an_empty_histogram_has_no_quantile() {
        assert_eq!(Histogram::default().quantile(0.95), 0.0);
    }
}
