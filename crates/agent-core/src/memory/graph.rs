use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;

use agent_protocol::{
    GraphNode, GraphProject, GraphSnapshot, MemoryEdge, MemoryEdgeKind, MemoryEntry, Project,
    ProjectId,
};

use crate::hierarchy::HierarchyStore;
use crate::memory::error::MemoryError;
use crate::memory::store::{MemoryStore, project_memory_dir};

const MAX_SEMANTIC_EDGES_PER_NODE: usize = 3;
const MIN_SEMANTIC_JACCARD: f32 = 0.30;

#[allow(clippy::too_many_lines)]
pub fn build_graph_snapshot(
    store: &MemoryStore,
    hierarchy: Option<&HierarchyStore>,
    project_filter: Option<&ProjectId>,
) -> Result<GraphSnapshot, MemoryError> {
    let mut projects_by_id: HashMap<ProjectId, Project> = HashMap::new();
    let mut all_entries: BTreeMap<String, MemoryEntry> = BTreeMap::new();

    for entry in store.list_filtered(None, None, false, Some(5000))? {
        all_entries.insert(entry.id.clone(), entry);
    }

    if let Some(h) = hierarchy
        && let Ok(projects) = h.list_projects(None)
    {
        for project in projects {
            let proj_dir = project_memory_dir(Path::new(&project.workspace_root));
            let proj_store = MemoryStore::new(store.global_dir().to_path_buf(), Some(proj_dir));
            if let Ok(entries) = proj_store.list_filtered(
                Some(agent_protocol::MemoryScope::Project),
                None,
                false,
                Some(5000),
            ) {
                for mut entry in entries {
                    if entry.project_id.is_none() {
                        entry.project_id = Some(project.id.clone());
                    }
                    all_entries.entry(entry.id.clone()).or_insert(entry);
                }
            }
            projects_by_id.insert(project.id.clone(), project);
        }
    }

    let mut entries: Vec<MemoryEntry> = all_entries.into_values().collect();
    if let Some(pid) = project_filter {
        entries.retain(|entry| entry.project_id.as_ref() == Some(pid));
    }

    let known_ids: HashSet<String> = entries.iter().map(|e| e.id.clone()).collect();
    let mut edges: Vec<MemoryEdge> = Vec::new();
    let mut seen_edges: HashSet<(String, String, MemoryEdgeKind)> = HashSet::new();

    for entry in &entries {
        for dst in &entry.links {
            if known_ids.contains(dst) && dst != &entry.id {
                push_edge(
                    &mut edges,
                    &mut seen_edges,
                    entry.id.clone(),
                    dst.clone(),
                    MemoryEdgeKind::Explicit,
                    1.0,
                );
            }
        }
        if let Some(sup) = &entry.supersedes
            && known_ids.contains(sup)
            && sup != &entry.id
        {
            push_edge(
                &mut edges,
                &mut seen_edges,
                entry.id.clone(),
                sup.clone(),
                MemoryEdgeKind::Supersedes,
                1.0,
            );
        }
    }

    let mut by_project: HashMap<ProjectId, Vec<String>> = HashMap::new();
    for entry in &entries {
        if let Some(pid) = &entry.project_id {
            by_project
                .entry(pid.clone())
                .or_default()
                .push(entry.id.clone());
        }
    }
    for ids in by_project.values_mut() {
        ids.sort();
        for pair in ids.windows(2) {
            if let [a, b] = pair {
                push_edge(
                    &mut edges,
                    &mut seen_edges,
                    a.clone(),
                    b.clone(),
                    MemoryEdgeKind::SameProject,
                    0.35,
                );
            }
        }
    }

    add_semantic_edges(&entries, &mut edges, &mut seen_edges);

    let mut link_counts: HashMap<String, usize> = HashMap::new();
    for edge in &edges {
        if edge.kind == MemoryEdgeKind::Explicit || edge.kind == MemoryEdgeKind::Supersedes {
            *link_counts.entry(edge.src_id.clone()).or_insert(0) += 1;
            *link_counts.entry(edge.dst_id.clone()).or_insert(0) += 1;
        }
    }

    let mut project_counts: HashMap<ProjectId, usize> = HashMap::new();
    let mut nodes: Vec<GraphNode> = Vec::with_capacity(entries.len());
    for entry in &entries {
        let project_name = entry.project_id.as_ref().map(|pid| {
            *project_counts.entry(pid.clone()).or_insert(0) += 1;
            projects_by_id
                .get(pid)
                .map_or_else(|| pid.as_str().to_owned(), |p| p.name.clone())
        });
        nodes.push(GraphNode {
            id: entry.id.clone(),
            title: entry.title.clone(),
            project_id: entry.project_id.clone(),
            project_name,
            topic: entry.topic.clone(),
            kind: entry.kind,
            created_at: entry.created_at,
            link_count: link_counts.get(&entry.id).copied().unwrap_or(0),
            pinned: entry.pinned,
        });
    }

    nodes.sort_by(|a, b| {
        a.created_at
            .cmp(&b.created_at)
            .then_with(|| a.id.cmp(&b.id))
    });

    let mut graph_projects: Vec<GraphProject> = Vec::new();
    let mut emitted_projects: HashSet<ProjectId> = HashSet::new();
    for (pid, project) in &projects_by_id {
        if project_filter.is_some_and(|filter| filter != pid) {
            continue;
        }
        emitted_projects.insert(pid.clone());
        graph_projects.push(GraphProject {
            id: pid.clone(),
            name: project.name.clone(),
            note_count: project_counts.get(pid).copied().unwrap_or(0),
        });
    }
    for (pid, count) in project_counts {
        if emitted_projects.insert(pid.clone()) {
            graph_projects.push(GraphProject {
                name: pid.as_str().to_owned(),
                id: pid,
                note_count: count,
            });
        }
    }
    graph_projects.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.id.cmp(&b.id)));

    Ok(GraphSnapshot {
        nodes,
        edges,
        projects: graph_projects,
    })
}

fn push_edge(
    edges: &mut Vec<MemoryEdge>,
    seen: &mut HashSet<(String, String, MemoryEdgeKind)>,
    src_id: String,
    dst_id: String,
    kind: MemoryEdgeKind,
    weight: f32,
) {
    let key = match kind {
        MemoryEdgeKind::Explicit | MemoryEdgeKind::Supersedes => {
            (src_id.clone(), dst_id.clone(), kind)
        }
        _ => {
            if src_id <= dst_id {
                (src_id.clone(), dst_id.clone(), kind)
            } else {
                (dst_id.clone(), src_id.clone(), kind)
            }
        }
    };
    if seen.insert(key) {
        edges.push(MemoryEdge {
            src_id,
            dst_id,
            kind,
            weight,
        });
    }
}

fn add_semantic_edges(
    entries: &[MemoryEntry],
    edges: &mut Vec<MemoryEdge>,
    seen: &mut HashSet<(String, String, MemoryEdgeKind)>,
) {
    if entries.len() < 2 || entries.len() > 1500 {
        return;
    }
    let token_sets: Vec<HashSet<String>> = entries.iter().map(extract_note_tokens).collect();

    for (i, a_tokens) in token_sets.iter().enumerate() {
        if a_tokens.is_empty() {
            continue;
        }
        let mut candidates: Vec<(usize, f32)> = Vec::new();
        for (j, b_tokens) in token_sets.iter().enumerate().skip(i + 1) {
            if b_tokens.is_empty() {
                continue;
            }
            let intersection = a_tokens.intersection(b_tokens).count();
            if intersection < 2 {
                continue;
            }
            let union = a_tokens.len() + b_tokens.len() - intersection;
            if union == 0 {
                continue;
            }
            #[allow(clippy::cast_precision_loss)]
            let jaccard = (intersection as f32) / (union as f32);
            if jaccard >= MIN_SEMANTIC_JACCARD {
                candidates.push((j, jaccard));
            }
        }
        candidates.sort_by(|x, y| y.1.total_cmp(&x.1));
        for (j, score) in candidates.into_iter().take(MAX_SEMANTIC_EDGES_PER_NODE) {
            push_edge(
                edges,
                seen,
                entries[i].id.clone(),
                entries[j].id.clone(),
                MemoryEdgeKind::Semantic,
                score,
            );
        }
    }
}

pub(crate) fn extract_note_tokens(entry: &MemoryEntry) -> HashSet<String> {
    const STOP: &[&str] = &[
        "the", "and", "for", "with", "that", "this", "from", "have", "will", "into", "about",
        "when", "where", "what", "which", "your", "their", "there", "been", "were", "also",
    ];
    let mut tokens = HashSet::new();
    for tag in &entry.tags {
        let t = tag.trim().to_ascii_lowercase();
        if t.len() >= 2 {
            tokens.insert(t);
        }
    }
    if let Some(topic) = &entry.topic {
        let t = topic.trim().to_ascii_lowercase();
        if t.len() >= 2 {
            tokens.insert(t);
        }
    }
    for word in entry
        .title
        .split(|c: char| !c.is_alphanumeric() && c != '_' && c != '-')
    {
        let w = word.to_ascii_lowercase();
        if w.len() >= 3 && !STOP.contains(&w.as_str()) {
            tokens.insert(w);
        }
    }
    tokens
}
