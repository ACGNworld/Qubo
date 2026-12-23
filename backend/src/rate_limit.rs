use std::{
    collections::{HashMap, VecDeque},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use axum::http::HeaderMap;

/// Lightweight in-memory sliding-window rate limiter (zero external dependencies).
#[derive(Clone, Default)]
pub struct RateLimiter {
    buckets: Arc<Mutex<HashMap<String, VecDeque<Instant>>>>,
}

impl RateLimiter {
    pub fn new() -> Self {
        Self::default()
    }

    /// Checks whether `key` is within `max_requests` per `window`.
    /// Returns `Ok(())` and records the attempt, or `Err(retry_after_secs)`.
    pub fn check(&self, key: &str, max_requests: usize, window: Duration) -> Result<(), u64> {
        let now = Instant::now();
        let mut map = self.buckets.lock().unwrap_or_else(|e| e.into_inner());

        // Prevent unbounded growth under spoofed IP floods
        if map.len() > 4096 {
            map.retain(|_, q| {
                while let Some(&front) = q.front() {
                    if now.duration_since(front) >= window {
                        q.pop_front();
                    } else {
                        break;
                    }
                }
                !q.is_empty()
            });
        }

        let queue = map.entry(key.to_string()).or_default();
        while let Some(&front) = queue.front() {
            if now.duration_since(front) >= window {
                queue.pop_front();
            } else {
                break;
            }
        }

        if queue.len() >= max_requests {
            let retry_after = queue
                .front()
                .map(|&oldest| {
                    let elapsed = now.duration_since(oldest);
                    window.saturating_sub(elapsed).as_secs().max(1)
                })
                .unwrap_or(1);
            return Err(retry_after);
        }

        queue.push_back(now);
        Ok(())
    }
}

pub fn extract_client_ip(headers: &HeaderMap) -> String {
    if let Some(xff) = headers
        .get("x-forwarded-for")
        .and_then(|v| v.to_str().ok())
    {
        if let Some(first) = xff.split(',').next().map(str::trim).filter(|s| !s.is_empty()) {
            return first.chars().take(64).collect();
        }
    }
    if let Some(real_ip) = headers
        .get("x-real-ip")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return real_ip.chars().take(64).collect();
    }
    "local".to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sliding_window_limits_and_recovers() {
        let limiter = RateLimiter::new();
        let window = Duration::from_millis(80);
        assert!(limiter.check("k1", 2, window).is_ok());
        assert!(limiter.check("k1", 2, window).is_ok());
        assert!(limiter.check("k1", 2, window).is_err());
        assert!(limiter.check("k2", 2, window).is_ok());
        std::thread::sleep(Duration::from_millis(90));
        assert!(limiter.check("k1", 2, window).is_ok());
    }
}
