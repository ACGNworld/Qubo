use std::path::PathBuf;

#[derive(Clone, Debug)]
pub struct AppConfig {
    pub bind_addr: String,
    pub data_dir: PathBuf,
    pub static_dir: Option<PathBuf>,
    pub admin_username: String,
    pub admin_password: String,
    pub allow_register_default: bool,
    pub cookie_secure: bool,
    pub max_upload_bytes: usize,
    pub max_drive_upload_bytes: usize,
    pub default_drive_quota_bytes: i64,
}

impl AppConfig {
    pub fn from_env() -> Self {
        let bind_addr = std::env::var("BIND_ADDR").unwrap_or_else(|_| "0.0.0.0:8080".to_string());
        let data_dir = PathBuf::from(
            std::env::var("DATA_DIR").unwrap_or_else(|_| "./data".to_string()),
        );
        let static_dir = std::env::var("STATIC_DIR")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
            .or_else(|| {
                let default = PathBuf::from("./frontend/dist");
                if default.exists() {
                    Some(default)
                } else {
                    None
                }
            });

        let admin_username = std::env::var("ADMIN_USERNAME")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "admin".to_string());

        let admin_password = std::env::var("ADMIN_PASSWORD")
            .ok()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "admin123456".to_string());

        let allow_register_default = std::env::var("ALLOW_REGISTER")
            .map(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes"))
            .unwrap_or(false);

        let cookie_secure = std::env::var("COOKIE_SECURE")
            .map(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes"))
            .unwrap_or(false);

        let max_upload_mb: usize = std::env::var("MAX_UPLOAD_MB")
            .ok()
            .and_then(|v| v.parse().ok())
            .filter(|&mb| mb > 0 && mb <= 200)
            .unwrap_or(20);

        let max_drive_upload_mb: usize = std::env::var("MAX_DRIVE_UPLOAD_MB")
            .ok()
            .and_then(|v| v.parse().ok())
            .filter(|&mb| mb > 0 && mb <= 4096)
            .unwrap_or(500);

        let default_drive_quota_mb: i64 = std::env::var("DEFAULT_DRIVE_QUOTA_MB")
            .ok()
            .and_then(|v| v.parse().ok())
            .filter(|&mb| mb >= 0)
            .unwrap_or(5120);

        Self {
            bind_addr,
            data_dir,
            static_dir,
            admin_username,
            admin_password,
            allow_register_default,
            cookie_secure,
            max_upload_bytes: max_upload_mb * 1024 * 1024,
            max_drive_upload_bytes: max_drive_upload_mb * 1024 * 1024,
            default_drive_quota_bytes: default_drive_quota_mb * 1024 * 1024,
        }
    }

    pub fn db_path(&self) -> PathBuf {
        self.data_dir.join("app.db")
    }

    pub fn uploads_dir(&self) -> PathBuf {
        self.data_dir.join("uploads")
    }

    pub fn drive_dir(&self) -> PathBuf {
        self.data_dir.join("drive")
    }
}
