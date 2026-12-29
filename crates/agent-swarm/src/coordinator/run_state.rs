use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize};
use std::sync::{Arc, Mutex, PoisonError};

use agent_protocol::{ThreadId, TurnId};
use tokio::sync::OwnedMutexGuard;

const TRACKED_TURNS: usize = 128;

/// Tokens and model steps spent so far by every agent counted against one budget.
#[derive(Debug, Clone, Default)]
pub(super) struct RunCounters {
    pub(super) tokens: Arc<AtomicU64>,
    pub(super) steps: Arc<AtomicUsize>,
}

type TurnEntry = ((ThreadId, TurnId), RunCounters);

/// Counters of the most recent turns, so that spawn calls in one turn accumulate.
#[derive(Debug, Clone, Default)]
pub(super) struct TurnLedger(Arc<Mutex<VecDeque<TurnEntry>>>);

impl TurnLedger {
    pub(super) fn counters(&self, thread_id: &ThreadId, turn_id: &TurnId) -> RunCounters {
        let mut turns = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((_, counters)) = turns
            .iter()
            .find(|((thread, turn), _)| thread == thread_id && turn == turn_id)
        {
            return counters.clone();
        }
        if turns.len() >= TRACKED_TURNS {
            turns.pop_front();
        }
        let counters = RunCounters::default();
        turns.push_back(((thread_id.clone(), turn_id.clone()), counters.clone()));
        counters
    }
}

type RootLock = Arc<tokio::sync::Mutex<()>>;

/// One writer at a time per workspace root.
#[derive(Debug, Clone, Default)]
pub(super) struct WriterLocks(Arc<Mutex<HashMap<PathBuf, RootLock>>>);

impl WriterLocks {
    pub(super) async fn acquire(&self, root: &Path) -> OwnedMutexGuard<()> {
        let lock = {
            let mut roots = self.0.lock().unwrap_or_else(PoisonError::into_inner);
            roots.retain(|_, lock| Arc::strong_count(lock) > 1);
            Arc::clone(roots.entry(root.to_path_buf()).or_default())
        };
        lock.lock_owned().await
    }
}
