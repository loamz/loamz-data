//! A small in-memory token bucket per authenticated identity.

use std::{
    collections::HashMap,
    sync::Mutex,
    time::{Duration, Instant},
};

struct Bucket {
    tokens: f64,
    updated: Instant,
    touched: Instant,
}

struct State {
    buckets: HashMap<(String, String), Bucket>,
    prune_at: Instant,
}

pub struct RateLimiter {
    rate_per_second: f64,
    burst: u32,
    state: Mutex<State>,
}

impl RateLimiter {
    #[must_use]
    pub fn new(per_minute: u32, burst: u32) -> Self {
        Self {
            rate_per_second: f64::from(per_minute) / 60.0,
            burst,
            state: Mutex::new(State {
                buckets: HashMap::new(),
                prune_at: Instant::now() + Duration::from_mins(1),
            }),
        }
    }

    /// Returns seconds to wait when the identity has no token left.
    pub fn check(&self, kind: &str, subject: &str) -> Result<(), u64> {
        let now = Instant::now();
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if now >= state.prune_at {
            state
                .buckets
                .retain(|_, bucket| now.duration_since(bucket.touched) < Duration::from_hours(1));
            state.prune_at = now + Duration::from_mins(1);
        }
        let key = (kind.to_owned(), subject.to_owned());
        if !state.buckets.contains_key(&key) && state.buckets.len() >= 100_000 {
            return Err(1);
        }
        let bucket = state.buckets.entry(key).or_insert(Bucket {
            tokens: f64::from(self.burst),
            updated: now,
            touched: now,
        });
        bucket.tokens = (bucket.tokens
            + now.duration_since(bucket.updated).as_secs_f64() * self.rate_per_second)
            .min(f64::from(self.burst));
        bucket.updated = now;
        bucket.touched = now;
        if bucket.tokens >= 1.0 {
            bucket.tokens -= 1.0;
            Ok(())
        } else {
            Err(
                Duration::from_secs_f64(((1.0 - bucket.tokens) / self.rate_per_second).ceil())
                    .as_secs()
                    .max(1),
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn separates_identity_kinds_and_limits_retries() {
        let limit = RateLimiter::new(1, 1);
        assert!(limit.check("person", "same").is_ok());
        assert!(limit.check("person", "same").is_err());
        assert!(limit.check("service", "same").is_ok());
    }
}
