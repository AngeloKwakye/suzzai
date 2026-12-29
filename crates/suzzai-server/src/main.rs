use std::net::SocketAddr;

use anyhow::Context;
use clap::{Args, Parser, Subcommand, ValueEnum};
use suzzai_server::{AppState, dashboard, healthcheck, router};
use tokio::net::TcpListener;
use tracing_subscriber::EnvFilter;

#[derive(Parser)]
#[command(name = "suzzai", version, about)]
struct Cli {
    /// Log filter, for example `info` or `suzzai_server=debug`.
    #[arg(long, env = "SUZZAI_LOG", default_value = "info", global = true)]
    log: String,

    #[arg(long, env = "SUZZAI_LOG_FORMAT", default_value = "text", global = true)]
    log_format: LogFormat,

    #[command(subcommand)]
    command: Command,
}

#[derive(Clone, Copy, ValueEnum)]
enum LogFormat {
    Text,
    Json,
}

#[derive(Subcommand)]
enum Command {
    /// Run the API and dashboard.
    Serve {
        #[command(flatten)]
        listen: Listen,
        #[command(flatten)]
        database: Database,
        /// Load the dashboard from a Vite dev server, for example
        /// `http://localhost:5173`. Only available in debug builds.
        #[cfg(debug_assertions)]
        #[arg(long, env = "SUZZAI_VITE_DEV_URL")]
        vite_dev_url: Option<String>,
    },
    /// Apply pending database migrations, then exit.
    Migrate {
        #[command(flatten)]
        database: Database,
    },
    /// Exit successfully if the local server is ready.
    Healthcheck {
        #[command(flatten)]
        listen: Listen,
    },
}

#[derive(Args)]
struct Listen {
    #[arg(long, env = "SUZZAI_LISTEN_ADDR", default_value = "127.0.0.1:8080")]
    listen_addr: SocketAddr,
}

#[derive(Args)]
struct Database {
    #[arg(long, env = "SUZZAI_DATABASE_URL", hide_env_values = true)]
    database_url: String,

    #[arg(long, env = "SUZZAI_DATABASE_MAX_CONNECTIONS", default_value_t = 10,
          value_parser = clap::value_parser!(u32).range(1..))]
    database_max_connections: u32,
}

impl Database {
    fn pool(&self) -> anyhow::Result<sqlx::PgPool> {
        // The underlying error can quote the URL, so it is not included.
        suzzai_db::connect_lazy(&self.database_url, self.database_max_connections)
            .ok()
            .context("SUZZAI_DATABASE_URL is not a valid PostgreSQL URL")
    }
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    let filter = EnvFilter::try_new(&cli.log).context("SUZZAI_LOG is not a valid filter")?;
    let logs = tracing_subscriber::fmt().with_env_filter(filter);
    match cli.log_format {
        LogFormat::Text => logs.init(),
        LogFormat::Json => logs.json().init(),
    }

    match cli.command {
        Command::Serve {
            listen,
            database,
            #[cfg(debug_assertions)]
            vite_dev_url,
        } => {
            #[cfg(debug_assertions)]
            let shell =
                vite_dev_url.map_or_else(dashboard::shell, |url| dashboard::dev_shell(&url));
            #[cfg(not(debug_assertions))]
            let shell = dashboard::shell();
            let db = database.pool()?;
            serve(listen.listen_addr, AppState { db, shell }).await
        }
        Command::Migrate { database } => {
            suzzai_db::migrate(&database.pool()?).await?;
            tracing::info!("database is up to date");
            Ok(())
        }
        Command::Healthcheck { listen } => healthcheck::run(listen.listen_addr).await,
    }
}

async fn serve(addr: SocketAddr, state: AppState) -> anyhow::Result<()> {
    let listener = TcpListener::bind(addr)
        .await
        .with_context(|| format!("could not listen on {addr}"))?;
    tracing::info!(addr = %listener.local_addr()?, "suzzai is listening");
    let db = state.db.clone();
    axum::serve(listener, router(state))
        .with_graceful_shutdown(shutdown_signal())
        .await?;
    db.close().await;
    tracing::info!("shut down cleanly");
    Ok(())
}

async fn shutdown_signal() {
    let interrupt = async {
        if tokio::signal::ctrl_c().await.is_err() {
            std::future::pending::<()>().await;
        }
    };
    #[cfg(unix)]
    let terminate = async {
        use tokio::signal::unix::{SignalKind, signal};
        match signal(SignalKind::terminate()) {
            Ok(mut stream) => {
                stream.recv().await;
            }
            Err(_) => std::future::pending().await,
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        () = interrupt => {}
        () = terminate => {}
    }
}
