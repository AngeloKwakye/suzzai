use std::net::SocketAddr;

use anyhow::Context;
use clap::{Args, Parser, Subcommand, ValueEnum};
use suzzai_core::{input, password, secret::Token, vault::Vault};
use suzzai_db::{PgPool, users};
use suzzai_providers::{
    Network, ai,
    notify::{Mailer, Notifier},
};
use suzzai_server::{AppState, Settings, dashboard, healthcheck, router, worker};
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

#[derive(Clone, Copy, PartialEq, ValueEnum)]
enum Registration {
    /// The first person, then only people with an invitation.
    Invite,
    /// Anyone.
    Open,
}

#[derive(Clone, Copy, ValueEnum)]
enum PrivateAddresses {
    /// Needed for models on your own machines, for example with Ollama.
    Allow,
    /// For when you don't trust everyone who can sign up.
    Block,
}

#[derive(Subcommand)]
enum Command {
    /// Run the API and dashboard.
    Serve {
        #[command(flatten)]
        listen: Listen,
        #[command(flatten)]
        database: Database,
        /// The address people open in their browser. Cookies require HTTPS
        /// when it starts with `https://`.
        #[arg(
            long,
            env = "SUZZAI_PUBLIC_URL",
            default_value = "http://localhost:8080"
        )]
        public_url: String,
        /// Who can create an account.
        #[arg(long, env = "SUZZAI_REGISTRATION", default_value = "invite")]
        registration: Registration,
        /// How many events each environment may send per minute.
        #[arg(long, env = "SUZZAI_EVENTS_PER_MINUTE", default_value_t = 1000,
              value_parser = clap::value_parser!(i32).range(1..))]
        events_per_minute: i32,
        #[command(flatten)]
        encryption: Encryption,
        #[command(flatten)]
        mail: Mail,
        /// Load the dashboard from a Vite dev server, for example
        /// `http://localhost:5173`. Only available in debug builds.
        #[cfg(debug_assertions)]
        #[arg(long, env = "SUZZAI_VITE_DEV_URL")]
        vite_dev_url: Option<String>,
    },
    /// Run background jobs, such as processing events and deleting old ones.
    Worker {
        #[command(flatten)]
        database: Database,
        /// How many jobs to run at once.
        #[arg(long, env = "SUZZAI_WORKER_CONCURRENCY", default_value_t = 4,
              value_parser = clap::value_parser!(u16).range(1..))]
        concurrency: u16,
        /// How many days to keep events.
        #[arg(long, env = "SUZZAI_EVENT_RETENTION_DAYS", default_value_t = 30,
              value_parser = clap::value_parser!(u32).range(1..))]
        event_retention_days: u32,
        /// How many days after its resolution an incident reopens if the
        /// problem returns. After that, a new incident opens.
        #[arg(long, env = "SUZZAI_REOPEN_DAYS", default_value_t = 7)]
        reopen_days: u32,
        /// Whether AI providers may have a private address.
        #[arg(long, env = "SUZZAI_AI_PRIVATE_ADDRESSES", default_value = "allow")]
        ai_private_addresses: PrivateAddresses,
        #[command(flatten)]
        encryption: Encryption,
        /// The address people open in their browser, for links in notifications.
        #[arg(
            long,
            env = "SUZZAI_PUBLIC_URL",
            default_value = "http://localhost:8080"
        )]
        public_url: String,
        /// The mail server, for example
        /// `smtp://user:password@mail.example.com?tls=required`.
        #[arg(
            long,
            env = "SUZZAI_SMTP_URL",
            hide_env_values = true,
            default_value = ""
        )]
        smtp_url: String,
        #[command(flatten)]
        mail: Mail,
    },
    /// Apply pending database migrations, then exit.
    Migrate {
        #[command(flatten)]
        database: Database,
    },
    /// Give a user a new random password and sign them out everywhere.
    ResetPassword {
        email: String,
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

#[derive(Args)]
struct Mail {
    /// The sender of email. The server only checks whether this is set, to know
    /// whether its workers can send email.
    #[arg(long, env = "SUZZAI_MAIL_FROM", default_value = "")]
    mail_from: String,
}

#[derive(Args)]
struct Encryption {
    /// Encrypts the API keys of AI providers: 64 hexadecimal digits, the same
    /// for the server and its workers.
    #[arg(
        long,
        env = "SUZZAI_ENCRYPTION_KEY",
        hide_env_values = true,
        default_value = ""
    )]
    encryption_key: String,
}

impl Encryption {
    fn vault(&self) -> anyhow::Result<Option<Vault>> {
        if self.encryption_key.is_empty() {
            return Ok(None);
        }
        let vault = Vault::from_hex(&self.encryption_key);
        let problem = "SUZZAI_ENCRYPTION_KEY must have 64 hexadecimal digits";
        vault.context(problem).map(Some)
    }
}

impl Database {
    fn pool(&self) -> anyhow::Result<PgPool> {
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
            public_url,
            registration,
            events_per_minute,
            encryption,
            mail,
            #[cfg(debug_assertions)]
            vite_dev_url,
        } => {
            #[cfg(debug_assertions)]
            let shell =
                vite_dev_url.map_or_else(dashboard::shell, |url| dashboard::dev_shell(&url));
            #[cfg(not(debug_assertions))]
            let shell = dashboard::shell();
            let settings = Settings {
                open_registration: registration == Registration::Open,
                secure_cookies: public_url.starts_with("https://"),
                events_per_minute,
                vault: encryption.vault()?,
                sends_email: !mail.mail_from.is_empty(),
            };
            let db = database.pool()?;
            let state = AppState::new(db.clone(), shell, settings);
            serve(listen.listen_addr, state, db).await
        }
        Command::Worker {
            database,
            concurrency,
            event_retention_days,
            reopen_days,
            ai_private_addresses,
            encryption,
            public_url,
            smtp_url,
            mail: Mail { mail_from },
        } => {
            let mailer = match (&*smtp_url, &*mail_from) {
                ("", "") => None,
                ("", _) | (_, "") => {
                    anyhow::bail!("set both SUZZAI_SMTP_URL and SUZZAI_MAIL_FROM, or neither")
                }
                (url, from) => Some(Mailer::new(url, from).map_err(anyhow::Error::msg)?),
            };
            let network = match ai_private_addresses {
                PrivateAddresses::Allow => Network::Any,
                PrivateAddresses::Block => Network::PublicOnly,
            };
            let worker = worker::Worker {
                db: database.pool()?,
                reopen_days,
                ai: ai::Client::new(network).context("could not set up HTTPS")?,
                notifier: Notifier::new(mailer).context("could not set up HTTPS")?,
                public_url,
                vault: encryption.vault()?,
            };
            let settings = worker::Settings {
                concurrency,
                event_retention_days,
            };
            let (stop, stopping) = tokio::sync::watch::channel(false);
            tokio::spawn(async move {
                shutdown_signal().await;
                stop.send_replace(true);
            });
            tracing::info!(concurrency, "the worker is running");
            worker::run(worker, settings, stopping).await;
            tracing::info!("shut down cleanly");
            Ok(())
        }
        Command::Migrate { database } => {
            suzzai_db::migrate(&database.pool()?).await?;
            tracing::info!("database is up to date");
            Ok(())
        }
        Command::ResetPassword { email, database } => {
            reset_password(&database.pool()?, &email).await
        }
        Command::Healthcheck { listen } => healthcheck::run(listen.listen_addr).await,
    }
}

async fn serve(addr: SocketAddr, state: AppState, db: PgPool) -> anyhow::Result<()> {
    let listener = TcpListener::bind(addr)
        .await
        .with_context(|| format!("could not listen on {addr}"))?;
    tracing::info!(addr = %listener.local_addr()?, "suzzai is listening");
    let app = router(state).into_make_service_with_connect_info::<SocketAddr>();
    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await?;
    db.close().await;
    tracing::info!("shut down cleanly");
    Ok(())
}

async fn reset_password(db: &PgPool, email: &str) -> anyhow::Result<()> {
    let email = input::email(email).map_err(anyhow::Error::msg)?;
    let user = users::credentials(db, &email)
        .await?
        .with_context(|| format!("there is no account for {email}"))?;
    let new = Token::random().reveal()[..20].to_owned();
    let hash = password::hash(&new).map_err(|e| anyhow::anyhow!("could not hash: {e}"))?;
    users::set_password(db, user.id, &hash, None).await?;
    println!("New password for {email}: {new}");
    println!("Change it on the account page after logging in.");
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
