use std::time::{Duration, Instant};

pub const DEFAULT_COALESCE_INTERVAL: Duration = Duration::from_millis(45);
pub const DEFAULT_COALESCE_MAX_BYTES: usize = 16 * 1024;

#[derive(Debug)]
pub struct DeltaCoalescer {
    buffer: String,
    interval: Duration,
    max_bytes: usize,
    last_flush: Instant,
}

impl Default for DeltaCoalescer {
    fn default() -> Self {
        Self::new(DEFAULT_COALESCE_INTERVAL, DEFAULT_COALESCE_MAX_BYTES)
    }
}

impl DeltaCoalescer {
    pub fn new(interval: Duration, max_bytes: usize) -> Self {
        Self {
            buffer: String::new(),
            interval,
            max_bytes: max_bytes.max(1),
            last_flush: Instant::now(),
        }
    }

    pub fn push(&mut self, delta: &str) -> Option<String> {
        self.push_at(delta, Instant::now())
    }

    pub fn push_at(&mut self, delta: &str, now: Instant) -> Option<String> {
        if !delta.is_empty() {
            self.buffer.push_str(delta);
        }
        if self.buffer.is_empty() {
            return None;
        }
        if self.buffer.len() >= self.max_bytes
            || now.saturating_duration_since(self.last_flush) >= self.interval
        {
            self.last_flush = now;
            return Some(std::mem::take(&mut self.buffer));
        }
        None
    }

    pub fn flush(&mut self) -> Option<String> {
        if self.buffer.is_empty() {
            None
        } else {
            self.last_flush = Instant::now();
            Some(std::mem::take(&mut self.buffer))
        }
    }

    pub fn is_empty(&self) -> bool {
        self.buffer.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::{DEFAULT_COALESCE_INTERVAL, DEFAULT_COALESCE_MAX_BYTES, DeltaCoalescer};

    #[test]
    fn coalesces_ten_thousand_small_chunks_into_bounded_batches() {
        let mut coalescer =
            DeltaCoalescer::new(DEFAULT_COALESCE_INTERVAL, DEFAULT_COALESCE_MAX_BYTES);
        let start = Instant::now();
        let mut flushed = Vec::new();
        let mut total_chars = 0usize;

        for i in 0..10_000usize {
            let tick = start + Duration::from_micros(u64::try_from(i).unwrap_or(0) * 100);
            if let Some(batch) = coalescer.push_at("abcd", tick) {
                total_chars += batch.len();
                flushed.push(batch);
            }
        }
        if let Some(last) = coalescer.flush() {
            total_chars += last.len();
            flushed.push(last);
        }

        assert_eq!(total_chars, 40_000);
        assert!(
            flushed.len() <= 30,
            "expected <= 30 batched frames for 10,000 chunks, got {}",
            flushed.len()
        );
    }
}
