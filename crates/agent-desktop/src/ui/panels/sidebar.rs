use agent_protocol::ThreadRole;
use eframe::egui::{self, Align, Layout, RichText};

use crate::state::{HarnessConnectionState, StudioSnapshot};
use crate::ui::UiAction;
use crate::ui::panels::widgets;
use crate::ui::selection::{Selection, thread_title};
use crate::ui::theme;

pub fn show(
    ui: &mut egui::Ui,
    snapshot: &StudioSnapshot,
    selection: &mut Selection,
    actions: &mut Vec<UiAction>,
) {
    workspace_section(ui, snapshot);
    ui.add_space(theme::SPACE_MD);
    ui.separator();
    ui.add_space(theme::SPACE_SM);

    ui.label(widgets::section_title("Projects"));
    ui.add_space(theme::SPACE_XS);
    if snapshot.hierarchy.projects.is_empty() {
        ui.label(widgets::muted("No projects yet."));
        ui.label(widgets::mono(
            "darkhorse project create <name> --workspace .",
        ));
    }
    for project_view in &snapshot.hierarchy.projects {
        let selected = selection.project.as_ref() == Some(&project_view.project.id);
        if ui
            .selectable_label(
                selected,
                RichText::new(&project_view.project.name).size(12.5),
            )
            .clicked()
        {
            selection.project = Some(project_view.project.id.clone());
            selection.session = project_view
                .sessions
                .first()
                .map(|view| view.session.id.clone());
            selection.thread = project_view
                .sessions
                .first()
                .and_then(|view| view.threads.first())
                .map(|info| info.id.clone());
        }
        if selected {
            sessions(ui, project_view, selection);
        }
    }

    ui.add_space(theme::SPACE_MD);
    ui.separator();
    ui.add_space(theme::SPACE_SM);
    ui.horizontal(|ui| {
        ui.label(widgets::section_title("Threads"));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if widgets::primary(ui, "New Thread").clicked() {
                actions.push(UiAction::CreateThread);
            }
        });
    });
    thread_list(ui, snapshot, selection);

    ui.add_space(theme::SPACE_LG);
    harness_status(ui, snapshot);
}

fn workspace_section(ui: &mut egui::Ui, snapshot: &StudioSnapshot) {
    ui.label(widgets::section_title("Workspace"));
    ui.label(
        RichText::new(
            snapshot
                .workspace
                .clone()
                .unwrap_or_else(|| "local workspace".to_owned()),
        )
        .size(11.0)
        .color(theme::TEXT_MUTED),
    );
}

fn sessions(
    ui: &mut egui::Ui,
    project_view: &agent_protocol::ProjectView,
    selection: &mut Selection,
) {
    for session_view in &project_view.sessions {
        let session_selected = selection.session.as_ref() == Some(&session_view.session.id);
        ui.horizontal(|ui| {
            ui.add_space(theme::SPACE_MD);
            let label = format!(
                "{}  ·  {}",
                session_view.session.title,
                session_view.session.status.as_str()
            );
            if ui
                .selectable_label(
                    session_selected,
                    RichText::new(label).size(11.5).color(theme::TEXT_MUTED),
                )
                .clicked()
            {
                selection.session = Some(session_view.session.id.clone());
                selection.thread = session_view.threads.first().map(|info| info.id.clone());
            }
        });

        for info in &session_view.threads {
            ui.horizontal(|ui| {
                ui.add_space(theme::SPACE_LG);
                let selected = selection.thread.as_ref() == Some(&info.id);
                let label = format!("{}  {}", role_marker(info.role), info.title);
                if ui
                    .selectable_label(selected, RichText::new(label).size(11.5))
                    .clicked()
                {
                    selection.thread = Some(info.id.clone());
                    selection.session = Some(session_view.session.id.clone());
                }
            });
        }
    }
}

fn thread_list(ui: &mut egui::Ui, snapshot: &StudioSnapshot, selection: &mut Selection) {
    if snapshot.threads.is_empty() {
        ui.label(widgets::muted("No live threads."));
    }
    for view in &snapshot.threads {
        let thread_id = &view.summary.thread_id;
        let selected = selection.thread.as_ref() == Some(thread_id);
        let label = format!("{}  ·  {}", thread_title(view), view.status_label);
        if ui
            .selectable_label(selected, RichText::new(label).size(11.5))
            .clicked()
        {
            selection.thread = Some(thread_id.clone());
        }
    }
}

fn harness_status(ui: &mut egui::Ui, snapshot: &StudioSnapshot) {
    let (color, label) = match snapshot.harness_status {
        HarnessConnectionState::Connected => (theme::SUCCESS, "harness connected"),
        HarnessConnectionState::Connecting => (theme::WARNING, "connecting"),
        HarnessConnectionState::Disconnected => (theme::DANGER, "harness offline"),
    };
    ui.horizontal(|ui| {
        widgets::status_dot(ui, color);
        ui.label(RichText::new(label).size(11.0).color(theme::TEXT_MUTED));
    });
    ui.label(widgets::mono(snapshot.harness_url.clone()));
    if let Some(error) = snapshot.last_error.as_deref() {
        ui.label(
            RichText::new(error)
                .size(11.0)
                .color(theme::TEXT_DIM)
                .italics(),
        );
    }
}

fn role_marker(role: ThreadRole) -> &'static str {
    match role {
        ThreadRole::Master => "M",
        ThreadRole::Worker => "W",
        _ => "-",
    }
}
