//! The stash selected in the sidebar: apply / pop / drop / branch, and its changed files.

use eframe::egui::{self, RichText};

use crate::ops::Op;
use crate::repo::RepoView;
use crate::ui::dialogs::{self, Dialog};
use crate::ui::{file_label, format_time};

pub fn show(ui: &mut egui::Ui, view: &mut RepoView) {
    let busy = view.busy.is_some();
    let mut op: Option<Op> = None;
    let mut dialog: Option<Dialog> = None;
    let Some(s) = view
        .stash_selected
        .clone()
        .and_then(|sel| view.stashes.iter().find(|s| s.hash == sel).cloned())
    else {
        ui.centered_and_justified(|ui| ui.weak("Select a stash in the sidebar"));
        return;
    };
    ui.horizontal(|ui| {
        ui.label(RichText::new(&s.selector).monospace().strong().color(crate::theme::sys::orange(ui.visuals().dark_mode)));
        ui.label(RichText::new(format_time(s.time)).weak().small());
    });
    ui.add(egui::Label::new(RichText::new(&s.message).strong()).wrap());
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        for (label, o) in [
            ("Apply", Op::StashApply { selector: s.selector.clone(), index: false }),
            ("Pop", Op::StashPop { selector: s.selector.clone(), index: false }),
        ] {
            if ui.add_enabled(!busy, egui::Button::new(label)).clicked() {
                op = Some(o);
            }
        }
        if ui.add_enabled(!busy, egui::Button::new("Unstash as Branch…")).clicked() {
            dialog = Some(Dialog::StashBranch { selector: s.selector.clone(), name: String::new() });
        }
        if ui.add_enabled(!busy, egui::Button::new("Drop…")).clicked() {
            dialog = dialogs::confirm("Drop Stash", format!("Drop {} \"{}\"?", s.selector, s.message), Op::StashDrop(s.selector.clone()), true);
        }
    });
    ui.separator();
    match view.stash_details.clone() {
        None => {
            ui.spinner();
        }
        Some(Err(e)) => {
            ui.colored_label(crate::theme::sys::red(ui.visuals().dark_mode), e);
        }
        Some(Ok(d)) => {
            egui::ScrollArea::vertical().id_salt("stash_files").auto_shrink([false, false]).show(ui, |ui| {
                let open = view.diff.as_ref().map(|x| x.request.new_path.clone());
                for c in &d.changes {
                    if file_label(ui, c.kind, &c.path, open.as_deref() == Some(c.path.as_str())).clicked() {
                        view.open_commit_file_diff(&d, c);
                    }
                }
            });
        }
    }
    if let Some(d) = dialog {
        view.dialog = Some(d);
    }
    if let Some(o) = op {
        view.run(o);
    }
}
