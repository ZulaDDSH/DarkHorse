use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use agent_protocol::{BoardCard, BoardColumn, CardId, ImplementationSummary, ProjectId, ThreadId};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::error::CoreError;
use crate::hierarchy::HierarchyStore;

pub const DEFAULT_BOARD_PROJECT_ID: &str = "default";

#[derive(Debug, Clone, Serialize, Deserialize)]
struct BoardAuditEntry {
    timestamp: DateTime<Utc>,
    action: String,
    card_id: CardId,
    column: BoardColumn,
}

#[derive(Debug)]
pub struct BoardStore {
    root_dir: PathBuf,
    lock: Mutex<()>,
}

impl BoardStore {
    pub fn new(root_dir: PathBuf) -> Self {
        Self {
            root_dir,
            lock: Mutex::new(()),
        }
    }

    pub fn from_hierarchy(hierarchy: &HierarchyStore) -> Self {
        Self::new(hierarchy.root_dir().to_path_buf())
    }

    pub fn for_workspace(workspace_dir: &Path) -> Self {
        Self::new(workspace_dir.join(".darkhorse").join("board"))
    }

    pub fn root_dir(&self) -> &Path {
        &self.root_dir
    }

    pub fn project_board_dir(&self, project_id: &ProjectId) -> PathBuf {
        self.root_dir
            .join(sanitize(project_id.as_str()))
            .join("board")
    }

    pub fn list_cards(
        &self,
        project_id: Option<&ProjectId>,
        column: Option<BoardColumn>,
    ) -> Result<Vec<BoardCard>, CoreError> {
        let _guard = self.acquire_lock()?;
        let mut cards = match project_id {
            Some(pid) => self.read_project_cards(pid)?,
            None => self.read_all_cards()?,
        };
        if let Some(col) = column {
            cards.retain(|c| c.column == col);
        }
        cards.sort_by(|a, b| {
            a.created_at
                .cmp(&b.created_at)
                .then_with(|| a.id.cmp(&b.id))
        });
        Ok(cards)
    }

    pub fn get_card(
        &self,
        project_id: &ProjectId,
        card_id: &CardId,
    ) -> Result<BoardCard, CoreError> {
        let _guard = self.acquire_lock()?;
        let cards = self.read_project_cards(project_id)?;
        cards
            .into_iter()
            .find(|c| &c.id == card_id)
            .ok_or_else(|| CoreError::CardNotFound(card_id.clone()))
    }

    pub fn find_card(&self, card_id: &CardId) -> Result<BoardCard, CoreError> {
        let _guard = self.acquire_lock()?;
        self.find_card_unlocked(card_id)
    }

    pub fn create_card(&self, card: BoardCard) -> Result<BoardCard, CoreError> {
        let _guard = self.acquire_lock()?;
        let mut cards = self.read_project_cards(&card.project_id)?;
        if cards.iter().any(|existing| existing.id == card.id) {
            return Err(CoreError::InvalidConfig(format!(
                "board card `{}` already exists",
                card.id
            )));
        }
        cards.push(card.clone());
        self.write_project_cards(&card.project_id, &cards)?;
        self.append_audit(&card.project_id, "create", &card)?;
        Ok(card)
    }

    pub fn claim_card(
        &self,
        project_id: Option<&ProjectId>,
        card_id: &CardId,
        thread_id: ThreadId,
    ) -> Result<BoardCard, CoreError> {
        let _guard = self.acquire_lock()?;
        let pid = self.resolve_project_id(project_id, card_id)?;
        let mut cards = self.read_project_cards(&pid)?;
        let card = cards
            .iter_mut()
            .find(|c| &c.id == card_id)
            .ok_or_else(|| CoreError::CardNotFound(card_id.clone()))?;

        if !matches!(card.column, BoardColumn::Pending | BoardColumn::Auto) {
            return Err(CoreError::InvalidCardTransition {
                card_id: card_id.clone(),
                from: card.column.to_string(),
                to: BoardColumn::InProgress.to_string(),
            });
        }

        card.column = BoardColumn::InProgress;
        card.assigned_thread_id = Some(thread_id);
        card.rejection_reason = None;
        card.updated_at = Utc::now();
        let updated = card.clone();
        self.write_project_cards(&pid, &cards)?;
        self.append_audit(&pid, "claim", &updated)?;
        Ok(updated)
    }

    pub fn set_plan(
        &self,
        project_id: Option<&ProjectId>,
        card_id: &CardId,
        plan: String,
    ) -> Result<BoardCard, CoreError> {
        let _guard = self.acquire_lock()?;
        let pid = self.resolve_project_id(project_id, card_id)?;
        let mut cards = self.read_project_cards(&pid)?;
        let card = cards
            .iter_mut()
            .find(|c| &c.id == card_id)
            .ok_or_else(|| CoreError::CardNotFound(card_id.clone()))?;
        card.plan = Some(plan);
        card.updated_at = Utc::now();
        let updated = card.clone();
        self.write_project_cards(&pid, &cards)?;
        self.append_audit(&pid, "set_plan", &updated)?;
        Ok(updated)
    }

    pub fn create_subtask(
        &self,
        project_id: Option<&ProjectId>,
        parent_card_id: &CardId,
        title: String,
        description: String,
    ) -> Result<BoardCard, CoreError> {
        let _guard = self.acquire_lock()?;
        let pid = self.resolve_project_id(project_id, parent_card_id)?;
        let mut cards = self.read_project_cards(&pid)?;
        if !cards.iter().any(|c| &c.id == parent_card_id) {
            return Err(CoreError::CardNotFound(parent_card_id.clone()));
        }
        let child = BoardCard::new_subtask(pid.clone(), parent_card_id.clone(), title, description);
        cards.push(child.clone());
        self.write_project_cards(&pid, &cards)?;
        self.append_audit(&pid, "create_subtask", &child)?;
        Ok(child)
    }

    pub fn submit_for_review(
        &self,
        project_id: Option<&ProjectId>,
        card_id: &CardId,
        summary: ImplementationSummary,
    ) -> Result<BoardCard, CoreError> {
        let _guard = self.acquire_lock()?;
        let pid = self.resolve_project_id(project_id, card_id)?;
        let mut cards = self.read_project_cards(&pid)?;
        let card = cards
            .iter_mut()
            .find(|c| &c.id == card_id)
            .ok_or_else(|| CoreError::CardNotFound(card_id.clone()))?;
        card.column = BoardColumn::InTesting;
        card.implementation_summary = Some(summary);
        card.updated_at = Utc::now();
        let updated = card.clone();
        self.write_project_cards(&pid, &cards)?;
        self.append_audit(&pid, "submit_for_review", &updated)?;
        Ok(updated)
    }

    pub fn move_card(
        &self,
        project_id: Option<&ProjectId>,
        card_id: &CardId,
        column: BoardColumn,
    ) -> Result<BoardCard, CoreError> {
        let _guard = self.acquire_lock()?;
        let pid = self.resolve_project_id(project_id, card_id)?;
        let mut cards = self.read_project_cards(&pid)?;
        let card = cards
            .iter_mut()
            .find(|c| &c.id == card_id)
            .ok_or_else(|| CoreError::CardNotFound(card_id.clone()))?;
        card.column = column;
        card.updated_at = Utc::now();
        let updated = card.clone();
        self.write_project_cards(&pid, &cards)?;
        self.append_audit(&pid, "move", &updated)?;
        Ok(updated)
    }

    pub fn set_worktree_info(
        &self,
        project_id: &ProjectId,
        card_id: &CardId,
        branch: Option<String>,
        diff: Option<String>,
    ) -> Result<BoardCard, CoreError> {
        let _guard = self.acquire_lock()?;
        let mut cards = self.read_project_cards(project_id)?;
        let card = cards
            .iter_mut()
            .find(|c| &c.id == card_id)
            .ok_or_else(|| CoreError::CardNotFound(card_id.clone()))?;
        if branch.is_some() {
            card.worktree_branch = branch;
        }
        if diff.is_some() {
            card.worktree_diff = diff;
        }
        card.updated_at = Utc::now();
        let updated = card.clone();
        self.write_project_cards(project_id, &cards)?;
        self.append_audit(project_id, "set_worktree", &updated)?;
        Ok(updated)
    }

    pub fn approve_merge(
        &self,
        project_id: Option<&ProjectId>,
        card_id: &CardId,
    ) -> Result<BoardCard, CoreError> {
        let _guard = self.acquire_lock()?;
        let pid = self.resolve_project_id(project_id, card_id)?;
        let mut cards = self.read_project_cards(&pid)?;
        let card = cards
            .iter_mut()
            .find(|c| &c.id == card_id)
            .ok_or_else(|| CoreError::CardNotFound(card_id.clone()))?;
        if card.column != BoardColumn::InTesting {
            return Err(CoreError::InvalidCardTransition {
                card_id: card_id.clone(),
                from: card.column.to_string(),
                to: BoardColumn::Completed.to_string(),
            });
        }
        card.column = BoardColumn::Completed;
        card.rejection_reason = None;
        card.updated_at = Utc::now();
        let updated = card.clone();
        self.write_project_cards(&pid, &cards)?;
        self.append_audit(&pid, "approve_merge", &updated)?;
        Ok(updated)
    }

    pub fn reject_card(
        &self,
        project_id: Option<&ProjectId>,
        card_id: &CardId,
        reason: Option<String>,
        target_column: Option<BoardColumn>,
    ) -> Result<BoardCard, CoreError> {
        let _guard = self.acquire_lock()?;
        let pid = self.resolve_project_id(project_id, card_id)?;
        let mut cards = self.read_project_cards(&pid)?;
        let card = cards
            .iter_mut()
            .find(|c| &c.id == card_id)
            .ok_or_else(|| CoreError::CardNotFound(card_id.clone()))?;
        card.column = target_column.unwrap_or(BoardColumn::Pending);
        card.rejection_reason = reason;
        card.updated_at = Utc::now();
        let updated = card.clone();
        self.write_project_cards(&pid, &cards)?;
        self.append_audit(&pid, "reject", &updated)?;
        Ok(updated)
    }

    fn acquire_lock(&self) -> Result<std::sync::MutexGuard<'_, ()>, CoreError> {
        self.lock
            .lock()
            .map_err(|_| CoreError::InvalidConfig("board store lock poisoned".to_owned()))
    }

    fn resolve_project_id(
        &self,
        project_id: Option<&ProjectId>,
        card_id: &CardId,
    ) -> Result<ProjectId, CoreError> {
        if let Some(pid) = project_id {
            return Ok(pid.clone());
        }
        let card = self.find_card_unlocked(card_id)?;
        Ok(card.project_id)
    }

    fn find_card_unlocked(&self, card_id: &CardId) -> Result<BoardCard, CoreError> {
        let cards = self.read_all_cards()?;
        cards
            .into_iter()
            .find(|c| &c.id == card_id)
            .ok_or_else(|| CoreError::CardNotFound(card_id.clone()))
    }

    fn read_project_cards(&self, project_id: &ProjectId) -> Result<Vec<BoardCard>, CoreError> {
        let path = self.project_board_dir(project_id).join("cards.json");
        if !path.is_file() {
            return Ok(Vec::new());
        }
        let raw = fs::read_to_string(&path)?;
        Ok(serde_json::from_str(&raw)?)
    }

    fn read_all_cards(&self) -> Result<Vec<BoardCard>, CoreError> {
        if !self.root_dir.exists() {
            return Ok(Vec::new());
        }
        let mut all = Vec::new();
        for entry in fs::read_dir(&self.root_dir)? {
            let entry = entry?;
            let path = entry.path().join("board").join("cards.json");
            if !path.is_file() {
                continue;
            }
            let raw = fs::read_to_string(&path)?;
            let mut cards: Vec<BoardCard> = serde_json::from_str(&raw)?;
            all.append(&mut cards);
        }
        Ok(all)
    }

    fn write_project_cards(
        &self,
        project_id: &ProjectId,
        cards: &[BoardCard],
    ) -> Result<(), CoreError> {
        let dir = self.project_board_dir(project_id);
        fs::create_dir_all(&dir)?;
        let path = dir.join("cards.json");
        let tmp = path.with_extension("json.tmp");
        let body = serde_json::to_vec_pretty(cards)?;
        fs::write(&tmp, body)?;
        fs::rename(&tmp, &path)?;
        Ok(())
    }

    fn append_audit(
        &self,
        project_id: &ProjectId,
        action: &str,
        card: &BoardCard,
    ) -> Result<(), CoreError> {
        let dir = self.project_board_dir(project_id);
        fs::create_dir_all(&dir)?;
        let path = dir.join("events.jsonl");
        let entry = BoardAuditEntry {
            timestamp: Utc::now(),
            action: action.to_owned(),
            card_id: card.id.clone(),
            column: card.column,
        };
        let mut line = serde_json::to_string(&entry)?;
        line.push('\n');
        let mut file = OpenOptions::new().create(true).append(true).open(&path)?;
        file.write_all(line.as_bytes())?;
        file.flush()?;
        Ok(())
    }
}

fn sanitize(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' {
                ch
            } else {
                '_'
            }
        })
        .collect();
    if cleaned.is_empty() {
        DEFAULT_BOARD_PROJECT_ID.to_owned()
    } else {
        cleaned
    }
}
