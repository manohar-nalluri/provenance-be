use std::{net::SocketAddr, process::ExitCode, sync::Arc};

use provenance_be::{app, config::Config, db, state::AppState};
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> ExitCode {
    // `.env` is optional: production uses real environment variables.
    dotenvy::dotenv().ok();
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()))
        .init();

    match run().await {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            tracing::error!("{err}");
            eprintln!("error: {err}");
            ExitCode::FAILURE
        }
    }
}

async fn run() -> Result<(), Box<dyn std::error::Error>> {
    let config = Config::from_env()?;
    let database = db::connect(&config.mongo_uri, &config.mongo_db).await?;
    db::ensure_indexes(&database).await?;

    let addr = SocketAddr::from(([0, 0, 0, 0], config.port));
    tracing::info!(%config, "starting");
    let state = AppState {
        db: database,
        config: Arc::new(config),
    };
    let listener = tokio::net::TcpListener::bind(addr).await?;
    axum::serve(listener, app::build(state))
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await?;
    Ok(())
}
