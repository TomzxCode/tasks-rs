use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::Serialize;

use crate::caldav;
use crate::db;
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

fn lists_due_for_pull(
    state: &AppState,
    last_pull: &mut HashMap<i64, Instant>,
    initial: bool,
) -> Vec<i64> {
    let Ok(conn) = state.db.lock() else {
        return Vec::new();
    };
    let accounts = db::all_accounts(&conn).unwrap_or_default();
    let lists = db::all_lists(&conn).unwrap_or_default();
    drop(conn);
    let now = Instant::now();
    let mut active_ids = HashSet::new();
    let mut due = Vec::new();
    for account in &accounts {
        active_ids.insert(account.id);
        let interval = account.sync_interval_secs;
        match last_pull.get(&account.id).copied() {
            None => {
                if initial && interval > 0 {
                    due.extend(
                        lists
                            .iter()
                            .filter(|list| {
                                list.caldav_account_id == Some(account.id)
                                    && list.caldav_url.is_some()
                            })
                            .map(|list| list.id),
                    );
                }
                last_pull.insert(account.id, now);
            }
            Some(previous) => {
                if interval > 0 && previous.elapsed() >= Duration::from_secs(interval) {
                    due.extend(
                        lists
                            .iter()
                            .filter(|list| {
                                list.caldav_account_id == Some(account.id)
                                    && list.caldav_url.is_some()
                            })
                            .map(|list| list.id),
                    );
                    last_pull.insert(account.id, now);
                }
            }
        }
    }
    last_pull.retain(|account_id, _| active_ids.contains(account_id));
    due.sort_unstable();
    due.dedup();
    due
}

/// Starts the background worker that debounces local changes and pulls each
/// account on its own configured interval. Calling it more than once is a no-op.
pub fn start_worker(state: &AppState, tick: Duration, debounce: Duration) {
    if !state.sync_coord.mark_started() {
        return;
    }
    let state = state.clone();
    tokio::spawn(async move {
        let mut last_pull: HashMap<i64, Instant> = HashMap::new();
        let initial_due = lists_due_for_pull(&state, &mut last_pull, true);
        if !initial_due.is_empty() {
            let _ = caldav::sync_lists(&state, &initial_due).await;
        }
        let mut ticker = tokio::time::interval(tick);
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
                    let due = lists_due_for_pull(&state, &mut last_pull, false);
                    if !due.is_empty() {
                        let _ = caldav::sync_lists(&state, &due).await;
                    }
                }
            }
        }
    });
}
