pub mod embedded;
pub mod events;
pub mod rpc;
pub mod ws;

use std::collections::HashMap;
use std::sync::Arc;

use tokio::sync::{RwLock, broadcast, mpsc};

use crate::state::{DesktopConfig, RuntimeMetrics, StudioStore};

pub use embedded::{EmbeddedHarness, embedded_provider};

pub const HARNESS_DISCONNECTED_CODE: i32 = -32001;

pub const UPSTREAM_TIMEOUT_CODE: i32 = -32002;

pub(crate) const BROADCAST_CAPACITY: usize = 256;

#[derive(Debug, Clone)]
pub struct DesktopApp {
    pub(crate) config: Arc<DesktopConfig>,
    pub(crate) store: Arc<RwLock<StudioStore>>,
    pub(crate) metrics: Arc<RuntimeMetrics>,
    pub(crate) broadcast_tx: broadcast::Sender<String>,
    pub(crate) upstream_tx: Arc<RwLock<Option<mpsc::Sender<agent_protocol::JsonRpcRequest>>>>,
    pub(crate) pending: Arc<RwLock<rpc::PendingMap>>,
}

impl DesktopApp {
    pub fn new(config: DesktopConfig) -> Self {
        let store = StudioStore::new(&config);
        let (broadcast_tx, _) = broadcast::channel(BROADCAST_CAPACITY);
        Self {
            config: Arc::new(config),
            store: Arc::new(RwLock::new(store)),
            metrics: Arc::new(RuntimeMetrics::default()),
            broadcast_tx,
            upstream_tx: Arc::new(RwLock::new(None)),
            pending: Arc::new(RwLock::new(HashMap::new())),
        }
    }

    pub fn config(&self) -> &DesktopConfig {
        &self.config
    }

    pub fn metrics(&self) -> &RuntimeMetrics {
        &self.metrics
    }

    pub fn next_request_id(&self) -> String {
        self.metrics.next_internal_id()
    }

    pub fn subscribe(&self) -> broadcast::Receiver<String> {
        self.broadcast_tx.subscribe()
    }
}
