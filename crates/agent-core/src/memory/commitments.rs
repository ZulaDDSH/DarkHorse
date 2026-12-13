use std::collections::HashSet;
use std::fmt::Write as _;

use agent_protocol::{Commitment, CommitmentStatus, MemoryKind, ProjectId};
use chrono::{DateTime, Duration, NaiveDate, Utc};
use sha2::{Digest, Sha256};

use crate::memory::markdown::ParsedMemoryFile;

const MAX_COMMITMENTS_PER_NOTE: usize = 20;
const MAX_COMMITMENT_TEXT_LEN: usize = 280;

pub fn extract_commitments(entry: &ParsedMemoryFile) -> Vec<Commitment> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();

    for raw_line in entry.content.lines() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some(candidate) = extract_from_line(trimmed) {
            push_unique(&mut out, &mut seen, entry, &candidate);
            if out.len() >= MAX_COMMITMENTS_PER_NOTE {
                break;
            }
        }
    }

    if out.is_empty() && entry.kind == MemoryKind::Commitment {
        let fallback = entry
            .content
            .lines()
            .map(str::trim)
            .find(|line| !line.is_empty())
            .unwrap_or(entry.title.as_str());
        push_unique(&mut out, &mut seen, entry, fallback);
    }

    out
}

fn push_unique(
    out: &mut Vec<Commitment>,
    seen: &mut HashSet<String>,
    entry: &ParsedMemoryFile,
    raw_text: &str,
) {
    let cleaned = clean_text(raw_text);
    if cleaned.len() < 4 {
        return;
    }
    let normalized = normalize_key(&cleaned);
    if !seen.insert(normalized.clone()) {
        return;
    }
    let due_at = extract_due_date(&cleaned, entry.created_at);
    let id = deterministic_commitment_id(&entry.id, &normalized);
    out.push(Commitment {
        id,
        note_id: entry.id.clone(),
        project_id: entry.project_id.clone(),
        text: cleaned,
        due_at,
        status: CommitmentStatus::Open,
        snoozed_until: None,
        last_nudged_at: None,
    });
}

fn extract_from_line(line: &str) -> Option<String> {
    if let Some(rest) = line
        .strip_prefix("- [ ] ")
        .or_else(|| line.strip_prefix("* [ ] "))
        .or_else(|| line.strip_prefix("[ ] "))
    {
        return Some(rest.trim().to_owned());
    }

    let stripped_bullet = line
        .strip_prefix("- ")
        .or_else(|| line.strip_prefix("* "))
        .unwrap_or(line)
        .trim();

    let upper = stripped_bullet.to_ascii_uppercase();
    for prefix in [
        "TODO:",
        "ACTION:",
        "FOLLOW-UP:",
        "FOLLOW UP:",
        "COMMITMENT:",
        "NEXT:",
        "REMIND:",
    ] {
        if upper.starts_with(prefix) {
            let after = stripped_bullet[prefix.len()..].trim();
            if !after.is_empty() {
                return Some(after.to_owned());
            }
        }
    }

    let lower = stripped_bullet.to_ascii_lowercase();
    let triggers = [
        "i will ",
        "i'll ",
        "we will ",
        "we need to ",
        "need to ",
        "remember to ",
        "follow up ",
        "promised to ",
        "don't forget to ",
        "make sure to ",
        "action item:",
    ];
    if triggers.iter().any(|trigger| lower.contains(trigger)) {
        return Some(stripped_bullet.to_owned());
    }

    None
}

fn clean_text(raw: &str) -> String {
    let collapsed = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.len() <= MAX_COMMITMENT_TEXT_LEN {
        return collapsed;
    }
    let mut end = MAX_COMMITMENT_TEXT_LEN;
    while end > 0 && !collapsed.is_char_boundary(end) {
        end -= 1;
    }
    collapsed[..end].trim_end().to_owned()
}

fn normalize_key(text: &str) -> String {
    text.to_ascii_lowercase()
        .chars()
        .filter(|ch| ch.is_ascii_alphanumeric() || ch.is_ascii_whitespace())
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn deterministic_commitment_id(note_id: &str, normalized_text: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(note_id.as_bytes());
    hasher.update(b"::");
    hasher.update(normalized_text.as_bytes());
    let digest = hasher.finalize();
    let hex = digest.iter().take(6).fold(String::new(), |mut acc, b| {
        let _ = write!(acc, "{b:02x}");
        acc
    });
    format!("cmt-{hex}")
}

fn extract_due_date(text: &str, reference: DateTime<Utc>) -> Option<DateTime<Utc>> {
    for token in text.split_whitespace() {
        let trimmed = token.trim_matches(|ch: char| !ch.is_ascii_alphanumeric() && ch != '-');
        if trimmed.len() == 10
            && let Ok(date) = NaiveDate::parse_from_str(trimmed, "%Y-%m-%d")
            && let Some(dt) = date.and_hms_opt(17, 0, 0)
        {
            return Some(DateTime::from_naive_utc_and_offset(dt, Utc));
        }
    }
    let lower = text.to_ascii_lowercase();
    if lower.contains("tomorrow") {
        return Some(reference + Duration::days(1));
    }
    if lower.contains("next week") {
        return Some(reference + Duration::days(7));
    }
    None
}

pub fn commitment_matches_filter(
    commitment: &Commitment,
    project_id: Option<&ProjectId>,
    status: Option<CommitmentStatus>,
    include_snoozed: bool,
    now: DateTime<Utc>,
) -> bool {
    if let Some(pid) = project_id
        && commitment.project_id.as_ref() != Some(pid)
    {
        return false;
    }
    if let Some(target_status) = status {
        return commitment.status == target_status;
    }
    match commitment.status {
        CommitmentStatus::Open => true,
        CommitmentStatus::Snoozed => {
            include_snoozed || commitment.snoozed_until.is_some_and(|until| until <= now)
        }
        _ => false,
    }
}
