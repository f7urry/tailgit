//! Workspace folder tree (right panel) and file editor (center panel).

use std::collections::{BTreeMap, HashSet};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use eframe::egui::{self, Color32, RichText};

use crate::repo::{DiffView, RepoView};
use crate::settings::Settings;
use crate::ui::conflicts::syntax::{self, Lang};
use crate::ui::diff_view::{self, HeaderCtx};

#[derive(Debug, Clone)]
pub struct FsEntry {
    pub path: PathBuf,
    pub name: String,
    pub is_dir: bool,
}

#[derive(Debug, Clone)]
pub struct OpenFile {
    pub path: PathBuf,
    pub rel_path: String,
    pub content: String,
    pub saved_content: String,
    pub binary_or_error: Option<String>,
    /// Over the size limit, so never read.
    pub too_large: bool,
}

impl OpenFile {
    pub fn is_dirty(&self) -> bool {
        self.binary_or_error.is_none() && self.content != self.saved_content
    }
}

#[derive(Debug, Clone)]
pub struct CreatePrompt {
    pub is_dir: bool,
    pub parent: PathBuf,
    pub name: String,
    pub error: Option<String>,
    pub focus_pending: bool,
}

/// Cmd+P "go to file" palette state.
pub struct QuickOpen {
    pub query: String,
    pub files: Vec<String>,
    pub selected: usize,
    pub focus_pending: bool,
}

pub struct FolderState {
    pub quick_open: Option<QuickOpen>,
    pub root: PathBuf,
    pub children: BTreeMap<PathBuf, Vec<FsEntry>>,
    pub expanded: HashSet<PathBuf>,
    pub selected: Option<PathBuf>,
    pub loaded: bool,
    pub tree_error: Option<String>,
    pub creating: Option<CreatePrompt>,
    pub open_file: Option<OpenFile>,
    /// Uncommitted changes of the open file, shown instead of its text ("Show changes").
    pub changes: Option<DiffView>,
    /// Line at the top of the text editor (0-based, with the scrolled part of it).
    pub top_line: f32,
    /// One-shot: line to scroll the text editor to.
    pub restore_line: Option<f32>,
    pub pending_open: Option<PathBuf>,
}

impl FolderState {
    pub fn new(root: PathBuf) -> Self {
        Self {
            quick_open: None,
            root,
            children: BTreeMap::new(),
            expanded: HashSet::new(),
            selected: None,
            loaded: false,
            tree_error: None,
            creating: None,
            open_file: None,
            changes: None,
            top_line: 0.0,
            restore_line: None,
            pending_open: None,
        }
    }

    pub fn ensure_loaded(&mut self) {
        if !self.loaded {
            self.refresh();
        }
    }

    pub fn refresh(&mut self) {
        self.children.clear();
        self.tree_error = None;
        self.loaded = true;
        match read_dir_entries(&self.root) {
            Ok(entries) => {
                self.children.insert(self.root.clone(), entries);
            }
            Err(e) => {
                self.tree_error = Some(e);
                return;
            }
        }
        let expanded: Vec<PathBuf> = self.expanded.iter().cloned().collect();
        for dir in expanded {
            if dir.exists() {
                if let Ok(entries) = read_dir_entries(&dir) {
                    self.children.insert(dir, entries);
                }
            } else {
                self.expanded.remove(&dir);
            }
        }
    }

    /// Open the Cmd+P palette, listing every workspace file (honours .gitignore when possible).
    pub fn open_quick_open(&mut self) {
        let files = list_workspace_files(&self.root);
        self.quick_open = Some(QuickOpen { query: String::new(), files, selected: 0, focus_pending: true });
    }

    fn toggle_dir(&mut self, dir: &Path) {
        if self.expanded.contains(dir) {
            self.expanded.remove(dir);
        } else {
            self.expanded.insert(dir.to_path_buf());
            if !self.children.contains_key(dir) {
                if let Ok(entries) = read_dir_entries(dir) {
                    self.children.insert(dir.to_path_buf(), entries);
                }
            }
        }
    }

    fn target_dir_for_create(&self) -> PathBuf {
        match &self.selected {
            Some(p) if p.is_dir() => p.clone(),
            Some(p) => p.parent().map(Path::to_path_buf).unwrap_or_else(|| self.root.clone()),
            None => self.root.clone(),
        }
    }

    fn rel_display(&self, path: &Path) -> String {
        path.strip_prefix(&self.root)
            .map(|p| {
                let s = p.to_string_lossy().into_owned();
                if s.is_empty() { ".".to_string() } else { s }
            })
            .unwrap_or_else(|_| path.display().to_string())
    }

    pub fn request_open_file(&mut self, path: PathBuf) {
        if self.open_file.as_ref().is_some_and(|f| f.path == path) {
            return;
        }
        if self.open_file.as_ref().is_some_and(OpenFile::is_dirty) {
            self.pending_open = Some(path);
        } else {
            self.load_file(path);
        }
    }

    pub fn load_file(&mut self, path: PathBuf) {
        self.pending_open = None;
        self.selected = Some(path.clone());
        let rel_path = self.rel_display(&path);
        self.changes = None;
        self.top_line = 0.0;
        self.restore_line = None;
        self.open_file = Some(read_open_file(path, rel_path));
    }

    /// Re-reads the open file after a git operation; unsaved edits are kept.
    pub fn reload_if_clean(&mut self) {
        if let Some(f) = self.open_file.as_mut().filter(|f| !f.is_dirty()) {
            *f = read_open_file(f.path.clone(), f.rel_path.clone());
        }
    }

    fn save_current_file(&mut self) -> Result<(), String> {
        let Some(file) = self.open_file.as_mut() else {
            return Ok(());
        };
        if file.binary_or_error.is_some() {
            return Ok(());
        }
        std::fs::write(&file.path, file.content.as_bytes()).map_err(|e| format!("Failed to save file: {e}"))?;
        file.saved_content = file.content.clone();
        Ok(())
    }
}

const MB: u64 = 1024 * 1024;

/// Larger files are not loaded: laying out their text would stall the window.
static MAX_OPEN_BYTES: AtomicU64 = AtomicU64::new(MB);

/// Limits the choice in Preferences.
pub const MAX_OPEN_MB: std::ops::RangeInclusive<u32> = 1..=20;

/// Sets the largest file the editor opens, for every file read from now on.
pub fn set_max_open_mb(mb: u32) {
    let mb = mb.clamp(*MAX_OPEN_MB.start(), *MAX_OPEN_MB.end());
    MAX_OPEN_BYTES.store(u64::from(mb) * MB, Ordering::Relaxed);
}

fn read_open_file(path: PathBuf, rel_path: String) -> OpenFile {
    read_open_file_up_to(path, rel_path, MAX_OPEN_BYTES.load(Ordering::Relaxed))
}

fn read_open_file_up_to(path: PathBuf, rel_path: String, limit: u64) -> OpenFile {
    // Checked before reading, so a huge file never reaches memory.
    if std::fs::metadata(&path).is_ok_and(|m| m.len() > limit) {
        return OpenFile {
            path,
            rel_path,
            content: String::new(),
            saved_content: String::new(),
            binary_or_error: Some(format!("File is too large to load (over {} MB)", limit / MB)),
            too_large: true,
        };
    }
    let (content, binary_or_error) = match std::fs::read(&path).map(String::from_utf8) {
        Ok(Ok(text)) => (text, None),
        Ok(Err(_)) => (String::new(), Some("Binary or non-UTF-8 file cannot be edited here.".into())),
        Err(e) => (String::new(), Some(format!("Failed to read file: {e}"))),
    };
    OpenFile { path, rel_path, saved_content: content.clone(), content, binary_or_error, too_large: false }
}

fn list_workspace_files(root: &Path) -> Vec<String> {
    let out = std::process::Command::new("git")
        .arg("-C")
        .arg(root)
        .args(["ls-files", "-z", "--cached", "--others", "--exclude-standard"])
        .output();
    if let Ok(o) = out {
        if o.status.success() {
            let mut files: Vec<String> = o
                .stdout
                .split(|b| *b == 0)
                .filter(|s| !s.is_empty())
                .map(|s| String::from_utf8_lossy(s).into_owned())
                .filter(|f| root.join(f).is_file())
                .collect();
            files.sort();
            files.dedup();
            return files;
        }
    }
    let mut files = Vec::new();
    walk_files(root, root, &mut files);
    files.sort();
    files
}

fn walk_files(root: &Path, dir: &Path, out: &mut Vec<String>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for item in rd.flatten() {
        let name = item.file_name().to_string_lossy().into_owned();
        if name == ".git" || name == "target" || name == "node_modules" {
            continue;
        }
        let path = item.path();
        if path.is_dir() {
            walk_files(root, &path, out);
        } else if let Ok(rel) = path.strip_prefix(root) {
            out.push(rel.to_string_lossy().into_owned());
        }
    }
}

/// Subsequence fuzzy score (higher is better); `None` when `query` doesn't match.
fn fuzzy_score(path: &str, query: &str) -> Option<i64> {
    let p: Vec<char> = path.to_lowercase().chars().collect();
    let name_start = path.rfind('/').map_or(0, |i| path[..=i].chars().count());
    let mut score = 0i64;
    let mut pi = 0usize;
    let mut prev: Option<usize> = None;
    for qc in query.to_lowercase().chars().filter(|c| !c.is_whitespace()) {
        let idx = (pi..p.len()).find(|&i| p[i] == qc)?;
        score += 10;
        if prev.is_some_and(|pv| pv + 1 == idx) {
            score += 15;
        }
        if idx == 0 || matches!(p[idx - 1], '/' | '_' | '-' | '.') {
            score += 8;
        }
        if idx >= name_start {
            score += 6;
        }
        prev = Some(idx);
        pi = idx + 1;
    }
    Some(score - p.len() as i64 / 8)
}

/// Floating Cmd+P palette. Opens the chosen file in the editor panel.
pub fn show_quick_open(ctx: &egui::Context, view: &mut RepoView, settings: &mut Settings) {
    let Some(qo) = view.folder.quick_open.as_mut() else {
        return;
    };
    let mut close = false;
    let mut chosen: Option<String> = None;

    let q = qo.query.trim().to_string();
    let mut matches: Vec<(i64, &String)> = if q.is_empty() {
        qo.files.iter().map(|f| (0, f)).collect()
    } else {
        qo.files.iter().filter_map(|f| fuzzy_score(f, &q).map(|s| (s, f))).collect()
    };
    if !q.is_empty() {
        matches.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(b.1)));
    }
    matches.truncate(200);
    if qo.selected >= matches.len() {
        qo.selected = matches.len().saturating_sub(1);
    }

    let (down, up, enter, esc) = ctx.input_mut(|i| {
        (
            i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown),
            i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp),
            i.consume_key(egui::Modifiers::NONE, egui::Key::Enter),
            i.consume_key(egui::Modifiers::NONE, egui::Key::Escape),
        )
    });
    if down && !matches.is_empty() {
        qo.selected = (qo.selected + 1) % matches.len();
    }
    if up && !matches.is_empty() {
        qo.selected = (qo.selected + matches.len() - 1) % matches.len();
    }
    if esc {
        close = true;
    }
    if enter {
        chosen = matches.get(qo.selected).map(|(_, f)| (*f).clone());
    }

    let mut content_size = egui::Vec2::ZERO;
    egui::Window::new("quick_open")
        .title_bar(false)
        .resizable(true)
        .collapsible(false)
        .anchor(egui::Align2::CENTER_TOP, egui::vec2(0.0, 60.0))
        .default_size(egui::vec2(settings.quick_open_size[0], settings.quick_open_size[1]))
        .min_size(egui::vec2(360.0, 200.0))
        .show(ctx, |ui| {
            content_size = ui.max_rect().size();
            let resp = ui.add(
                egui::TextEdit::singleline(&mut qo.query)
                    .desired_width(f32::INFINITY)
                    .hint_text("Go to file\u{2026}"),
            );
            if qo.focus_pending {
                resp.request_focus();
                qo.focus_pending = false;
            }
            if resp.changed() {
                qo.selected = 0;
            }
            ui.add_space(4.0);
            if matches.is_empty() {
                ui.weak("No matching files");
            }
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                for (i, (_, f)) in matches.iter().enumerate() {
                    let selected = i == qo.selected;
                    let name = f.rsplit('/').next().unwrap_or(f);
                    let dir = f.strip_suffix(name).unwrap_or("").trim_end_matches('/');
                    let text = if dir.is_empty() {
                        RichText::new(format!("\u{f15b} {name}"))
                    } else {
                        RichText::new(format!("\u{f15b} {name}   {dir}"))
                    };
                    let r = ui.selectable_label(selected, text);
                    if selected && (down || up) {
                        r.scroll_to_me(None);
                    }
                    if r.clicked() {
                        chosen = Some((*f).clone());
                    }
                }
            });
        });

    // Remember a manual resize once the drag is finished.
    let size = [content_size.x.round(), content_size.y.round()];
    if content_size.x > 0.0 && size != settings.quick_open_size && !ctx.input(|i| i.pointer.any_down()) {
        settings.quick_open_size = size;
        settings.save();
    }

    if let Some(rel) = chosen {
        let path = view.folder.root.join(&rel);
        // Reveal the file in the tree.
        let mut dir = path.parent();
        while let Some(d) = dir {
            if d == view.folder.root || !d.starts_with(&view.folder.root) {
                break;
            }
            view.folder.expanded.insert(d.to_path_buf());
            dir = d.parent();
        }
        view.folder.refresh();
        view.folder.request_open_file(path);
        close = true;
    }
    if close {
        view.folder.quick_open = None;
    }
}

fn read_dir_entries(dir: &Path) -> Result<Vec<FsEntry>, String> {
    let rd = std::fs::read_dir(dir).map_err(|e| format!("Cannot read {}: {e}", dir.display()))?;
    let mut entries = Vec::new();
    for item in rd.flatten() {
        let path = item.path();
        let name = item.file_name().to_string_lossy().into_owned();
        if name == ".git" {
            continue;
        }
        let is_dir = item.file_type().map(|t| t.is_dir()).unwrap_or_else(|_| path.is_dir());
        entries.push(FsEntry { path, name, is_dir });
    }
    entries.sort_by(|a, b| {
        b.is_dir
            .cmp(&a.is_dir)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
            .then_with(|| a.name.cmp(&b.name))
    });
    Ok(entries)
}

fn is_valid_relative_name(name: &str) -> bool {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return false;
    }
    let p = Path::new(trimmed);
    !p.is_absolute()
        && p.components()
            .all(|c| matches!(c, Component::Normal(_)))
}

/// Right panel: Open Workspace / New File / New Folder header + directory tree.
pub fn show_tree(
    ui: &mut egui::Ui,
    view: &mut RepoView,
    settings: &mut Settings,
    open_request: &mut Option<PathBuf>,
) {
    view.folder.ensure_loaded();

    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let ws_btn = ui
            .button("\u{f07c}")
            .on_hover_text("Open Workspace \u{2014} open another folder or switch recent repositories");
        egui::Popup::menu(&ws_btn).show(|ui| {
            ui.set_width(240.0);
            if ui.button("\u{f07c}  Open Folder\u{2026}").clicked() {
                *open_request = rfd::FileDialog::new().pick_folder();
                ui.close();
            }
            ui.separator();
            if settings.recent.is_empty() {
                ui.weak("No recent folders");
            }
            let mut remove: Option<String> = None;
            for r in settings.recent.iter().take(settings.recent_limit) {
                let name = Path::new(r)
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| r.clone());
                let row_h = ui.spacing().interact_size.y;
                let x_w = 24.0;
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    let name_w = ui.available_width() - x_w - 2.0;
                    let b = ui.add(
                        egui::Button::new((name, egui::Atom::grow()))
                            .frame(false)
                            .min_size(egui::vec2(name_w, row_h))
                            .wrap_mode(egui::TextWrapMode::Truncate),
                    );
                    if b.on_hover_text(r).clicked() {
                        *open_request = Some(PathBuf::from(r));
                        ui.close();
                    }
                    if ui
                        .add_sized([x_w, row_h], egui::Button::new("\u{f00d}").frame(false))
                        .on_hover_text("Remove from recent")
                        .clicked()
                    {
                        remove = Some(r.clone());
                    }
                });
            }
            if let Some(r) = remove {
                settings.remove_recent(&r);
            }
            if !settings.recent.is_empty() {
                ui.separator();
                if ui.button("Clear All").clicked() {
                    settings.clear_recent();
                    ui.close();
                }
            }
        });

        if ui.button("\u{f002}").on_hover_text("Go to file (\u{2318}P)").clicked() {
            view.folder.open_quick_open();
        }
        if ui.button("+ \u{f15b}").on_hover_text("New File").clicked() {
            let parent = view.folder.target_dir_for_create();
            view.folder.creating = Some(CreatePrompt {
                is_dir: false,
                parent,
                name: String::new(),
                error: None,
                focus_pending: true,
            });
        }
        if ui.button("+ \u{f07b}").on_hover_text("New Folder").clicked() {
            let parent = view.folder.target_dir_for_create();
            view.folder.creating = Some(CreatePrompt {
                is_dir: true,
                parent,
                name: String::new(),
                error: None,
                focus_pending: true,
            });
        }
    });

    ui.add_space(4.0);

    let mut create_done: Option<(bool, PathBuf)> = None;
    let mut create_cancel = false;
    if let Some(prompt) = view.folder.creating.as_mut() {
        let rel = view
            .folder
            .root
            .eq(&prompt.parent)
            .then(|| ".".to_string())
            .unwrap_or_else(|| {
                prompt
                    .parent
                    .strip_prefix(&view.folder.root)
                    .map(|p| p.to_string_lossy().into_owned())
                    .unwrap_or_else(|_| prompt.parent.display().to_string())
            });
        egui::Frame::new()
            .fill(ui.visuals().faint_bg_color)
            .corner_radius(6.0)
            .inner_margin(egui::Margin::same(8))
            .show(ui, |ui| {
                let kind = if prompt.is_dir { "New folder" } else { "New file" };
                ui.label(RichText::new(format!("{kind} in {rel}:")).small().strong());
                let resp = ui.add(
                    egui::TextEdit::singleline(&mut prompt.name)
                        .desired_width(f32::INFINITY)
                        .hint_text(if prompt.is_dir { "folder_name" } else { "file_name.rs" }),
                );
                if prompt.focus_pending {
                    resp.request_focus();
                    prompt.focus_pending = false;
                }
                let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    create_cancel = true;
                }
                if let Some(err) = &prompt.error {
                    ui.label(RichText::new(err).small().color(crate::theme::sys::red(ui.visuals().dark_mode)));
                }
                ui.horizontal(|ui| {
                    if ui.button("Create").clicked() || enter {
                        let trimmed = prompt.name.trim();
                        if !is_valid_relative_name(trimmed) {
                            prompt.error = Some("Enter a valid relative name.".into());
                        } else {
                            let target = prompt.parent.join(trimmed);
                            if target.exists() {
                                prompt.error = Some("Already exists.".into());
                            } else {
                                create_done = Some((prompt.is_dir, target));
                            }
                        }
                    }
                    if ui.button("Cancel").clicked() {
                        create_cancel = true;
                    }
                });
            });
        ui.add_space(4.0);
    }

    if create_cancel {
        view.folder.creating = None;
    } else if let Some((is_dir, target)) = create_done {
        let res = if is_dir {
            std::fs::create_dir_all(&target).map_err(|e| format!("Failed to create folder: {e}"))
        } else {
            if let Some(p) = target.parent() {
                if let Err(e) = std::fs::create_dir_all(p) {
                    if let Some(prompt) = view.folder.creating.as_mut() {
                        prompt.error = Some(format!("Failed to create parent folder: {e}"));
                    }
                    return;
                }
            }
            std::fs::write(&target, b"").map_err(|e| format!("Failed to create file: {e}"))
        };
        match res {
            Ok(()) => {
                if let Some(parent) = target.parent() {
                    if parent != view.folder.root {
                        view.folder.expanded.insert(parent.to_path_buf());
                    }
                }
                if is_dir {
                    view.folder.expanded.insert(target.clone());
                }
                view.folder.creating = None;
                view.folder.selected = Some(target.clone());
                view.folder.refresh();
                if !is_dir {
                    view.folder.request_open_file(target);
                }
                view.jobs.load_status();
            }
            Err(e) => {
                if let Some(prompt) = view.folder.creating.as_mut() {
                    prompt.error = Some(e);
                }
            }
        }
    }

    ui.separator();

    if let Some(err) = &view.folder.tree_error {
        ui.label(RichText::new(err).color(crate::theme::sys::red(ui.visuals().dark_mode)));
        return;
    }

    let root = view.folder.root.clone();
    let mut toggle_dir: Option<PathBuf> = None;
    let mut select_dir: Option<PathBuf> = None;
    let mut open_file: Option<PathBuf> = None;

    egui::ScrollArea::both()
        .id_salt("folder_tree_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            render_dir_children(
                ui,
                &view.folder,
                &root,
                0,
                &mut toggle_dir,
                &mut select_dir,
                &mut open_file,
            );
        });

    if let Some(dir) = toggle_dir {
        view.folder.selected = Some(dir.clone());
        view.folder.toggle_dir(&dir);
    } else if let Some(dir) = select_dir {
        view.folder.selected = Some(dir);
    }
    if let Some(file) = open_file {
        view.folder.request_open_file(file);
    }
}

fn render_dir_children(
    ui: &mut egui::Ui,
    state: &FolderState,
    dir: &Path,
    depth: usize,
    toggle_dir: &mut Option<PathBuf>,
    select_dir: &mut Option<PathBuf>,
    open_file: &mut Option<PathBuf>,
) {
    let Some(entries) = state.children.get(dir) else {
        return;
    };
    if entries.is_empty() && depth == 0 {
        ui.weak("Empty folder");
        return;
    }
    let dark = ui.visuals().dark_mode;
    let open_dirty_path = state
        .open_file
        .as_ref()
        .filter(|f| f.is_dirty())
        .map(|f| f.path.as_path());

    for entry in entries {
        let is_selected = state.selected.as_deref() == Some(entry.path.as_path());
        let indent = depth as f32 * 14.0;
        if entry.is_dir {
            let is_open = state.expanded.contains(&entry.path);
            let arrow = if is_open { "\u{f078}" } else { "\u{f054}" };
            let icon = if is_open { "\u{f07c}" } else { "\u{f07b}" };
            ui.horizontal(|ui| {
                ui.add_space(indent);
                let text = format!("{arrow}  {icon} {}", entry.name);
                let resp = ui.selectable_label(is_selected, text);
                if resp.clicked() {
                    *toggle_dir = Some(entry.path.clone());
                    *select_dir = Some(entry.path.clone());
                }
            });
            if is_open {
                render_dir_children(ui, state, &entry.path, depth + 1, toggle_dir, select_dir, open_file);
            }
        } else {
            let is_dirty = open_dirty_path == Some(entry.path.as_path());
            ui.horizontal(|ui| {
                ui.add_space(indent + 14.0);
                let label = if is_dirty {
                    RichText::new(format!("\u{f15b} {}  ●", entry.name)).color(crate::theme::sys::orange(dark))
                } else {
                    RichText::new(format!("\u{f15b} {}", entry.name))
                };
                if ui.selectable_label(is_selected, label).clicked() {
                    *open_file = Some(entry.path.clone());
                }
            });
        }
    }
}

/// Center panel: opened file header (with Save button when modified) + code/text editor.
pub fn show_editor(ui: &mut egui::Ui, view: &mut RepoView) {
    let dark = ui.visuals().dark_mode;
    let Some(file) = view.folder.open_file.as_ref() else {
        ui.centered_and_justified(|ui| ui.weak("Select a file from the folder tree to view or edit"));
        return;
    };

    let is_dirty = file.is_dirty();
    let rel_path = file.rel_path.clone();
    let binary_or_error = file.binary_or_error.clone();
    let too_large = file.too_large;
    let file_path = file.path.clone();
    let save_shortcut = is_dirty && ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::S));

    let mut do_save = save_shortcut;
    let mut do_discard = false;
    let mut do_close = false;
    let mut do_toggle_changes = false;
    let showing_changes = view.folder.changes.is_some();
    let has_changes = view.file_changes_request().is_some();

    ui.horizontal(|ui| {
        if ui.button("\u{f060} Overview").on_hover_text("Close the file and show the workspace overview").clicked() {
            do_close = true;
        }
        if ui.button("\u{f00d}").on_hover_text("Close file").clicked() {
            do_close = true;
        }
        ui.scope(|ui| {
            // Leave room for the buttons on the right, or a long path pushes them off the panel.
            let reserved = if is_dirty { 380.0 } else { 140.0 };
            ui.set_max_width((ui.available_width() - reserved).max(60.0));
            ui.add(egui::Label::new(RichText::new(format!("\u{f15b} {rel_path}")).strong()).truncate());
        });
        if is_dirty {
            ui.label(RichText::new("● Modified").small().color(crate::theme::sys::orange(dark)));
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let enabled = showing_changes || (has_changes && !is_dirty && !too_large);
            let toggle = ui
                .add_enabled(enabled, egui::Button::new("Show changes").selected(showing_changes))
                .on_hover_text(if showing_changes { "Back to editing the file" } else { "Show the uncommitted changes of this file" })
                .on_disabled_hover_text(match (is_dirty, too_large) {
                    (true, _) => "Save or discard your edits first",
                    (_, true) => "File is too large to load",
                    _ => "No uncommitted changes",
                });
            if toggle.clicked() {
                do_toggle_changes = true;
            }
            if is_dirty {
                if ui.button("Discard").on_hover_text("Discard unsaved changes").clicked() {
                    do_discard = true;
                }
                let save_btn = egui::Button::new(
                    RichText::new("\u{f0c7} Save").color(Color32::WHITE).strong(),
                )
                .fill(crate::theme::sys::blue(dark));
                if ui.add(save_btn).on_hover_text("Save changes (\u{2318}S)").clicked() {
                    do_save = true;
                }
            }
        });
    });

    if let Some(next_path) = view.folder.pending_open.clone() {
        ui.add_space(4.0);
        egui::Frame::new()
            .fill(crate::theme::sys::orange(dark).gamma_multiply(0.14))
            .corner_radius(6.0)
            .inner_margin(egui::Margin::symmetric(10, 6))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label("You have unsaved changes. Save before switching files?");
                    if ui.button("Save & Open").clicked() {
                        match view.folder.save_current_file() {
                            Ok(()) => {
                                view.jobs.load_status();
                                view.folder.load_file(next_path.clone());
                            }
                            Err(e) => view.notify(false, e),
                        }
                    }
                    if ui.button("Discard & Open").clicked() {
                        view.folder.load_file(next_path);
                    }
                    if ui.button("Cancel").clicked() {
                        view.folder.pending_open = None;
                    }
                });
            });
    }

    if do_save {
        match view.folder.save_current_file() {
            Ok(()) => {
                view.notify(true, format!("Saved {rel_path}"));
                view.jobs.load_status();
            }
            Err(e) => view.notify(false, e),
        }
        return;
    }
    if do_discard {
        if let Some(f) = view.folder.open_file.as_mut() {
            f.content = f.saved_content.clone();
        }
        return;
    }
    if do_close {
        view.folder.open_file = None;
        view.folder.changes = None;
        view.folder.pending_open = None;
        return;
    }
    if do_toggle_changes {
        view.toggle_file_changes();
    }

    ui.separator();

    if let Some(diff) = view.folder.changes.as_mut() {
        // Always unified: that is the view with the staging actions.
        let mut side_by_side = false;
        let header = HeaderCtx { on_disk: true, embedded: true };
        if let Some(action) = diff_view::show(ui, diff, &mut side_by_side, false, &header).action {
            view.apply_diff_action(action);
        }
        return;
    }

    if let Some(err) = binary_or_error {
        ui.vertical_centered(|ui| {
            ui.add_space((ui.available_height() / 2.0 - 50.0).max(0.0));
            ui.label(RichText::new("Could not open file").size(18.0));
            ui.add_space(4.0);
            ui.label(err);
            ui.add_space(4.0);
            if file_path.is_file() && ui.button("Open in Default App").clicked() {
                super::open_file_manager(&file_path.to_string_lossy());
            }
        });
        return;
    }

    let Some(file) = view.folder.open_file.as_mut() else {
        return;
    };

    let lang = Lang::from_path(&file.rel_path);
    let pal = syntax::palette(dark);
    let font = super::settings_window::editor_font(ui.ctx());
    let line_h = super::settings_window::editor_line_height(ui.ctx());
    let char_w = ui.fonts_mut(|f| f.glyph_width(&font, '0'));
    let line_count = file.content.split('\n').count().max(1);
    let digits = line_count.to_string().len().max(2);
    let gutter_w = digits as f32 * char_w + 16.0;

    let mut area = egui::ScrollArea::both().id_salt(("folder_editor_scroll", &file.path)).auto_shrink([false, false]);
    if let Some(line) = view.folder.restore_line.take() {
        let max = (line_count as f32 * line_h - ui.available_height()).max(0.0);
        area = area.vertical_scroll_offset((line * line_h).min(max));
    }
    let scroll = area
        .show(ui, |ui| {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let mut gutter = String::with_capacity(line_count * (digits + 1));
                for n in 1..=line_count {
                    use std::fmt::Write;
                    let _ = writeln!(gutter, "{n:>digits$}");
                }
                ui.add_sized(
                    [gutter_w, line_count as f32 * line_h],
                    egui::Label::new(
                        RichText::new(gutter)
                            .font(font.clone())
                            .line_height(Some(line_h))
                            .color(pal.lineno),
                    )
                    .selectable(false),
                );
                let mut layouter = |ui: &egui::Ui, buf: &dyn egui::TextBuffer, _wrap: f32| {
                    ui.painter().layout_job(syntax::job(buf.as_str(), lang, &pal, &font, line_h))
                };
                ui.add(
                    egui::TextEdit::multiline(&mut file.content)
                        .id_salt(("folder_editor_text", &file.path))
                        .layouter(&mut layouter)
                        .font(font.clone())
                        .frame(egui::Frame::NONE)
                        .desired_width(f32::INFINITY),
                );
            });
        });
    view.folder.top_line = scroll.state.clamped_offset().y / line_h;
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;
    use std::time::{Duration, Instant};

    /// Drives the real editor panel without a window: finds buttons by their text and clicks them.
    struct Harness {
        dir: PathBuf,
        ctx: egui::Context,
        view: RepoView,
        texts: Vec<(String, egui::Rect)>,
    }

    impl Drop for Harness {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    fn git(dir: &Path, args: &[&str]) -> String {
        let out = Command::new("git").arg("-C").arg(dir).args(args).output().unwrap();
        assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8(out.stdout).unwrap()
    }

    fn collect(shape: &egui::Shape, out: &mut Vec<(String, egui::Rect)>) {
        match shape {
            egui::Shape::Text(t) => out.push((t.galley.text().to_string(), t.visual_bounding_rect())),
            egui::Shape::Vec(v) => v.iter().for_each(|s| collect(s, out)),
            _ => {}
        }
    }

    impl Harness {
        fn new(name: &str) -> Harness {
            let dir = std::env::temp_dir().join(format!("tailgit-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            git(&dir, &["init", "-q"]);
            git(&dir, &["config", "user.name", "t"]);
            git(&dir, &["config", "user.email", "t@example.com"]);
            git(&dir, &["config", "core.autocrlf", "false"]);
            let base: String = (1..=30).map(|n| format!("line {n}\n")).collect();
            std::fs::write(dir.join("a.txt"), &base).unwrap();
            std::fs::write(dir.join("clean.txt"), "clean\n").unwrap();
            git(&dir, &["add", "."]);
            git(&dir, &["commit", "-q", "-m", "base"]);
            std::fs::write(dir.join("a.txt"), base.replace("line 5\n", "FIVE\n").replace("line 25\n", "TWENTYFIVE\n")).unwrap();
            std::fs::write(dir.join("new.txt"), "brand new\n").unwrap();
            let ctx = egui::Context::default();
            let view = RepoView::new(git_core::Git::open(&dir).unwrap(), &ctx);
            let mut h = Harness { dir, ctx, view, texts: Vec::new() };
            h.until("status", |h| !h.view.status.is_empty());
            h
        }

        fn frame(&mut self, events: Vec<egui::Event>) {
            self.view.poll();
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1100.0, 900.0))),
                events,
                ..Default::default()
            };
            let view = &mut self.view;
            let mut out = self.ctx.clone().run_ui(input, |ui| {
                egui::CentralPanel::default().show(ui, |ui| show_editor(ui, view));
                crate::ui::dialogs::show(ui.ctx(), view);
            });
            out.textures_delta.clear();
        self.texts.clear();
            out.shapes.iter().for_each(|s| collect(&s.shape, &mut self.texts));
        }

        fn until(&mut self, what: &str, done: impl Fn(&Harness) -> bool) {
            let start = Instant::now();
            while !done(self) {
                assert!(start.elapsed() < Duration::from_secs(20), "timed out: {what}; on screen: {:?}", self.texts);
                std::thread::sleep(Duration::from_millis(10));
                self.frame(vec![]);
            }
        }

        fn find(&self, text: &str) -> Option<egui::Rect> {
            self.texts.iter().find(|(t, _)| t == text).map(|(_, r)| *r)
        }

        fn sees(&self, part: &str) -> bool {
            self.texts.iter().any(|(t, _)| t.contains(part))
        }

        fn click(&mut self, text: &str) {
            self.until(text, |h| h.find(text).is_some());
            let pos = self.find(text).unwrap().center();
            self.frame(vec![egui::Event::PointerMoved(pos)]);
            for pressed in [true, false] {
                self.frame(vec![egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                }]);
            }
            self.frame(vec![]);
        }

        fn open(&mut self, name: &str) {
            let path = self.view.folder.root.join(name);
            self.view.folder.load_file(path);
            self.frame(vec![]);
            self.frame(vec![]);
        }
    }

    #[test]
    fn close_button_sits_next_to_overview() {
        let mut h = Harness::new("header");
        h.open("a.txt");
        let (overview, close, path) =
            (h.find("\u{f060} Overview").unwrap(), h.find("\u{f00d}").unwrap(), h.find("\u{f15b} a.txt").unwrap());
        assert!(overview.right() < close.left() && close.right() < path.left());
        h.click("\u{f00d}");
        assert!(h.view.folder.open_file.is_none());
        h.open("a.txt");
        h.click("\u{f060} Overview");
        assert!(h.view.folder.open_file.is_none());
    }

    #[test]
    fn show_changes_stages_block_by_block() {
        let mut h = Harness::new("stage");
        h.open("a.txt");
        h.click("Show changes");
        h.until("diff", |h| h.sees("Stage"));
        // The whole file stays visible, including lines far from any change.
        assert!(!h.sees("unchanged line(s)") && h.sees("line 1") && h.sees("line 15") && h.sees("line 30"));
        assert!(!h.sees("Side-by-side") && h.view.diff.is_none());
        h.click("\u{f055} Stage");
        let dir = h.dir.clone();
        h.until("first block staged", |h| h.view.busy.is_none() && h.sees("TWENTYFIVE") && git(&dir, &["diff", "--cached"]).contains("+FIVE"));
        assert!(!git(&dir, &["diff", "--cached"]).contains("TWENTYFIVE"));
        h.until("one block left", |h| h.texts.iter().filter(|(t, _)| t == "\u{f055} Stage").count() == 1);
        h.click("\u{f055} Stage");
        // Nothing unstaged is left, so the staged diff takes over.
        h.until("staged diff", |h| h.sees("Unstage"));
        h.click("Show changes");
        assert!(h.view.folder.changes.is_none() && h.sees("line 1\n"));
    }

    #[test]
    fn files_over_one_megabyte_are_not_loaded() {
        let mut h = Harness::new("large");
        let limit = MB as usize;
        std::fs::write(h.dir.join("over.txt"), "x".repeat(limit + 1)).unwrap();
        std::fs::write(h.dir.join("fits.txt"), "x\n".repeat(limit / 2)).unwrap();
        h.open("over.txt");
        assert!(h.sees("Could not open file") && h.sees("File is too large to load") && h.sees("Open in Default App"));
        assert!(h.view.folder.open_file.as_ref().unwrap().content.is_empty());
        let path = h.view.folder.root.join("fits.txt");
        assert!(read_open_file(path, "fits.txt".into()).binary_or_error.is_none());
        // A higher limit lets the same file in.
        let over = h.view.folder.root.join("over.txt");
        let file = read_open_file_up_to(over, "over.txt".into(), 2 * MB);
        assert!(!file.too_large && file.content.len() == limit + 1);
    }

    #[test]
    fn show_changes_keeps_the_top_line() {
        let mut h = Harness::new("topline");
        let long: String = (1..=500).map(|n| format!("row {n}\n")).collect();
        std::fs::write(h.dir.join("long.txt"), &long).unwrap();
        git(&h.dir, &["add", "long.txt"]);
        // Changes above the visible part shift the diff rows against the line numbers.
        std::fs::write(h.dir.join("long.txt"), long.replace("row 3\n", "a\nb\nc\n").replace("row 50\n", "")).unwrap();
        h.view.jobs.load_status();
        h.until("status", |h| h.view.status.iter().any(|e| e.path == "long.txt"));
        h.open("long.txt");
        h.view.folder.restore_line = Some(200.0);
        h.frame(vec![]);
        h.frame(vec![]);
        assert!((h.view.folder.top_line - 200.0).abs() < 0.1);
        h.click("Show changes");
        // Line 201 of the new file is "row 200": two lines more, one less.
        h.until("diff", |h| h.view.folder.changes.as_ref().is_some_and(|c| c.data.is_some() && !c.restore) && h.sees("row 200"));
        h.frame(vec![]);
        assert!((h.view.folder.changes.as_ref().unwrap().top_line - 200.0).abs() < 0.1);
        assert!(!h.sees("row 198"));
        h.click("Show changes");
        h.frame(vec![]);
        assert!((h.view.folder.top_line - 200.0).abs() < 0.1);
    }

    #[test]
    fn clicking_the_change_strip_scrolls_there() {
        let mut h = Harness::new("strip");
        let long: String = (1..=500).map(|n| format!("row {n}\n")).collect();
        std::fs::write(h.dir.join("long.txt"), &long).unwrap();
        git(&h.dir, &["add", "long.txt"]);
        std::fs::write(h.dir.join("long.txt"), long.replace("row 3\n", "THREE\n").replace("row 480\n", "LATE\n")).unwrap();
        h.view.jobs.load_status();
        h.until("status", |h| h.view.status.iter().any(|e| e.path == "long.txt"));
        h.open("long.txt");
        h.click("Show changes");
        h.until("first change", |h| h.sees("THREE"));
        assert!(!h.sees("LATE"));
        // The panel is 1100x900 with an 8 point margin; the strip is its right edge.
        let pos = egui::pos2(1100.0 - 8.0 - 4.0, 850.0);
        h.frame(vec![egui::Event::PointerMoved(pos)]);
        for pressed in [true, false] {
            h.frame(vec![egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() }]);
        }
        h.until("late change", |h| h.sees("LATE") && !h.sees("THREE"));
    }

    #[test]
    fn rollback_updates_the_open_text() {
        let mut h = Harness::new("rollback");
        h.open("a.txt");
        h.click("Show changes");
        h.click("Select lines");
        h.until("selection buttons", |h| h.sees("Rollback 2 line(s)"));
        h.click("Rollback 2 line(s)…");
        assert!(h.view.dialog.is_some());
        let crate::ui::dialogs::Dialog::Confirm { op, .. } = h.view.dialog.take().unwrap() else { panic!("confirm dialog") };
        h.view.run(op);
        h.until("rolled back", |h| h.view.folder.open_file.as_ref().unwrap().content.contains("line 5\n"));
        let file = h.view.folder.open_file.as_ref().unwrap();
        assert!(!file.is_dirty() && file.content.contains("TWENTYFIVE"));
    }

    #[test]
    fn show_changes_needs_saved_changes() {
        let mut h = Harness::new("enabled");
        h.open("clean.txt");
        h.click("Show changes");
        assert!(h.view.folder.changes.is_none());
        h.open("a.txt");
        h.view.folder.open_file.as_mut().unwrap().content.push('x');
        h.frame(vec![]);
        h.click("Show changes");
        assert!(h.view.folder.changes.is_none());
        h.open("new.txt");
        h.click("Show changes");
        h.until("untracked diff", |h| h.sees("Stage") && h.sees("brand new"));
        h.open("a.txt");
        assert!(h.view.folder.changes.is_none());
    }
}
