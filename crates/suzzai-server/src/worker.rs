//! Runs background jobs and regular cleanup.

use std::time::Duration;

use chrono::TimeDelta;
use suzzai_core::vault::Vault;
use suzzai_db::{
    PgPool, cleanup, events, investigations,
    jobs::{self, Job, Lane, Work},
    notifications,
};
use suzzai_providers::{ai, notify::Notifier};
use tokio::{sync::watch, task::JoinSet, time};

use crate::{investigate, notify};

const IDLE_WAIT: Duration = Duration::from_secs(1);
const ERROR_WAIT: Duration = Duration::from_secs(5);
const CLEANUP_INTERVAL: Duration = Duration::from_secs(60 * 60);

/// These mostly wait, so they don't depend on the concurrency.
const CONCURRENT_INVESTIGATIONS: usize = 2;
const CONCURRENT_NOTIFICATIONS: usize = 2;

#[derive(Clone, Copy)]
pub struct Settings {
    pub concurrency: u16,
    pub event_retention_days: u32,
}

/// What jobs need.
#[derive(Clone)]
pub struct Worker {
    pub db: PgPool,
    /// How long after its resolution an incident reopens if the problem
    /// returns. Later, a new one opens.
    pub reopen_days: u32,
    pub ai: ai::Client,
    pub notifier: Notifier,
    /// Where people open the dashboard, for links in notifications.
    pub public_url: String,
    /// Decrypts the keys of AI providers and Slack webhooks.
    pub vault: Option<Vault>,
}

/// Works until `stop` becomes true, then finishes the jobs in progress.
pub async fn run(worker: Worker, settings: Settings, stop: watch::Receiver<bool>) {
    let mut tasks = JoinSet::new();
    for _ in 0..settings.concurrency {
        tasks.spawn(worker.clone().work(Lane::Events, stop.clone()));
    }
    for _ in 0..CONCURRENT_INVESTIGATIONS {
        tasks.spawn(worker.clone().work(Lane::Investigations, stop.clone()));
    }
    for _ in 0..CONCURRENT_NOTIFICATIONS {
        tasks.spawn(worker.clone().work(Lane::Notifications, stop.clone()));
    }
    tasks.spawn(clean_up(worker.db, settings.event_retention_days, stop));
    while let Some(result) = tasks.join_next().await {
        if let Err(error) = result {
            tracing::error!(%error, "a worker task crashed");
        }
    }
}

impl Worker {
    async fn work(self, lane: Lane, mut stop: watch::Receiver<bool>) {
        while !*stop.borrow() {
            let wait = match self.run_next(lane).await {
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
    pub async fn run_next(&self, lane: Lane) -> suzzai_db::Result<bool> {
        let Some(job) = jobs::claim(&self.db, lane).await? else {
            return Ok(false);
        };
        match self.perform(&job).await {
            Ok(()) => jobs::complete(&self.db, &job).await?,
            Err(error) => {
                let again = jobs::retry_later(&self.db, &job, &error).await?;
                tracing::warn!(job = %job.id, attempts = job.attempts, again, error, "a job failed");
                // Otherwise these would seem to run forever.
                match &job.work {
                    Ok(Work::Investigate { id }) if !again => {
                        let message = "Something went wrong on the server.";
                        investigations::fail(&self.db, *id, message, Default::default()).await?;
                    }
                    Ok(Work::Notify { id }) if !again => {
                        notifications::fail(&self.db, *id, None).await?;
                    }
                    _ => {}
                }
            }
        }
        Ok(true)
    }

    async fn perform(&self, job: &Job) -> Result<(), String> {
        match job.work.as_ref().map_err(Clone::clone)? {
            Work::ProcessEvent { id } => {
                let window = TimeDelta::days(self.reopen_days.into());
                events::process(&self.db, *id, window)
                    .await
                    .map_err(|e| e.to_string())
            }
            Work::Investigate { id } => {
                investigate::run(&self.db, &self.ai, self.vault, *id, job.attempts).await
            }
            Work::Notify { id } => {
                notify::run(&self.db, &self.notifier, self.vault, &self.public_url, *id).await
            }
        }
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
