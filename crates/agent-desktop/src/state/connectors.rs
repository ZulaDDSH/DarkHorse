use agent_protocol::{ConnectorStatus, HierarchySnapshotResult, McpServerConfig};

use super::StudioStore;
use super::types::HarnessConnectionState;

impl StudioStore {
    pub fn set_harness_status(&mut self, status: HarnessConnectionState, error: Option<String>) {
        self.harness_status = status;
        self.last_error = error;
    }

    pub fn set_connectors(&mut self, connectors: Vec<ConnectorStatus>) {
        self.connectors = connectors;
    }

    pub fn set_mcp_servers(&mut self, servers: Vec<McpServerConfig>) {
        self.mcp_servers = servers;
    }

    pub fn upsert_mcp_server(&mut self, server: McpServerConfig) {
        if let Some(existing) = self
            .mcp_servers
            .iter_mut()
            .find(|item| item.name == server.name)
        {
            *existing = server;
        } else {
            self.mcp_servers.push(server);
        }
    }

    pub fn set_hierarchy(&mut self, hierarchy: HierarchySnapshotResult) {
        let mut infos = Vec::new();
        for project in &hierarchy.projects {
            for session in &project.sessions {
                infos.extend(session.threads.iter().cloned());
            }
        }
        self.hierarchy = hierarchy;
        for info in &infos {
            self.upsert_thread_info(info);
        }
    }

    pub fn hierarchy(&self) -> &HierarchySnapshotResult {
        &self.hierarchy
    }
}
