use std::time::Instant;

use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Debug)]
pub struct RuntimeMetrics {
    started_at: Instant,
    request_counter: AtomicU64,
}

impl Default for RuntimeMetrics {
    fn default() -> Self {
        Self {
            started_at: Instant::now(),
            request_counter: AtomicU64::new(1),
        }
    }
}

impl RuntimeMetrics {
    pub fn uptime_secs(&self) -> u64 {
        self.started_at.elapsed().as_secs()
    }

    pub fn next_internal_id(&self) -> String {
        let id = self.request_counter.fetch_add(1, Ordering::Relaxed);
        format!("desktop-{id}")
    }
}
