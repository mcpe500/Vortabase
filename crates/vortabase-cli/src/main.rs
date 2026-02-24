use std::{fs, path::Path};

use anyhow::{Context, Result};
use chrono::{Duration, Utc};
use clap::{Parser, Subcommand};
use rand::{distributions::Alphanumeric, Rng};
use tokio::net::TcpListener;
use vortabase_auth::AuthService;
use vortabase_core::{config::StarterConfig, runtime::RuntimeMode};
use vortabase_server::{build_router, AppState};
use vortabase_store_sqlite::SqliteStore;

#[derive(Debug, Parser)]
#[command(name = "vortabase")]
#[command(about = "Vortabase local-first starter server")]
struct Cli {
    #[command(subcommand)]
    command: Option<Commands>,
}

#[derive(Debug, Subcommand)]
enum Commands {
    Run,
}

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();

    match cli.command.unwrap_or(Commands::Run) {
        Commands::Run => run().await,
    }
}

async fn run() -> Result<()> {
    let config_path = Path::new(".data/starter.toml");
    let config = load_or_create_config(config_path)?;

    ensure_data_paths(&config)?;

    let store = SqliteStore::connect(&config)
        .await
        .context("failed to initialize sqlite store")?;

    let auth = AuthService::new(&config.auth);

    if !store.is_initialized().await? {
        let bootstrap_token = auth.generate_one_time_token();
        let bootstrap_hash = auth.hash_token(&bootstrap_token);
        let expires = Utc::now() + Duration::seconds(config.bootstrap.token_ttl_seconds);

        store
            .create_bootstrap_token(&bootstrap_hash, &expires.to_rfc3339())
            .await
            .context("failed to create bootstrap token")?;

        println!("Bootstrap token (one-time, expires in {}s):", config.bootstrap.token_ttl_seconds);
        println!("{}", bootstrap_token);
        println!("Use it with POST /v1/system/bootstrap/complete");
    }

    let bind_addr = config.bind_addr();
    let listener = TcpListener::bind(&bind_addr)
        .await
        .with_context(|| format!("failed to bind {bind_addr}"))?;

    println!("Vortabase starter mode running on http://{}", bind_addr);
    println!("Health: http://{}/health/live", bind_addr);
    println!("Dashboard placeholder: http://{}/dashboard", bind_addr);

    let app = build_router(AppState {
        store,
        auth,
        mode: RuntimeMode::Starter,
    });

    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await
        .context("server exited with error")?;

    Ok(())
}

fn load_or_create_config(path: &Path) -> Result<StarterConfig> {
    if path.exists() {
        let raw = fs::read_to_string(path)
            .with_context(|| format!("failed to read config at {}", path.display()))?;

        let config: StarterConfig = toml::from_str(&raw)
            .with_context(|| format!("failed to parse config at {}", path.display()))?;

        return Ok(config);
    }

    let parent = path
        .parent()
        .context("config path does not have parent directory")?;
    fs::create_dir_all(parent)
        .with_context(|| format!("failed to create directory {}", parent.display()))?;

    let secret: String = rand::thread_rng()
        .sample_iter(&Alphanumeric)
        .take(64)
        .map(char::from)
        .collect();

    let config = StarterConfig::new_with_secret(secret);
    let serialized = toml::to_string_pretty(&config).context("failed to serialize default config")?;
    fs::write(path, serialized)
        .with_context(|| format!("failed to write config at {}", path.display()))?;

    println!("Created default config at {}", path.display());

    Ok(config)
}

fn ensure_data_paths(config: &StarterConfig) -> Result<()> {
    if let Some(parent) = Path::new(&config.sqlite.path).parent() {
        fs::create_dir_all(parent)
            .with_context(|| format!("failed to create sqlite directory {}", parent.display()))?;
    }

    fs::create_dir_all(".data/files").context("failed to create .data/files")?;
    Ok(())
}

async fn shutdown_signal() {
    let _ = tokio::signal::ctrl_c().await;
}
