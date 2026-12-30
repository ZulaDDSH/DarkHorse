//! Keeps an embedded harness reboot from racing new turns and swarm runs.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

/// `booting` refuses new turn and swarm starts; `swarm_runs` counts runs that bypass the runtime's turn map.
#[derive(Debug, Default)]
pub(super) struct RebootGate {
    booting: AtomicBool,
    swarm_runs: AtomicUsize,
}

/// Coalesces MCP roster changes so at most one reconnect worker waits at a time.
#[derive(Debug, Default)]
pub(super) struct McpRebootQueue {
    requested: AtomicBool,
    running: AtomicBool,
}

impl McpRebootQueue {
    /// Records a change and returns true when the caller should start the worker.
    pub(super) fn request(&self) -> bool {
        self.requested.store(true, Ordering::SeqCst);
        self.running
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_ok()
    }

    /// Consumes the pending change; false means there is nothing to boot for.
    pub(super) fn take(&self) -> bool {
        self.requested.swap(false, Ordering::SeqCst)
    }

    /// Releases the worker; true means a change arrived during release, so keep working.
    pub(super) fn release(&self) -> bool {
        self.running.store(false, Ordering::SeqCst);
        if !self.requested.load(Ordering::SeqCst) {
            return false;
        }
        self.running
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_ok()
    }
}

/// Held for the life of one in-process swarm run.
#[derive(Debug)]
pub(super) struct SwarmRunTicket {
    gate: Arc<RebootGate>,
}

impl Drop for SwarmRunTicket {
    fn drop(&mut self) {
        self.gate.swarm_runs.fetch_sub(1, Ordering::SeqCst);
    }
}

impl RebootGate {
    pub(super) fn set_booting(&self, booting: bool) {
        self.booting.store(booting, Ordering::SeqCst);
    }

    pub(super) fn is_booting(&self) -> bool {
        self.booting.load(Ordering::SeqCst)
    }

    pub(super) fn swarm_runs_active(&self) -> bool {
        self.swarm_runs.load(Ordering::SeqCst) > 0
    }

    /// Counts the run before reading `booting`, so a reboot either sees the run or the run is refused.
    pub(super) fn admit_swarm_run(gate: &Arc<Self>) -> Option<SwarmRunTicket> {
        gate.swarm_runs.fetch_add(1, Ordering::SeqCst);
        let ticket = SwarmRunTicket {
            gate: Arc::clone(gate),
        };
        if gate.is_booting() {
            None
        } else {
            Some(ticket)
        }
    }
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use std::sync::Arc;

    use super::{McpRebootQueue, RebootGate};

    #[test]
    fn swarm_run_during_a_reboot_is_refused_and_leaves_no_count() {
        let gate = Arc::new(RebootGate::default());
        gate.set_booting(true);
        assert!(RebootGate::admit_swarm_run(&gate).is_none());
        assert!(!gate.swarm_runs_active());
    }

    #[test]
    fn admitted_swarm_run_holds_the_reboot_until_it_ends() {
        let gate = Arc::new(RebootGate::default());
        let ticket = RebootGate::admit_swarm_run(&gate).expect("run admitted while idle");
        assert!(gate.swarm_runs_active());
        drop(ticket);
        assert!(!gate.swarm_runs_active());
    }

    #[test]
    fn repeated_mcp_changes_share_one_reconnect_worker() {
        let queue = McpRebootQueue::default();
        assert!(queue.request());
        assert!(!queue.request());
        assert!(!queue.request());
        assert!(queue.take());
        assert!(!queue.take());
        assert!(!queue.release());
    }

    #[test]
    fn a_change_during_worker_release_restarts_the_worker() {
        let queue = McpRebootQueue::default();
        assert!(queue.request());
        assert!(queue.take());
        assert!(!queue.request());
        assert!(queue.release());
        assert!(queue.take());
        assert!(!queue.release());
    }
}
