// Adapted from OwnDing/open-xiaoai PlayingMonitor; see docs/upstream-reuse.md.
use serde::{Deserialize, Serialize};
use std::future::Future;
use tokio::task::JoinHandle;
use tokio::time::{sleep, Duration};

use crate::base::AppError;
use crate::shell::run_shell;

#[derive(Debug, Serialize, Deserialize, PartialEq, Clone)]
pub enum PlayingMonitorEvent {
    Playing,
    Paused,
    Idle,
    Unavailable(String),
}

pub struct PlayingMonitor {
    task_holder: Option<JoinHandle<()>>,
}

impl Default for PlayingMonitor {
    fn default() -> Self {
        Self::new()
    }
}

impl PlayingMonitor {
    pub fn new() -> Self {
        Self { task_holder: None }
    }

    pub async fn start<F, Fut>(&mut self, on_update: F)
    where
        F: Fn(PlayingMonitorEvent) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<(), AppError>> + Send + 'static,
    {
        let monitor = tokio::spawn(async move {
            let _ = PlayingMonitor::start_monitor(on_update).await;
        });

        if let Some(old_task) = self.task_holder.replace(monitor) {
            println!("Aborting old playing monitor task");
            old_task.abort();
        };
    }

    pub async fn stop(&mut self) {
        if let Some(handle) = self.task_holder.take() {
            handle.abort();
        }
    }

    async fn start_monitor<F, Fut>(on_update: F) -> Result<(), AppError>
    where
        F: Fn(PlayingMonitorEvent) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<(), AppError>> + Send + 'static,
    {
        let mut last_status = PlayingMonitorEvent::Idle;
        loop {
            let res =
                match tokio::time::timeout(Duration::from_secs(2), run_shell("mphelper mute_stat"))
                    .await
                {
                    Ok(Ok(res)) if res.exit_code == 0 => res,
                    other => {
                        let _ =
                            on_update(PlayingMonitorEvent::Unavailable(format!("{other:?}"))).await;
                        sleep(Duration::from_secs(2)).await;
                        continue;
                    }
                };
            let status = if res.stdout.contains("1") {
                PlayingMonitorEvent::Playing
            } else if res.stdout.contains("2") {
                PlayingMonitorEvent::Paused
            } else {
                PlayingMonitorEvent::Idle
            };

            if last_status != status {
                last_status = status.clone();
                let _ = on_update(status).await;
            }

            sleep(Duration::from_millis(500)).await;
        }
    }
}
