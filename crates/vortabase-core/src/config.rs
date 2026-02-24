use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StarterConfig {
    pub app: AppConfig,
    pub server: ServerConfig,
    pub sqlite: SqliteConfig,
    pub auth: AuthConfig,
    pub bootstrap: BootstrapConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    pub default_project_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServerConfig {
    pub host: String,
    pub port: u16,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SqliteConfig {
    pub path: String,
    pub max_connections: u32,
    pub busy_timeout_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuthConfig {
    pub issuer: String,
    pub audience: String,
    pub jwt_secret: String,
    pub access_ttl_seconds: i64,
    pub refresh_ttl_seconds: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BootstrapConfig {
    pub token_ttl_seconds: i64,
}

impl StarterConfig {
    pub fn new_with_secret(jwt_secret: String) -> Self {
        Self {
            app: AppConfig {
                default_project_id: "proj_default".to_string(),
            },
            server: ServerConfig {
                host: "127.0.0.1".to_string(),
                port: 8787,
            },
            sqlite: SqliteConfig {
                path: ".data/vortabase.db".to_string(),
                max_connections: 10,
                busy_timeout_ms: 5000,
            },
            auth: AuthConfig {
                issuer: "vortabase-local".to_string(),
                audience: "vortabase".to_string(),
                jwt_secret,
                access_ttl_seconds: 15 * 60,
                refresh_ttl_seconds: 30 * 24 * 60 * 60,
            },
            bootstrap: BootstrapConfig {
                token_ttl_seconds: 15 * 60,
            },
        }
    }

    pub fn bind_addr(&self) -> String {
        format!("{}:{}", self.server.host, self.server.port)
    }
}
