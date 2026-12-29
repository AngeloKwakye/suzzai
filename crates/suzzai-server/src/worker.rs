//! Runs background jobs and regular cleanup.

use std::time::Duration;

use suzzai_db::{
    PgPool, cleanup, events,
    jobs::{self, Job, Work},
};
use tokio::{sync::watch, task::JoinSet, time};

const IDLE_WAIT: Duration = Duration::from_secs(1);
const ERROR_WAIT: Duration = Duration::from_secs(5);
const CLEANUP_INTERVAL: Duration = Duration::from_secs(60 * 60);

#[derive(Clone, Copy)]
pub struct Settings {
    pub concurrency: u16,
    pub event_retention_days: u32,
}

/// Works until `stop` becomes true, then finishes the jobs in progress.
pub async fn run(db: PgPool, settings: Settings, stop: watch::Receiver<bool>) {
    let mut tasks = JoinSet::new();
    for _ in 0..settings.concurrency {
        tasks.spawn(work(db.clone(), stop.clone()));
    }
    tasks.spawn(clean_up(db, settings.event_retention_days, stop));
    while let Some(result) = tasks.join_next().await {
        if let Err(error) = result {
            tracing::error!(%error, "a worker task crashed");
        }
    }
}

async fn work(db: PgPool, mut stop: watch::Receiver<bool>) {
    while !*stop.borrow() {
        let wait = match run_next(&db).await {
            Ok(true) => continue,
            Ok(false) => IDLE_WAIT,
            Err(error) => {
                tracing::error!(%error, "the worker could not reach its queue");
                ERROR_WAIT
            }
        };
        sleep_or_stop(wait, &mut stop).await;
    }
}

/// Runs one job if any is due, and returns whether there was one.
pub async fn run_next(db: &PgPool) -> suzzai_db::Result<bool> {
    let Some(job) = jobs::claim(db).await? else {
        return Ok(false);
    };
    match perform(db, &job).await {
        Ok(()) => jobs::complete(db, &job).await?,
        Err(error) => {
            let again = jobs::retry_later(db, &job, &error).await?;
            tracing::warn!(job = %job.id, attempts = job.attempts, again, error, "a job failed");
        }
    }
    Ok(true)
}

async fn perform(db: &PgPool, job: &Job) -> Result<(), String> {
    match job.work.as_ref().map_err(Clone::clone)? {
        Work::ProcessEvent { id } => events::process(db, *id).await.map_err(|e| e.to_string()),
    }
}

async fn clean_up(db: PgPool, event_retention_days: u32, mut stop: watch::Receiver<bool>) {
    while !*stop.borrow() {
        match cleanup::run(&db, event_retention_days).await {
            Ok(events) => tracing::info!(events, "deleted expired data"),
            Err(error) => tracing::error!(%error, "could not delete expired data"),
        }
        sleep_or_stop(CLEANUP_INTERVAL, &mut stop).await;
    }
}

async fn sleep_or_stop(duration: Duration, stop: &mut watch::Receiver<bool>) {
    tokio::select! {
        () = time::sleep(duration) => {}
        _ = stop.changed() => {}
    }
}
