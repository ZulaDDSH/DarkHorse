use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use eframe::egui;
use tokio::runtime::Handle;
use tokio::sync::broadcast::error::RecvError;

use crate::bridge::DesktopApp;
use crate::state::StudioSnapshot;

#[derive(Debug, Clone)]
pub struct SnapshotCache {
    snapshot: Arc<Mutex<StudioSnapshot>>,
}

impl SnapshotCache {
    pub fn new(snapshot: StudioSnapshot) -> Self {
        Self {
            snapshot: Arc::new(Mutex::new(snapshot)),
        }
    }

    pub fn load(&self) -> StudioSnapshot {
        self.lock().clone()
    }

    pub fn store(&self, snapshot: StudioSnapshot) {
        *self.lock() = snapshot;
    }

    fn lock(&self) -> MutexGuard<'_, StudioSnapshot> {
        self.snapshot.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

pub fn spawn_event_pump(
    app: &DesktopApp,
    cache: &SnapshotCache,
    ctx: egui::Context,
    runtime: &Handle,
) {
    let bridge = app.clone();
    let cache = cache.clone();
    let mut events = bridge.subscribe();
    runtime.spawn(async move {
        while let Ok(_) | Err(RecvError::Lagged(_)) = events.recv().await {
            cache.store(bridge.snapshot().await);
            ctx.request_repaint();
        }
    });
}
