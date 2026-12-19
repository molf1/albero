use eframe::egui::{self, Color32, RichText};

use crate::git::{BranchKind, Commit, Head, RepositoryOverview};

pub(crate) const BACKGROUND: Color32 = Color32::from_rgb(11, 15, 12);
const ACCENT: Color32 = Color32::from_rgb(126, 217, 87);
const MUTED: Color32 = Color32::from_rgb(122, 138, 126);
const ERROR: Color32 = Color32::from_rgb(230, 120, 100);

pub fn apply_theme(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::dark();
    visuals.panel_fill = BACKGROUND;
    visuals.window_fill = BACKGROUND;
    ctx.set_theme(egui::Theme::Dark);
    ctx.set_visuals(visuals);
}

pub fn path_bar(ui: &mut egui::Ui, path: &mut String) -> bool {
    let mut open = false;
    ui.horizontal(|ui| {
        ui.label(RichText::new("Repository").monospace().color(MUTED));
        let field_width = (ui.available_width() - 68.0).max(120.0);
        let response = ui.add(
            egui::TextEdit::singleline(path)
                .desired_width(field_width)
                .hint_text("path to a Git repository"),
        );
        if response.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter)) {
            open = true;
        }
        if ui.button("Open").clicked() {
            open = true;
        }
    });
    open
}

pub fn error(ui: &mut egui::Ui, message: &str) {
    ui.label(RichText::new(message).monospace().color(ERROR));
}

pub fn overview(ui: &mut egui::Ui, overview: &RepositoryOverview) {
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            field(
                ui,
                "Worktree",
                overview
                    .worktree
                    .as_ref()
                    .map(|path| path.display().to_string())
                    .unwrap_or_else(|| "none (bare repository)".to_owned()),
            );
            field(ui, "Git directory", overview.git_dir.display().to_string());
            field(ui, "HEAD", head_summary(&overview.head));

            ui.add_space(10.0);
            section(ui, "Latest commit");
            match &overview.latest_commit {
                Some(commit) => latest_commit(ui, commit),
                None => {
                    ui.label(RichText::new("(no commits yet)").monospace().color(MUTED));
                }
            }

            ui.add_space(10.0);
            section(ui, "Branches");
            if overview.branches.is_empty() {
                ui.label(RichText::new("(none)").monospace().color(MUTED));
            } else {
                let current = match &overview.head {
                    Head::Branch { name, .. } => Some(name.as_str()),
                    _ => None,
                };
                for branch in &overview.branches {
                    let is_current = branch.kind == BranchKind::Local
                        && current.is_some_and(|name| name == branch.name);
                    let marker = if is_current { "*" } else { " " };
                    let kind = match branch.kind {
                        BranchKind::Local => "local",
                        BranchKind::Remote => "remote",
                    };
                    let color = if is_current { ACCENT } else { MUTED };
                    ui.label(
                        RichText::new(format!(
                            "{marker} {}  {kind}  {}",
                            branch.name,
                            short_id(&branch.commit)
                        ))
                        .monospace()
                        .color(color),
                    );
                }
            }
        });
}

pub fn placeholder(ui: &mut egui::Ui) {
    ui.vertical_centered(|ui| {
        ui.add_space(ui.available_height() * 0.38);
        ui.label(
            RichText::new("Albero")
                .monospace()
                .size(36.0)
                .strong()
                .color(ACCENT),
        );
        ui.add_space(10.0);
        ui.label(
            RichText::new("Git history grows here.")
                .monospace()
                .size(15.0)
                .color(MUTED),
        );
    });
}

fn field(ui: &mut egui::Ui, label: &str, value: String) {
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new(format!("{label}:")).monospace().color(MUTED));
        ui.label(RichText::new(value).monospace());
    });
}

fn section(ui: &mut egui::Ui, title: &str) {
    ui.label(RichText::new(title).monospace().strong().color(ACCENT));
}

fn head_summary(head: &Head) -> String {
    match head {
        Head::Branch { name, commit } => {
            format!("branch {name} at {}", short_id(commit))
        }
        Head::Detached { commit } => format!("detached at {}", short_id(commit)),
        Head::Unborn { branch } => format!("unborn branch {branch}"),
    }
}

fn latest_commit(ui: &mut egui::Ui, commit: &Commit) {
    let subject = commit.message.lines().next().unwrap_or("");
    ui.label(
        RichText::new(format!(
            "{}  {}  {}",
            short_id(&commit.id),
            commit.author_name,
            subject
        ))
        .monospace(),
    );
}

fn short_id(id: &str) -> &str {
    id.get(..7).unwrap_or(id)
}
