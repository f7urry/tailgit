//! Commit details panel: changed files on top, metadata below.

use eframe::egui::{self, RichText};
use git_core::log::{ChangeKind, CommitDetails, FileChange};

use crate::ops::Op;
use crate::repo::{RepoView, Tab};
use crate::ui::dialogs::{self, Dialog};
use crate::ui::{file_label, format_full_time, ref_badge};

pub fn show(ui: &mut egui::Ui, view: &mut RepoView) {
    if view.log.selected_hash.is_none() && view.split.as_ref().is_none_or(|s| s.selected_hash.is_none()) {
        ui.centered_and_justified(|ui| ui.weak("Select commit to view changes"));
        return;
    }
    let details = match &view.details {
        None => {
            ui.centered_and_justified(|ui| ui.spinner());
            return;
        }
        Some(Err(e)) => {
            ui.colored_label(crate::theme::sys::red(ui.visuals().dark_mode), e);
            return;
        }
        Some(Ok(d)) => d.clone(),
    };

    egui::Panel::bottom("details_meta")
        .frame(egui::Frame::NONE.inner_margin(egui::Margin::symmetric(0, 6)))
        .resizable(true)
        .default_size(ui.available_height() * 0.45)
        .min_size(80.0)
        .show(ui, |ui| {
            egui::ScrollArea::vertical()
                .id_salt("meta_scroll")
                .auto_shrink([false, false])
                .show(ui, |ui| meta(ui, view, &details));
        });

    egui::CentralPanel::default().frame(egui::Frame::NONE).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.strong(format!("{} changed file(s)", details.changes.len()));
            if details.parents.len() > 1 {
                ui.weak("(vs first parent)");
            }
        });
        egui::ScrollArea::vertical()
            .id_salt("changes_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let open_path = view.diff.as_ref().map(|d| d.request.new_path.clone());
                let mut action = None;
                for change in &details.changes {
                    let sel = open_path.as_deref() == Some(change.path.as_str()) && view.diff.is_some();
                    let r = file_label(ui, change.kind, &change.path, sel);
                    let r = match &change.old_path {
                        Some(old) => r.on_hover_text(format!("{old} → {}", change.path)),
                        None => r,
                    };
                    if r.clicked() {
                        action = Some(FileAction::Diff(change.clone()));
                    }
                    r.context_menu(|ui| file_menu(ui, &details, change, &mut action));
                }
                if let Some(a) = action {
                    apply(view, &details, a);
                }
            });
    });
}

enum FileAction {
    Diff(FileChange),
    Edit(String),
    History(String),
    Reveal(String),
    Dialog(Dialog),
}

fn file_menu(ui: &mut egui::Ui, d: &CommitDetails, c: &FileChange, action: &mut Option<FileAction>) {
    ui.spacing_mut().button_padding = egui::vec2(14.0, 6.0);
    let short = &d.hash[..d.hash.len().min(8)];
    let deleted = c.kind == ChangeKind::Deleted;
    let mut pick = |ui: &mut egui::Ui, a: FileAction| {
        *action = Some(a);
        ui.close();
    };

    if ui.button("Show Diff").clicked() {
        pick(ui, FileAction::Diff(c.clone()));
    }
    if ui
        .add_enabled(!deleted, egui::Button::new("Edit Source"))
        .on_hover_text("Open the working copy of this file in the editor")
        .clicked()
    {
        pick(ui, FileAction::Edit(c.path.clone()));
    }
    ui.separator();

    let mut paths = vec![c.path.clone()];
    if let Some(old) = &c.old_path {
        paths.insert(0, old.clone());
    }
    if ui
        .button("Revert Selected Changes…")
        .on_hover_text("Undo this commit's change to the file in the working tree, keeping later edits")
        .clicked()
    {
        let dlg = dialogs::confirm_with(
            "Revert Selected Changes",
            format!("Undo the changes commit {short} made to '{}' in your working tree?", c.path),
            Op::RevertFileChange { hash: d.hash.clone(), paths },
            true,
            "Revert",
        );
        pick(ui, FileAction::Dialog(dlg.expect("dialog")));
    }
    if ui
        .button("Get from Revision…")
        .on_hover_text("Replace the working copy with the file as of this commit")
        .clicked()
    {
        let text = if deleted {
            format!("'{}' was deleted in {short}. Delete it from the working tree?", c.path)
        } else {
            format!("Replace '{}' with its version from {short}? Local changes to it are lost.", c.path)
        };
        let op = Op::CheckoutFileAt { rev: d.hash.clone(), path: c.path.clone() };
        pick(ui, FileAction::Dialog(dialogs::confirm_with("Get from Revision", text, op, true, "Get").expect("dialog")));
    }
    let parent = d.parents.first();
    if ui
        .add_enabled(parent.is_some(), egui::Button::new("Restore Version Before Commit…"))
        .on_hover_text("Replace the working copy with the file as of this commit's parent")
        .clicked()
    {
        if let Some(p) = parent {
            let path = c.old_path.clone().unwrap_or_else(|| c.path.clone());
            let text = if c.kind == ChangeKind::Added {
                format!("'{path}' did not exist before {short}. Delete it from the working tree?")
            } else {
                format!("Replace '{path}' with its version before {short}? Local changes to it are lost.")
            };
            let op = Op::CheckoutFileAt { rev: p.clone(), path };
            pick(ui, FileAction::Dialog(dialogs::confirm_with("Restore Previous Version", text, op, true, "Restore").expect("dialog")));
        }
    }
    ui.separator();

    if ui.button("Show History for File").clicked() {
        pick(ui, FileAction::History(c.path.clone()));
    }
    if ui.button("Copy Path").clicked() {
        ui.ctx().copy_text(c.path.clone());
        ui.close();
    }
    if ui.button("Copy Revision Number").clicked() {
        ui.ctx().copy_text(d.hash.clone());
        ui.close();
    }
    if ui.add_enabled(!deleted, egui::Button::new("Reveal in File Manager")).clicked() {
        pick(ui, FileAction::Reveal(c.path.clone()));
    }
}

fn apply(view: &mut RepoView, d: &CommitDetails, a: FileAction) {
    match a {
        FileAction::Diff(c) => view.open_commit_file_diff(d, &c),
        FileAction::Edit(path) => {
            view.tab = Tab::Folder;
            view.folder.ensure_loaded();
            view.folder.request_open_file(std::path::Path::new(&view.root).join(path));
        }
        FileAction::History(path) => {
            view.log.inputs.paths = path;
            view.apply_filter();
        }
        FileAction::Reveal(path) => {
            let full = std::path::Path::new(&view.root).join(path);
            reveal(&full);
        }
        FileAction::Dialog(dlg) => view.dialog = Some(dlg),
    }
}

fn reveal(path: &std::path::Path) {
    #[cfg(target_os = "macos")]
    let r = std::process::Command::new("open").arg("-R").arg(path).spawn();
    #[cfg(target_os = "windows")]
    let r = std::process::Command::new("explorer").arg("/select,").arg(path).spawn();
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let r = std::process::Command::new("xdg-open").arg(path.parent().unwrap_or(path)).spawn();
    let _ = r;
}

fn meta(ui: &mut egui::Ui, view: &mut RepoView, d: &CommitDetails) {
    ui.add(egui::Label::new(RichText::new(&d.subject).strong().size(15.0)).wrap());
    let body = d.message.strip_prefix(&d.subject).unwrap_or(&d.message).trim();
    if !body.is_empty() {
        ui.add_space(4.0);
        let mut text = body.to_string();
        ui.add(
            egui::TextEdit::multiline(&mut text)
                .desired_width(f32::INFINITY)
                .desired_rows(1)
                .frame(egui::Frame::NONE)
                .interactive(true),
        );
    }
    ui.add_space(6.0);
    ui.horizontal_wrapped(|ui| {
        if ui
            .link(RichText::new(&d.hash[..d.hash.len().min(10)]).monospace())
            .on_hover_text("Copy full hash")
            .clicked()
        {
            ui.ctx().copy_text(d.hash.clone());
        }
        ui.label(format!("{} <{}>", d.author_name, d.author_email));
        ui.weak(format!("on {}", format_full_time(d.author_time)));
    });
    if d.committer_name != d.author_name || d.committer_email != d.author_email {
        ui.weak(format!(
            "committed by {} <{}> on {}",
            d.committer_name,
            d.committer_email,
            format_full_time(d.commit_time)
        ));
    }
    let mut goto: Option<String> = None;
    ui.horizontal_wrapped(|ui| {
        ui.weak(if d.parents.len() > 1 { "Parents:" } else { "Parent:" });
        if d.parents.is_empty() {
            ui.weak("none (root commit)");
        }
        for p in &d.parents {
            if ui.link(RichText::new(&p[..8.min(p.len())]).monospace()).clicked() {
                goto = Some(p.clone());
            }
        }
    });
    if let Some(labels) = view
        .log
        .data
        .iter()
        .chain(view.split.iter().flat_map(|s| s.data.iter()))
        .find_map(|data| data.labels.get(&d.hash))
        .cloned() {
        ui.horizontal_wrapped(|ui| {
            for l in &labels {
                ref_badge(ui, l);
            }
        });
    }
    ui.add_space(4.0);
    match &view.containing {
        Some((h, Some(Ok(branches)))) if h == &d.hash => {
            egui::CollapsingHeader::new(format!("In {} branch(es)", branches.len()))
                .id_salt("containing")
                .default_open(branches.len() <= 12)
                .show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        for b in branches {
                            ui.label(RichText::new(b).small());
                        }
                    });
                });
        }
        Some((h, Some(Err(e)))) if h == &d.hash => {
            ui.weak(e);
        }
        Some((h, None)) if h == &d.hash => {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.weak("Finding containing branches…");
            });
        }
        _ => {
            if ui.small_button("Show containing branches").clicked() {
                view.request_containing(d.hash.clone());
            }
        }
    }
    if let Some(p) = goto {
        view.select_hash(&p);
    }
}
