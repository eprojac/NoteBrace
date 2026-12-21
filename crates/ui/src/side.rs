//! The side bar: the open files, and the folders of the project as a tree.

use std::cell::LazyCell;
use std::cmp::Ordering;
use std::collections::HashMap;
use std::path::{MAIN_SEPARATOR, Path, PathBuf};

use egui::{Align2, Color32, Id, Key, Rect, Sense, Stroke, Ui, pos2, vec2};
use notebrace_engine::search::index::{Exclude, ScanOptions};
use notebrace_engine::tools::git::FileStatus;
use notebrace_engine::view::ViewId;
use notebrace_engine::{Session, words};
use serde_json::{Map, json};

use crate::draw;
use crate::editor::{Act, Cx, run};
use crate::keys;
use crate::modal::{self, Ask};
use crate::tabs::title;
use crate::theme::{ROW, c, strong_font, ui_font};

#[derive(Clone, PartialEq, Debug)]
enum What {
    Heading(String),
    Open(ViewId),
    Folder { path: PathBuf, root: bool },
    File(PathBuf),
}

#[derive(Clone, Debug)]
struct Line {
    depth: usize,
    name: String,
    what: What,
}

type Listing = Vec<(String, PathBuf, bool)>;

#[derive(Default)]
pub struct Side {
    folders: HashMap<PathBuf, (u64, Listing)>,
    scroll: f32,
    /// The row the arrow keys are on.
    chosen: Option<What>,
    /// The row of the last click.
    clicked: Option<What>,
    /// Scroll to the chosen row.
    follow: bool,
    /// The file the tree was last scrolled to.
    current: Option<PathBuf>,
    menu: Option<What>,
}

/// Names in the order people expect: without case, numbers by their value.
fn natural(a: &str, b: &str) -> Ordering {
    let (mut a, mut b) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (a.peek().copied(), b.peek().copied()) {
            (None, None) => return Ordering::Equal,
            (None, _) => return Ordering::Less,
            (_, None) => return Ordering::Greater,
            (Some(x), Some(y)) if x.is_ascii_digit() && y.is_ascii_digit() => {
                let number = |i: &mut std::iter::Peekable<std::str::Chars<'_>>| {
                    let mut n = 0u128;
                    while let Some(d) = i.next_if(char::is_ascii_digit).and_then(|d| d.to_digit(10)) {
                        n = n.saturating_mul(10).saturating_add(u128::from(d));
                    }
                    n
                };
                match number(&mut a).cmp(&number(&mut b)) {
                    Ordering::Equal => {}
                    other => return other,
                }
            }
            (Some(x), Some(y)) => {
                match x.to_lowercase().cmp(y.to_lowercase()) {
                    Ordering::Equal => {}
                    other => return other,
                }
                a.next();
                b.next();
            }
        }
    }
}

fn read(path: &Path, root: &Path, hide: &Exclude) -> Listing {
    let mut out: Listing = std::fs::read_dir(path)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let path = e.path();
            let name = e.file_name().to_string_lossy().into_owned();
            let rel = path.strip_prefix(root).ok()?.to_string_lossy().replace('\\', "/");
            let folder = path.is_dir();
            let hidden = if folder { hide.folder(&rel) } else { hide.file(&rel) };
            (!hidden).then_some((name, path, folder))
        })
        .collect();
    out.sort_by(|a, b| b.2.cmp(&a.2).then_with(|| natural(&a.0, &b.0)).then_with(|| a.0.cmp(&b.0)));
    out
}

impl Side {
    fn lines(&mut self, s: &Session) -> Vec<Line> {
        let mut out = Vec::new();
        let peek = s.palette.as_ref().and_then(|p| p.peek);
        let open = |g: &notebrace_engine::Group| -> Vec<Line> {
            g.tabs.iter().filter(|v| Some(**v) != peek).map(|v| Line { depth: 0, name: title(s, *v), what: What::Open(*v) }).collect()
        };
        if s.tabs().any(|v| Some(v) != peek) {
            if s.groups.len() == 1 {
                out.push(heading("Tabs"));
                out.extend(s.groups.first().map(open).unwrap_or_default());
            } else {
                for (i, g) in s.groups.iter().enumerate() {
                    out.push(heading(&format!("Pane {}", i + 1)));
                    out.extend(open(g));
                }
            }
        }
        if !s.project.folders.is_empty() {
            out.push(heading("Project"));
        }
        let set = s.settings();
        let rev = s.bg.folders_rev;
        for f in &s.project.folders {
            let list = |a: &[String], b: &[String]| a.iter().chain(b).cloned().collect();
            // Needed only when a folder is read again, and slow to make.
            let hide = LazyCell::new(|| {
                Exclude::new(&ScanOptions {
                    file_exclude: list(&set.hidden_files, &f.hidden_files),
                    folder_exclude: list(&set.hidden_folders, &f.hidden_folders),
                    use_gitignore: false,
                    max_files: 0,
                })
            });
            out.push(Line { depth: 0, name: f.label(), what: What::Folder { path: f.path.clone(), root: true } });
            if s.open_folders.contains(&f.path) {
                self.tree(s, &f.path, &f.path, 1, rev, &hide, &mut out);
            }
        }
        self.folders.retain(|_, (r, _)| *r == rev);
        out
    }

    fn tree(
        &mut self,
        s: &Session,
        root: &Path,
        path: &Path,
        depth: usize,
        rev: u64,
        hide: &LazyCell<Exclude, impl FnOnce() -> Exclude>,
        out: &mut Vec<Line>,
    ) {
        if depth > 60 {
            return;
        }
        if self.folders.get(path).is_none_or(|(r, _)| *r != rev) {
            self.folders.insert(path.to_path_buf(), (rev, read(path, root, hide)));
        }
        for (name, path, folder) in self.folders.get(path).map(|(_, l)| l.clone()).unwrap_or_default() {
            if folder {
                out.push(Line { depth, name, what: What::Folder { path: path.clone(), root: false } });
                if s.open_folders.contains(&path) {
                    self.tree(s, root, &path, depth + 1, rev, hide, out);
                }
            } else {
                out.push(Line { depth, name, what: What::File(path) });
            }
        }
    }

    /// Puts the row of `path` in sight and marks it.
    pub fn reveal(&mut self, path: PathBuf) {
        self.chosen = Some(What::File(path));
        self.follow = true;
    }

    pub fn show(&mut self, ui: &mut Ui, s: &mut Session, rect: Rect, top: f32, focused: bool, cx: &mut Cx<'_>) {
        let h = &cx.theme.chrome;
        let p = ui.painter_at(rect);
        p.rect_filled(rect, 0, c(h.side_bar));
        p.vline(rect.right() - 0.5, rect.y_range(), Stroke::new(1.0, c(h.border)));
        let area = Rect::from_min_max(pos2(rect.left(), rect.top() + top + 4.0), rect.max);
        let back = ui.interact(rect, Id::unique("side bar"), Sense::click_and_drag());
        if top > 0.0 && ui.input(|i| i.pointer.press_origin().or(i.pointer.latest_pos())).is_some_and(|o| o.y < rect.top() + top) {
            draw::title_strip(ui, &back);
        }
        // The file in front shows in the tree.
        let current = s.active_view().and_then(|v| s.doc_of(v)).and_then(|d| d.path.clone());
        let lines = self.lines(s);
        if current != self.current {
            self.current = current.clone();
            if let Some(i) = lines.iter().position(|l| matches!(&l.what, What::File(p) if Some(p) == current.as_ref())) {
                self.bring(i, area);
            }
        }
        if focused {
            self.keys(ui, s, &lines, area, cx);
        }
        if std::mem::take(&mut self.follow)
            && let Some(i) = self.chosen.as_ref().and_then(|w| lines.iter().position(|l| l.what == *w))
        {
            self.bring(i, area);
        }
        if ui.rect_contains_pointer(rect) {
            self.scroll -= ui.input(|i| i.smooth_scroll_delta().y);
        }
        self.scroll = self.scroll.clamp(0.0, (lines.len() as f32 * ROW + 12.0 - area.height()).max(0.0));
        if lines.is_empty() {
            let mid = pos2(area.center().x, area.top() + 60.0);
            draw::label(&p, mid, Align2::CENTER_CENTER, "No folder is open", ui_font(12.5), c(h.text_faint));
            let r = Rect::from_center_size(mid + vec2(0.0, 34.0), vec2(120.0, 28.0));
            let b = ui.interact(r, Id::unique("open a folder"), Sense::click());
            p.rect_filled(r, 5, c(if b.hovered() { h.button_hover } else { h.button }));
            draw::label(&p, r.center(), Align2::CENTER_CENTER, "Open Folder\u{2026}", ui_font(12.5), c(h.button_text));
            b.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Open Folder"));
            if b.clicked() {
                cx.acts.push(run("file.openFolder", json!({})));
            }
        }
        let clip = p.with_clip_rect(area);
        let first = (self.scroll / ROW) as usize;
        let count = (area.height() / ROW) as usize + 2;
        let pointer = back.hover_pos().filter(|q| area.contains(*q));
        for (i, line) in lines.iter().enumerate().skip(first).take(count) {
            let r = Rect::from_min_size(pos2(area.left(), area.top() + i as f32 * ROW - self.scroll), vec2(area.width() - 1.0, ROW));
            let over = pointer.is_some_and(|q| r.contains(q));
            self.line(ui, &clip, s, line, r, over, focused, current.as_deref(), cx);
        }
        // Clicks go through the one response of the whole bar, so that thousands of rows cost nothing.
        let hit = pointer.map(|q| ((q.y - area.top() + self.scroll) / ROW) as usize).and_then(|i| lines.get(i));
        if back.clicked() {
            // The first click may have opened a tab, and the rows below it moved: the quick ones after it
            // are for the same row.
            let again = back.double_clicked() || back.triple_clicked();
            let same = self.clicked.take().filter(|_| again).and_then(|what| lines.iter().find(|l| l.what == what));
            if let Some(line) = same.or(hit) {
                let q = pointer.unwrap_or_default();
                self.clicked = Some(line.what.clone());
                self.chosen.clone_from(&self.clicked);
                self.click(ui, s, line, q.x > area.right() - 26.0, back.double_clicked(), cx);
            }
        } else if back.middle_clicked()
            && let Some(Line { what: What::Open(v), .. }) = hit
        {
            cx.acts.push(run("file.close", json!({"view": v.0})));
        }
        if back.secondary_clicked() {
            self.menu = hit.map(|l| l.what.clone());
            self.chosen.clone_from(&self.menu);
        }
        if let Some(what) = self.menu.clone() {
            back.context_menu(|ui| self.context(ui, s, &what, cx));
        }
    }

    fn bring(&mut self, i: usize, area: Rect) {
        let y = i as f32 * ROW;
        if y < self.scroll || y + ROW > self.scroll + area.height() {
            self.scroll = (y - area.height() / 2.0).max(0.0);
        }
    }

    fn line(&self, ui: &Ui, p: &egui::Painter, s: &Session, line: &Line, r: Rect, over: bool, focused: bool, current: Option<&Path>, cx: &Cx<'_>) {
        let h = &cx.theme.chrome;
        let mid = r.center().y;
        if let What::Heading(text) = &line.what {
            draw::label(p, pos2(r.left() + 14.0, mid + 1.0), Align2::LEFT_CENTER, text, strong_font(11.0), c(h.side_bar_heading));
            return;
        }
        let active = match &line.what {
            What::Open(v) => s.groups.iter().any(|g| g.active == Some(*v)) && s.active_view() == Some(*v),
            What::File(path) => current == Some(path),
            _ => false,
        };
        let row = r.shrink2(vec2(6.0, 0.5));
        if active {
            p.rect_filled(row, 5, c(h.side_bar_selected));
        } else if over {
            p.rect_filled(row, 5, c(h.side_bar_hover));
        }
        if focused && self.chosen.as_ref() == Some(&line.what) {
            p.rect_stroke(row, 5, Stroke::new(1.0, c(h.input_focus)), egui::StrokeKind::Inside);
        }
        let left = r.left() + 16.0 + line.depth as f32 * 14.0;
        let mut ink = c(h.side_bar_text);
        let mut mark = None;
        if let What::Open(v) = &line.what {
            let dirty = s.doc_of(*v).is_some_and(|d| d.is_dirty());
            let near = Rect::from_center_size(pos2(r.right() - 18.0, mid), vec2(16.0, 16.0));
            if over {
                let on = ui.input(|i| i.pointer.latest_pos()).is_some_and(|q| near.contains(q));
                draw::cross(p, near.center(), 3.5, Stroke::new(1.3, if on { c(h.text) } else { c(h.text_soft) }));
            } else if dirty {
                p.circle_filled(near.center(), 3.2, c(h.text_soft));
            }
            let g = draw::line(p, &line.name, ui_font(13.0), ink, r.right() - left - 30.0);
            draw::put(p, left, mid, g);
            return;
        }
        if let What::Folder { path, .. } = &line.what {
            draw::arrow(p, pos2(left - 2.0, mid), 3.6, s.open_folders.contains(path), Stroke::new(1.3, c(h.text_soft)));
            let inside =
                s.bg.git
                    .status
                    .range::<Path, _>((std::ops::Bound::Excluded(path.as_path()), std::ops::Bound::Unbounded))
                    .take_while(|(q, _)| q.starts_with(path));
            if let Some(color) = inside.filter_map(|(_, f)| tint(*f, cx)).next() {
                ink = color;
            }
        } else if let What::File(path) = &line.what
            && let Some(f) = s.bg.git.status.get(path)
        {
            ink = if *f == FileStatus::Ignored { c(h.text_faint) } else { tint(*f, cx).unwrap_or(ink) };
            mark = Some(match f {
                FileStatus::Modified | FileStatus::Renamed => "M",
                FileStatus::Added => "A",
                FileStatus::Untracked => "U",
                FileStatus::Conflicted => "!",
                FileStatus::Deleted => "D",
                FileStatus::Ignored => "",
            });
        }
        if let Some(mark) = mark {
            draw::label(p, pos2(r.right() - 18.0, mid), Align2::CENTER_CENTER, mark, ui_font(11.0), ink);
        }
        let g = draw::line(p, &line.name, ui_font(13.0), ink, r.right() - left - 36.0);
        draw::put(p, left + 8.0, mid, g);
    }

    fn click(&mut self, ui: &Ui, s: &mut Session, line: &Line, at_end: bool, double: bool, cx: &mut Cx<'_>) {
        let m = ui.input(|i| i.modifiers);
        match &line.what {
            What::Heading(_) => {}
            What::Open(v) if at_end => cx.acts.push(run("file.close", json!({"view": v.0}))),
            What::Open(v) => {
                let command = if double {
                    "tab.keep"
                } else if keys::adding(&m) {
                    "tab.toggleShown"
                } else {
                    "tab.activate"
                };
                cx.acts.push(run(command, json!({"view": v.0})));
                cx.acts.push(Act::Focus(*v));
            }
            What::Folder { path, .. } => self.fold(s, path, !s.open_folders.contains(path), m.alt),
            What::File(path) => {
                let preview = !double && s.settings().click_previews_file;
                if double || preview {
                    cx.acts.push(run("file.open", json!({"path": path.to_string_lossy(), "preview": preview, "beside": keys::adding(&m)})));
                }
            }
        }
    }

    /// Opens or closes a folder, with every folder in it when `all`.
    fn fold(&mut self, s: &mut Session, path: &Path, open: bool, all: bool) {
        if !open {
            s.open_folders.remove(path);
            if all {
                s.open_folders.retain(|p| !p.starts_with(path));
            }
        } else if all {
            let set = s.settings();
            let hide = Exclude::new(&ScanOptions {
                file_exclude: Vec::new(),
                folder_exclude: set.hidden_folders.clone(),
                use_gitignore: false,
                max_files: 0,
            });
            let mut left = vec![path.to_path_buf()];
            // Enough for any real project; a whole disk is not opened by accident.
            while let Some(next) = left.pop().filter(|_| s.open_folders.len() < 5000) {
                left.extend(read(&next, path, &hide).into_iter().filter(|e| e.2).map(|e| e.1));
                s.open_folders.insert(next);
            }
        } else {
            s.open_folders.insert(path.to_path_buf());
        }
        s.watch();
        s.changes += 1;
    }

    fn keys(&mut self, ui: &Ui, s: &mut Session, lines: &[Line], area: Rect, cx: &mut Cx<'_>) {
        let rows: Vec<&Line> = lines.iter().filter(|l| !matches!(l.what, What::Heading(_))).collect();
        let Some(end) = rows.len().checked_sub(1) else { return };
        let at = self.chosen.as_ref().and_then(|w| rows.iter().position(|l| l.what == *w));
        let events = ui.input(|i| i.events.clone());
        let page = (area.height() / ROW) as usize;
        for event in events {
            let egui::Event::Key { key, pressed: true, modifiers, .. } = event else { continue };
            let go = |i: usize| rows.get(i.min(end)).map(|l| l.what.clone());
            let now = at.unwrap_or(0);
            let next = match key {
                Key::ArrowDown => go(at.map_or(0, |i| i + 1)),
                Key::ArrowUp => go(now.saturating_sub(1)),
                Key::Home => go(0),
                Key::End => go(end),
                Key::PageDown => go(now + page),
                Key::PageUp => go(now.saturating_sub(page)),
                Key::ArrowRight | Key::ArrowLeft => {
                    let right = key == Key::ArrowRight;
                    match self.chosen.clone() {
                        Some(What::Folder { path, .. }) if s.open_folders.contains(&path) != right => {
                            self.fold(s, &path, right, modifiers.alt);
                            None
                        }
                        Some(What::Folder { path, .. } | What::File(path)) if !right => rows
                            .iter()
                            .map(|l| &l.what)
                            .find(|w| matches!(w, What::Folder { path: q, .. } if Some(q.as_path()) == path.parent()))
                            .cloned(),
                        _ => go(now + usize::from(right)),
                    }
                }
                Key::Enter => {
                    match self.chosen.clone() {
                        Some(What::File(path)) => {
                            cx.acts.push(run("file.open", json!({"path": path.to_string_lossy()})));
                            cx.acts.push(Act::FocusText);
                        }
                        Some(What::Open(v)) => {
                            cx.acts.push(run("tab.activate", json!({"view": v.0})));
                            cx.acts.push(Act::Focus(v));
                        }
                        Some(What::Folder { path, .. }) => self.fold(s, &path, !s.open_folders.contains(&path), false),
                        _ => {}
                    }
                    None
                }
                Key::F2 => {
                    if let Some(What::File(path) | What::Folder { path, root: false, .. }) = &self.chosen {
                        rename(cx, path);
                    }
                    None
                }
                Key::Delete | Key::Backspace => {
                    if let Some(What::File(path) | What::Folder { path, root: false, .. }) = &self.chosen
                        && (key == Key::Delete || modifiers.command)
                    {
                        cx.acts.push(run("file.trash", json!({"path": path.to_string_lossy()})));
                    }
                    None
                }
                _ => None,
            };
            if next.is_some() {
                self.chosen = next;
                self.follow = true;
            }
        }
    }

    fn context(&mut self, ui: &mut Ui, s: &mut Session, what: &What, cx: &mut Cx<'_>) {
        ui.set_min_width(210.0);
        let mut item = |ui: &mut Ui, label: &str, act: &mut dyn FnMut() -> Act| {
            if ui.add(egui::Button::new(label).fill(Color32::TRANSPARENT).min_size(vec2(200.0, 24.0)).wrap_mode(egui::TextWrapMode::Extend)).clicked()
            {
                cx.acts.push(act());
                ui.close();
            }
        };
        match what {
            What::Heading(_) => ui.close(),
            What::Open(v) => {
                let id = json!({"view": v.0});
                item(ui, "Close", &mut || run("file.close", id.clone()));
                if let Some(path) = s.doc_of(*v).and_then(|d| d.path.clone()) {
                    item(ui, words::REVEAL, &mut || run("file.reveal", json!({"path": path.to_string_lossy()})));
                    item(ui, "Copy Path", &mut || run("file.copyPath", json!({"path": path.to_string_lossy()})));
                }
            }
            What::Folder { path, root, .. } => {
                let ask = |title: &str, command: &'static str| {
                    let folder = Some(path.clone());
                    Act::Ask(Ask::Line(modal::Line { title: title.into(), value: String::new(), command, param: "path", args: Map::new(), folder }))
                };
                item(ui, "New File\u{2026}", &mut || ask("Name of the new file", "file.create"));
                item(ui, "New Folder\u{2026}", &mut || ask("Name of the new folder", "file.createFolder"));
                ui.separator();
                let inside = format!("{}{MAIN_SEPARATOR}", path.display());
                item(ui, "Find in Folder\u{2026}", &mut || run("find.show", json!({"panel": "files", "where": inside})));
                item(ui, words::REVEAL, &mut || run("file.reveal", json!({"path": path.to_string_lossy()})));
                item(ui, "Copy Path", &mut || run("file.copyPath", json!({"path": path.to_string_lossy()})));
                ui.separator();
                if *root {
                    item(ui, "Take Out of Project", &mut || run("project.removeFolder", json!({"path": path.to_string_lossy()})));
                } else {
                    item(ui, "Rename\u{2026}", &mut || Act::Ask(rename_ask(path)));
                    item(ui, words::MOVE_TO_TRASH, &mut || run("file.trash", json!({"path": path.to_string_lossy()})));
                }
            }
            What::File(path) => {
                item(ui, "Open", &mut || run("file.open", json!({"path": path.to_string_lossy()})));
                item(ui, "Open to the Side", &mut || run("file.open", json!({"path": path.to_string_lossy(), "beside": true})));
                ui.separator();
                item(ui, "Rename\u{2026}", &mut || Act::Ask(rename_ask(path)));
                item(ui, "Duplicate", &mut || run("file.duplicate", json!({"path": path.to_string_lossy()})));
                item(ui, words::MOVE_TO_TRASH, &mut || run("file.trash", json!({"path": path.to_string_lossy()})));
                ui.separator();
                item(ui, words::REVEAL, &mut || run("file.reveal", json!({"path": path.to_string_lossy()})));
                item(ui, "Copy Path", &mut || run("file.copyPath", json!({"path": path.to_string_lossy()})));
            }
        }
    }
}

fn heading(text: &str) -> Line {
    Line { depth: 0, name: String::new(), what: What::Heading(text.into()) }
}

fn rename_ask(path: &Path) -> Ask {
    let value = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let args = Map::from_iter([("path".to_owned(), json!(path.to_string_lossy()))]);
    Ask::Line(modal::Line { title: "New name".into(), value, command: "file.rename", param: "to", args, folder: None })
}

fn rename(cx: &mut Cx<'_>, path: &Path) {
    cx.acts.push(Act::Ask(rename_ask(path)));
}

fn tint(f: FileStatus, cx: &Cx<'_>) -> Option<Color32> {
    let h = &cx.theme.chrome;
    Some(c(match f {
        FileStatus::Modified | FileStatus::Renamed => h.git_modified,
        FileStatus::Added => h.git_added,
        FileStatus::Untracked => h.git_untracked,
        FileStatus::Conflicted => h.git_conflict,
        FileStatus::Deleted => h.git_modified,
        FileStatus::Ignored => return None,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_sort_by_value() {
        let mut names = ["b10", "b9", "A2", "a10", "c"];
        names.sort_by(|a, b| natural(a, b));
        assert_eq!(names, ["A2", "a10", "b9", "b10", "c"]);
        for (a, b, order) in
            [("a", "a1", Ordering::Less), ("a1b", "a1", Ordering::Greater), ("Read me", "read ME", Ordering::Equal), ("a7", "a007", Ordering::Equal)]
        {
            assert_eq!(natural(a, b), order, "{a} and {b}");
        }
    }
}
