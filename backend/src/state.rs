use sqlx::SqlitePool;

use crate::{config::AppConfig, rate_limit::RateLimiter};

#[derive(Clone)]
pub struct AppState {
    pub pool: SqlitePool,
    pub config: AppConfig,
    pub rate_limiter: RateLimiter,
}

impl AppState {
    pub fn new(pool: SqlitePool, config: AppConfig) -> Self {
        Self {
            pool,
            config,
            rate_limiter: RateLimiter::new(),
        }
    }
}
