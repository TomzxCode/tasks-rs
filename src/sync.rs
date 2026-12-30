use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use serde::Serialize;

use crate::caldav;
use crate::AppState;

pub struct SyncCoordinator {
    pending: Mutex<HashSet<i64>>,
    notify: tokio::sync::Notify,
    lock: tokio::sync::Mutex<()>,
    syncing: AtomicBool,
    last_sync_at: Mutex<Option<String>>,
    started: AtomicBool,
}

impl SyncCoordinator {
    pub fn new() -> Self {
        Self {
            pending: Mutex::new(HashSet::new()),
            notify: tokio::sync::Notify::new(),
            lock: tokio::sync::Mutex::new(()),
            syncing: AtomicBool::new(false),
            last_sync_at: Mutex::new(None),
            started: AtomicBool::new(false),
        }
    }

    pub fn request(&self, list_id: i64) {
        if let Ok(mut pending) = self.pending.lock() {
            pending.insert(list_id);
        }
        self.notify.notify_one();
    }

    pub fn take_pending(&self) -> Vec<i64> {
        let mut ids: Vec<i64> = self
            .pending
            .lock()
            .map(|mut pending| pending.drain().collect())
            .unwrap_or_default();
        ids.sort_unstable();
        ids
    }

    pub async fn lock(&self) -> tokio::sync::MutexGuard<'_, ()> {
        self.lock.lock().await
    }

    pub async fn notified(&self) {
        self.notify.notified().await;
    }

    pub fn set_syncing(&self, value: bool) {
        self.syncing.store(value, Ordering::SeqCst);
    }

    pub fn is_syncing(&self) -> bool {
        self.syncing.load(Ordering::SeqCst)
    }

    pub fn set_last_sync(&self, timestamp: String) {
        if let Ok(mut guard) = self.last_sync_at.lock() {
            *guard = Some(timestamp);
        }
    }

    pub fn last_sync_at(&self) -> Option<String> {
        self.last_sync_at
            .lock()
            .ok()
            .and_then(|guard| guard.clone())
    }

    fn mark_started(&self) -> bool {
        !self.started.swap(true, Ordering::SeqCst)
    }
}

#[derive(Serialize)]
pub struct SyncStatusResponse {
    pub revision: u64,
    pub syncing: bool,
    pub last_sync_at: Option<String>,
}

pub fn status(state: &AppState) -> SyncStatusResponse {
    SyncStatusResponse {
        revision: state.revision(),
        syncing: state.sync_coord.is_syncing(),
        last_sync_at: state.sync_coord.last_sync_at(),
    }
}

/// Starts the background worker that debounces local changes and pulls remote
/// changes on a fixed interval. Calling it more than once is a no-op.
pub fn start_worker(state: &AppState, interval: Duration, debounce: Duration) {
    if !state.sync_coord.mark_started() {
        return;
    }
    let state = state.clone();
    tokio::spawn(async move {
        let _ = caldav::sync_all_lists(&state).await;
        let mut ticker = tokio::time::interval(interval);
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        ticker.tick().await;
        loop {
            tokio::select! {
                _ = state.sync_coord.notified() => {
                    tokio::time::sleep(debounce).await;
                    let ids = state.sync_coord.take_pending();
                    if !ids.is_empty() {
                        let _ = caldav::sync_lists(&state, &ids).await;
                    }
                }
                _ = ticker.tick() => {
                    let _ = state.sync_coord.take_pending();
                    let _ = caldav::sync_all_lists(&state).await;
                }
            }
        }
    });
}
