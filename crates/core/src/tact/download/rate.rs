use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

/// A shared cap on how fast the loop may pull bytes: a token bucket paid per
/// request, since the plan knows every fetch's size, so the byte stream is
/// untouched. The average converges on the limit; one request is bursty.
///
/// Clones share one bucket and one rate, so [`RateLimit::set`] reaches a run
/// already in progress.
#[derive(Debug, Clone)]
pub struct RateLimit {
    inner: Arc<Shared>,
}

#[derive(Debug)]
struct Shared {
    /// Bytes per second; `0` is no limit.
    rate: AtomicU64,
    bucket: tokio::sync::Mutex<Bucket>,
}

#[derive(Debug)]
struct Bucket {
    /// Tokens available now, in bytes. The bucket holds at most one second
    /// of the limit.
    tokens: f64,
    /// Tokio's clock, which [`tokio::time::sleep`] obeys and tests can pause.
    last: tokio::time::Instant,
}

impl RateLimit {
    /// A limit of `bytes_per_second`; `0` is no limit.
    pub fn new(bytes_per_second: u64) -> Self {
        Self {
            inner: Arc::new(Shared {
                rate: AtomicU64::new(bytes_per_second),
                bucket: tokio::sync::Mutex::new(Bucket {
                    tokens: bytes_per_second as f64,
                    last: tokio::time::Instant::now(),
                }),
            }),
        }
    }

    pub fn set(&self, bytes_per_second: u64) {
        self.inner.rate.store(bytes_per_second, Ordering::Relaxed);
    }

    pub fn bytes_per_second(&self) -> u64 {
        self.inner.rate.load(Ordering::Relaxed)
    }

    /// Wait until `bytes` may be fetched. A request larger than the bucket
    /// goes once it is full and overdraws; the next request repays it.
    pub async fn acquire(&self, bytes: u64) {
        let want = bytes as f64;
        loop {
            // Read each round: the limit may change while a request waits.
            let rate = self.bytes_per_second() as f64;
            if rate == 0.0 {
                return;
            }
            let wait = {
                let mut bucket = self.inner.bucket.lock().await;
                let now = tokio::time::Instant::now();
                let elapsed = now.duration_since(bucket.last).as_secs_f64();
                bucket.last = now;
                bucket.tokens = (bucket.tokens + elapsed * rate).min(rate);

                let affordable = want.min(rate);
                if bucket.tokens >= affordable {
                    bucket.tokens -= want;
                    return;
                }
                (affordable - bucket.tokens) / rate
            };
            // Short enough that a raised or removed limit is seen soon.
            tokio::time::sleep(std::time::Duration::from_secs_f64(wait.clamp(0.001, 1.0))).await;
        }
    }
}
