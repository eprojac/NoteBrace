//! The window: everything an egui pass shows, and what the keyboard and mouse do to the session.
//! See "The window" in `docs/architecture.md` for what the host around it does.

use std::collections::{HashMap, VecDeque};
use web_time::{Duration, Instant};

use egui::{Align2, Color32, Event, EventFilter, Id, ImeEvent, Rect, Sense, Stroke, pos2, vec2};
use notebrace_config::keys::{Chord, Key, KeyScheme, Mods};
use notebrace_config::settings::CaretMotion;
use notebrace_engine::request::PaletteKind;
use notebrace_engine::view::ViewId;
use notebrace_engine::{Handled, Layout, Request, Session, menu};
use serde_json::{Value, json};

mod bytes;
mod clicks;
mod code;
mod draw;
mod editor;
mod keys;
mod menus;
mod minimap;
mod modal;
mod overlay;
mod panel;
mod popups;
mod primary;
mod settings;
mod side;
mod status;
mod tabs;
mod theme;
mod vim;

use editor::{Act, Cx, Editor};
use modal::{Closing, Modal};
use theme::{MENU_BAR, STATUS, TAB_STRIP, Theme, c, strong_font, ui_font};

/// Which part has the keyboard while no field, list or question does.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Focus {
    Text,
    Side,
}

pub struct Ui {
    pub session: Session,
    /// Show the menu bar inside the window: everywhere but on a Mac.
    pub in_window_menu: bool,
    /// Room left free at the left end of the top strip, for a Mac's window buttons.
    pub title_inset: f32,
    /// Whether the system is in dark mode, where the host knows better than egui.
    pub system_dark: Option<bool>,
    theme: Theme,
    /// The colours or fonts may have to be set up again.
    stale: bool,
    system_is_dark: bool,
    /// The face code is drawn with, as the settings name it.
    face: Option<String>,
    focus: Focus,
    editors: HashMap<ViewId, Editor>,
    bytes: HashMap<ViewId, bytes::BytesUi>,
    /// One of the controls over bytes has the keyboard, not the bytes.
    in_controls: bool,
    tabs: tabs::Tabs,
    side: side::Side,
    overlay: overlay::Overlay,
    /// The list that is open.
    listed: Option<PaletteKind>,
    panel: panel::PanelUi,
    status: status::Status,
    popups: popups::Popups,
    settings: settings::SettingsUi,
    modal: Option<Modal>,
    /// Questions that wait until the one that shows is answered.
    questions: VecDeque<Modal>,
    /// The field of the panel that has the keyboard, or had it when a question or a list came up.
    field: Option<Id>,
    /// The window had the keyboard in the last pass.
    in_front: bool,
    closing: Option<Closing>,
    host: Vec<Request>,
    /// Width of the side bar once it was dragged.
    side_width: Option<f32>,
    /// Text an input method is still composing.
    preedit: String,
    /// When a key or the mouse last did something, which starts the caret's blinking afresh.
    touched: Instant,
    /// Key presses for the field with the keyboard that came from the host's menu.
    later: Vec<Event>,
    /// How far fingers have pinched since the font last changed.
    pinch: f32,
    /// What other programs can paste with the middle button, on Linux.
    selected: primary::Offer,
}

/// Every key, so that Tab, the arrows and Escape come to the text.
const ALL_KEYS: EventFilter = EventFilter { tab: true, horizontal_arrows: true, vertical_arrows: true, escape: true };

/// Has the keyboard while a question without a field waits for its answer.
fn question_id() -> Id {
    Id::unique("question keyboard")
}

fn side_id() -> Id {
    Id::unique("side bar keyboard")
}

/// Gives `id` egui's keyboard focus with every key.
fn hold(ctx: &egui::Context, id: Id) {
    ctx.memory_mut(|m| {
        m.request_focus_with_filter(id, ALL_KEYS);
        // egui forgets a focused id that no widget used.
        m.set_focus_lock_filter(id, ALL_KEYS);
    });
}

impl Ui {
    /// Gives `ctx` the fonts. Once for each egui context, before the first pass.
    pub fn install(ctx: &egui::Context) {
        ctx.set_fonts(theme::fonts("").0);
        #[cfg(not(target_family = "wasm"))]
        ctx.add_font_provider(std::sync::Arc::new(egui_system_font_provider::SystemFontProvider::new()));
        ctx.options_mut(|o| {
            o.zoom_with_keyboard = false;
            // The key that quits is in the key files, like every other.
            o.quit_shortcuts.clear();
        });
    }

    pub fn new(session: Session) -> Self {
        let theme = Theme::new(session.prefs.scheme(true));
        Self {
            session,
            in_window_menu: !cfg!(target_os = "macos"),
            title_inset: 0.0,
            system_dark: None,
            theme,
            stale: true,
            system_is_dark: true,
            face: None,
            focus: Focus::Text,
            editors: HashMap::new(),
            bytes: HashMap::new(),
            in_controls: false,
            tabs: tabs::Tabs::default(),
            side: side::Side::default(),
            overlay: overlay::Overlay::default(),
            listed: None,
            panel: panel::PanelUi::default(),
            status: status::Status::default(),
            popups: popups::Popups::default(),
            settings: settings::SettingsUi::default(),
            modal: None,
            questions: VecDeque::new(),
            field: None,
            in_front: true,
            closing: None,
            host: Vec::new(),
            side_width: None,
            preedit: String::new(),
            touched: Instant::now(),
            later: Vec::new(),
            pinch: 1.0,
            selected: primary::Offer::default(),
        }
    }

    /// What happens without being drawn: background work, and waking up for it. Call it once a pass
    /// before [`Self::show`], and while the window is hidden.
    pub fn logic(&mut self, ctx: &egui::Context) {
        self.settle(ctx);
        self.session.questioned = self.modal.is_some();
        self.session.side_focused = self.focus == Focus::Side;
        if self.session.tick() {
            ctx.request_repaint();
        }
        self.settle(ctx);
        if let Some(wait) = self.session.next_tick() {
            ctx.request_repaint_after(wait);
        }
    }

    /// Takes the requests only the host can answer, oldest first: `SetClipboard`, `OpenFiles`,
    /// `OpenFolder`, `SaveAs`, `SaveProjectAs`, `OpenProject`, `FullScreen`, `NewWindow`,
    /// `CloseWindow`, `Quit` and `Reveal`. The others are handled here.
    pub fn host_requests(&mut self) -> Vec<Request> {
        std::mem::take(&mut self.host)
    }

    /// Runs a command; what goes wrong shows in the status bar. False when it did.
    pub fn run(&mut self, command: &str, args: &Value) -> bool {
        self.touched = Instant::now();
        // The text under a question waits for the answer; the window itself does not.
        if self.modal.is_some() && !["app.", "window."].iter().any(|free| command.starts_with(free)) {
            return false;
        }
        self.session.run_shown(command, args)
    }

    /// Takes a key press that did not come through egui, such as the shortcut of a menu item.
    /// Does what the same press in the window does, whichever part has the keyboard.
    pub fn press(&mut self, chord: Chord) {
        self.touched = Instant::now();
        if self.modal.is_none() && self.in_text() {
            self.session.press(chord);
            return;
        }
        if self.modal.is_none() && self.is_shortcut(&chord) && self.session.press_in_field(chord) != Handled::No {
            return;
        }
        // Nothing of ours: the field takes it as it would take it from the keyboard.
        let event = match chord.key {
            Key::Char('c') => Some(Event::Copy),
            Key::Char('x') => Some(Event::Cut),
            Key::Char('v') => self.session.system_clipboard.as_ref().and_then(|read| read()).map(Event::Paste),
            _ => keys::event(chord),
        };
        self.later.extend(event);
    }

    /// Shows `text` in the status bar for a while.
    pub fn say(&mut self, text: impl Into<String>, bad: bool) {
        self.status.say(text.into(), bad);
    }

    /// What the status bar says now, for tests and scripts.
    pub fn message(&self) -> Option<&str> {
        self.status.message()
    }

    /// Where `column` of display row `row` is in the text in front, for tests and scripts: the
    /// middle of the row's height. Nothing when the row is not on screen.
    pub fn place_of(&self, row: usize, column: f32) -> Option<egui::Pos2> {
        self.place_in(self.session.active_view()?, row, column)
    }

    /// The same in any view that shows.
    pub fn place_in(&self, id: ViewId, row: usize, column: f32) -> Option<egui::Pos2> {
        self.editors.get(&id)?.place_of(self.session.view(id)?, row, column)
    }

    /// Where a byte of the file in front is on screen, among the digits or among the characters.
    pub fn place_of_byte(&self, at: u64, character: bool) -> Option<egui::Pos2> {
        self.bytes.get(&self.session.active_view()?)?.place_of(at, character)
    }

    /// Where the rows of the settings window are, for tests and scripts.
    // Only tests call it. A function this small is copied into the crate that calls it, and on
    // GitHub's runners the coverage report did not count the calls of such copies.
    #[inline(never)]
    pub fn settings_rows(&self) -> Option<Rect> {
        self.settings.list
    }

    /// The colour behind everything, for the window before its first frame.
    pub fn ground(&self) -> Color32 {
        c(self.theme.scheme.background)
    }

    /// Whether the window is dark, for the system's title bar.
    pub fn is_dark(&self) -> bool {
        self.theme.scheme.dark
    }

    /// The text has the keyboard, and not a field, a list or a question.
    fn in_text(&self) -> bool {
        self.focus == Focus::Text
            && !self.in_controls
            && self.session.palette.is_none()
            && self.session.settings_window.is_none()
            && !self.session.panel_focused
    }

    /// The side bar has the keyboard, and no list or window over it.
    fn in_side_bar(&self) -> bool {
        self.focus == Focus::Side && self.session.palette.is_none() && self.session.settings_window.is_none()
    }

    /// Keys that mean a command also where text is typed into a field. F2 gives a file in the side bar
    /// another name.
    fn is_shortcut(&self, chord: &Chord) -> bool {
        let renames = *chord == Chord::new(Mods::NONE, Key::F(2)) && self.in_side_bar();
        chord.mods.ctrl || chord.mods.super_key || chord.mods.alt || matches!(chord.key, Key::F(_)) && !renames
    }

    // ---- Requests ----

    fn settle(&mut self, ctx: &egui::Context) {
        let dark = self.system_dark.unwrap_or_else(|| ctx.system_theme() != Some(egui::Theme::Light));
        if dark != self.system_is_dark {
            (self.system_is_dark, self.stale) = (dark, true);
        }
        while let Some(request) = self.session.requests.pop_front() {
            match request {
                Request::Message { text, bad } => self.status.say(text, bad),
                Request::FocusPanel => {
                    self.focus = Focus::Text;
                    self.panel.focus = true;
                    self.session.panel_focused = true;
                }
                Request::FocusEditor => self.focus_text(ctx),
                Request::FocusBack => self.focus_back(ctx),
                Request::FocusSideBar => {
                    self.focus = Focus::Side;
                    self.leave_panel(ctx);
                }
                Request::RevealInSideBar(path) => self.side.reveal(path),
                Request::SettingsChanged => {
                    self.stale = true;
                    self.side_width = None;
                }
                other => match modal_of(other) {
                    // Quitting twice asks once.
                    Ok(modal) if self.modal.iter().chain(&self.questions).any(|q| q.repeats(&modal)) => {}
                    Ok(modal) => self.questions.push_back(modal),
                    Err(other) => self.host.push(other),
                },
            }
            ctx.request_repaint();
        }
        // What cannot be seen cannot have the keyboard.
        if self.focus == Focus::Side && (!self.session.settings().side_bar || self.session.focus_mode) {
            self.focus = Focus::Text;
        }
        while self.modal.is_none()
            && let Some(next) = self.questions.pop_front()
        {
            ctx.request_repaint();
            match &next.ask {
                // Answered with the question before this one.
                modal::Ask::Question(modal::Question::Close { views, then }) if modal::dirty(&self.session, views).is_empty() => {
                    self.session.close(views, false, *then)
                }
                _ => self.modal = Some(next).filter(|q| q.counts(&self.session)),
            }
        }
        if std::mem::take(&mut self.stale) {
            self.dress(ctx);
        } else {
            self.theme.apply_again(ctx, self.session.settings());
        }
        let kind = self.session.palette.as_ref().map(|p| p.kind.clone());
        if kind != self.listed {
            if kind.is_some() {
                self.overlay.opened();
            }
            self.listed = kind;
        }
        // Closing goes on once everything is written.
        if let Some(closing) = &self.closing
            && modal::dirty(&self.session, &closing.views).is_empty()
            && let Some(Closing { views, then }) = self.closing.take()
        {
            self.session.close(&views, false, then);
            ctx.request_repaint();
        }
    }

    /// Gives the keyboard back to the field of the panel or the side bar that had it.
    fn focus_back(&mut self, ctx: &egui::Context) {
        let panel = self.session.panel.is_some_and(|p| p != notebrace_engine::request::Panel::Output);
        if let Some(field) = self.field.filter(|_| panel) {
            ctx.memory_mut(|m| m.request_focus(field));
            self.session.panel_focused = true;
        } else if self.focus == Focus::Text {
            self.focus_text(ctx);
        }
        ctx.request_repaint();
    }

    /// Takes the keyboard from the panel's fields. One that kept egui's focus would have it again in
    /// the next pass.
    fn leave_panel(&mut self, ctx: &egui::Context) {
        self.session.panel_focused = false;
        self.panel.focus = false;
        self.field = None;
        if panel::has_keyboard(ctx) {
            ctx.memory_mut(|m| m.stop_text_input());
        }
    }

    fn focus_text(&mut self, ctx: &egui::Context) {
        (self.focus, self.in_controls) = (Focus::Text, false);
        self.leave_panel(ctx);
        self.session.output_focused = false;
        self.touched = Instant::now();
        ctx.request_repaint();
    }

    /// Takes colours, fonts and sizes from the settings.
    fn dress(&mut self, ctx: &egui::Context) {
        let settings = self.session.prefs.settings.clone();
        self.theme = Theme::new(self.session.prefs.scheme(self.system_is_dark));
        if self.face.as_ref() != Some(&settings.text_font) {
            let (fonts, found) = theme::fonts(&settings.text_font);
            ctx.set_fonts(fonts);
            if !found {
                self.status.say(format!("There is no font called {}", settings.text_font), true);
            }
            self.face = Some(settings.text_font.clone());
        }
        ctx.set_zoom_factor(settings.interface_scale);
        self.theme.apply(ctx, &settings);
        for editor in self.editors.values_mut() {
            editor.forget_colours();
        }
        self.settings.forget_colours();
        ctx.request_repaint();
    }

    // ---- Keys ----

    /// The bytes in front, when a file shows as them.
    fn front_bytes(&self) -> Option<&bytes::BytesUi> {
        let id = self.session.active_view().filter(|id| self.session.shows_bytes(*id))?;
        self.bytes.get(&id)
    }

    /// Tab goes from bytes to their controls. After the last of these it comes back.
    fn goes_to_controls(&mut self, ctx: &egui::Context, chord: &Chord) -> bool {
        let mods = chord.mods;
        let plain = chord.key == Key::Tab && !(mods.ctrl || mods.alt || mods.super_key);
        let Some(control) = self.front_bytes().filter(|_| plain).and_then(|b| b.control(mods.shift)) else { return false };
        ctx.memory_mut(|m| m.request_focus(control));
        self.in_controls = true;
        true
    }

    /// Gives the pass's key events to the session, and takes the ones it used out of the input.
    fn keyboard(&mut self, ctx: &egui::Context) {
        let later = std::mem::take(&mut self.later);
        // The questions and the panel of find go round their own parts.
        let own = self.modal.is_some() || panel::has_keyboard(ctx);
        for event in later.iter().filter(|_| !own) {
            // egui moves between the fields before a pass starts, so it has not seen this one.
            if let Event::Key { key: egui::Key::Tab, modifiers, .. } = event {
                let way = if modifiers.shift { egui::FocusDirection::Previous } else { egui::FocusDirection::Next };
                ctx.memory_mut(|m| m.move_focus(way));
            }
        }
        let (events, held) = ctx.input_mut(|i| {
            i.events.extend(later);
            (std::mem::take(&mut i.events), i.modifiers)
        });
        let typed = events.iter().any(|e| matches!(e, Event::Key { pressed: true, .. } | Event::Text(_) | Event::Paste(_) | Event::Ime(_)));
        if typed {
            self.popups.close();
        }
        if typed || events.iter().any(|e| matches!(e, Event::PointerButton { .. })) {
            self.touched = Instant::now();
            // Someone went on, so nothing closes by itself any more. The answer to a question is part
            // of closing.
            if self.modal.is_none() {
                self.closing = None;
            }
        }
        let mut kept = Vec::with_capacity(events.len());
        let mut drop_text = false;
        // What the key of the text that comes next types on a US keyboard.
        let mut place = None;
        for event in events {
            if self.modal.is_some() {
                kept.push(event);
                continue;
            }
            let text = self.in_text();
            let chord = keys::chord(&event, &held);
            match event {
                Event::Key { key, .. } if let Some(chord) = chord => {
                    // Only these keys bring a text of their own, which a command takes away.
                    let writes = matches!(chord.key, Key::Char(_) | Key::Space);
                    if text {
                        // A menu over the text closes.
                        if key == egui::Key::Escape && egui::Popup::is_any_open(ctx) {
                            kept.push(event);
                            continue;
                        }
                        if key == egui::Key::Escape && (self.tabs.cancel_drag() || self.editors.values_mut().any(Editor::cancel_drag)) {
                            continue;
                        }
                        if self.goes_to_controls(ctx, &chord) {
                            continue;
                        }
                        drop_text = self.session.press(chord) != Handled::No && writes;
                    } else if self.settings.press(ctx, &self.session, chord)
                        || self.is_shortcut(&chord) && self.session.press_in_field(chord) != Handled::No
                    {
                        drop_text = writes;
                    } else {
                        if self.in_side_bar() && chord.key == Key::Escape {
                            self.focus_text(ctx);
                        }
                        drop_text = false;
                        kept.push(event);
                    }
                }
                Event::Text(_) if std::mem::take(&mut drop_text) => {}
                Event::Text(t) if text => self.session.type_on(&t, place.take()),
                Event::Copy | Event::Cut if text && let Some(chord) = chord => {
                    self.session.press(chord);
                }
                Event::Paste(t) if text => {
                    // Like any other key: it may be the second of two, or the user's own for something
                    // else. A paste takes the text that came with it.
                    self.session.arrived = Some(t).filter(|t| !t.is_empty());
                    self.session.press(keys::paste());
                    self.session.arrived = None;
                }
                Event::Ime(ime) if text => match ime {
                    ImeEvent::Preedit { text, .. } => self.preedit = text,
                    ImeEvent::Commit(t) => {
                        self.preedit.clear();
                        self.session.type_text(&t);
                    }
                    _ => {}
                },
                // Vim has a meaning for this key, whatever there is to paste.
                Event::PasteImage(_) if text && self.session.vim().is_some() => _ = self.session.press(keys::paste()),
                Event::Key { physical_key, pressed, modifiers, .. } if text => {
                    if pressed {
                        (place, drop_text) = (physical_key.and_then(|key| keys::on_us_keyboard(key, modifiers.shift)), false);
                    }
                }
                other => kept.push(other),
            }
        }
        ctx.input_mut(|i| i.events = kept);
        if !self.in_text() {
            self.preedit.clear();
            self.session.vim_drops_command();
        }
        self.settle(ctx);
    }

    /// How much of the caret shows now, and wakes up for when that changes.
    fn blink(&self, ctx: &egui::Context, focused: bool) -> f32 {
        let t = self.touched.elapsed().as_secs_f64();
        // After a while without a key nobody looks at it, and the computer may rest.
        let style = self.session.settings().caret_motion;
        if !focused || style == CaretMotion::Steady || t > 20.0 {
            return 1.0;
        }
        let (shows, wait) = settings::looks::caret_shows(style, t);
        ctx.request_repaint_after(Duration::from_secs_f64(wait.max(0.004)));
        shows
    }

    // ---- Drawing ----

    /// Draws the whole window into `ui`.
    pub fn show(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        self.settle(&ctx);
        ui.reset_style();
        self.keyboard(&ctx);
        self.dropped(&ctx);
        self.zoom(&ctx);
        let window = ui.max_rect();
        let set = self.session.settings().clone();
        let mut acts = Vec::new();
        let theme = std::mem::replace(&mut self.theme, Theme::new(&notebrace_config::scheme::builtin()[0]));
        ui.painter().rect_filled(window, 0, c(theme.scheme.background));
        let active_window = ctx.input(|i| i.focused);
        match (std::mem::replace(&mut self.in_front, active_window), active_window) {
            (true, false) => {
                self.session.vim_drops_command();
                self.session.left();
            }
            (false, true) => self.session.came_back(),
            _ => {}
        }
        // Ctrl+Tab goes back through the tabs in the order of use for as long as Ctrl is down.
        if !ctx.input(|i| i.modifiers.ctrl) {
            self.session.end_walk();
        }
        // A question takes the keys, whatever had them, and Tab with them: egui would go to the next
        // button behind the question.
        if self.modal.as_ref().is_some_and(|m| !m.has_field()) {
            hold(&ctx, question_id());
        }
        let open = self.session.settings_window.is_some();
        let free = self.modal.is_none() && self.session.palette.is_none() && !open;
        let caret = self.blink(&ctx, active_window && (open || self.in_text()));
        let mut area = window;
        let calm = self.session.focus_mode;

        if self.in_window_menu && set.menu_bar && !calm {
            let bar = Rect::from_min_size(area.min, vec2(area.width(), MENU_BAR));
            area.min.y = bar.bottom();
            ui.painter().rect_filled(bar, 0, c(theme.chrome.tab_bar));
            let list = menu::bar(&self.session, false);
            let mut inside = ui.new_child(egui::UiBuilder::new().max_rect(bar.shrink2(vec2(4.0, 2.0))));
            menus::bar(&mut inside, &self.session, &list, &theme, &mut acts);
        }
        let preedit = std::mem::take(&mut self.preedit);
        let mut cx = Cx { theme: &theme, focused: false, dimmed: false, caret, preedit: &preedit, acts: &mut acts };
        let on_line = self.session.vim().is_some_and(|vim| vim.command_line().is_some());
        if set.status_bar && !calm || on_line {
            let bar = Rect::from_min_max(pos2(area.left(), area.bottom() - STATUS), area.max);
            area.max.y = bar.top();
            if on_line {
                vim::line(ui, &self.session, bar, &cx);
            } else {
                self.status.show(ui, &self.session, bar, &mut cx);
            }
        }
        let high = self.panel.needs(&self.session, area.size());
        let panel = Rect::from_min_max(pos2(area.left(), area.bottom() - high), area.max);
        area.max.y = panel.top();

        let mut inset = if area.top() <= window.top() + 0.5 { self.title_inset } else { 0.0 };
        if set.side_bar && !calm {
            let width = self.side_width.unwrap_or(set.side_bar_width as f32).clamp(120.0, (area.width() - 200.0).max(120.0));
            let bar = Rect::from_min_size(area.min, vec2(width, area.height()));
            let top = if inset > 0.0 { TAB_STRIP } else { 0.0 };
            let focused = self.focus == Focus::Side && free;
            self.side.show(ui, &mut self.session, bar, top, focused, &mut cx);
            if ui.input(|i| i.pointer.primary_pressed()) && free && ui.rect_contains_pointer(bar.shrink(4.0)) {
                self.focus = Focus::Side;
                self.session.panel_focused = false;
            }
            let grip = ui.interact(
                Rect::from_min_max(pos2(bar.right() - 3.0, bar.top()), pos2(bar.right() + 3.0, bar.bottom())),
                Id::unique("side bar width"),
                Sense::drag(),
            );
            if grip.hovered() || grip.dragged() {
                ui.set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
            }
            if grip.dragged()
                && let Some(q) = ui.input(|i| i.pointer.latest_pos())
            {
                self.side_width = Some((q.x - bar.left()).clamp(120.0, 600.0).round());
            } else if grip.drag_stopped()
                && let Some(width) = self.side_width
            {
                cx.acts.push(editor::run("settings.set", json!({"name": "side_bar_width", "value": width as u32})));
            }
            area.min.x = bar.right();
            inset = 0.0;
        }
        self.groups(ui, area, inset, &set, &mut cx, active_window && free);
        if high > 0.0 {
            cx.focused = active_window && free && self.session.output_focused;
            cx.dimmed = false;
            self.panel.show(ui, &mut self.session, panel, &mut cx);
            if self.session.output_focused {
                self.session.panel_focused = false;
            }
        }
        // What opens beside the text.
        if let Some(view) = self.session.active_view().filter(|v| !self.session.shows_bytes(*v)) {
            let (at, under, cell) = self.editors.get(&view).map_or((None, None, 8.0), |e| (e.caret, e.under, e.cell.x));
            self.popups.completion(ui, &mut self.session, at, cell, window, &mut cx);
            if !free {
                self.popups.close();
            }
            self.popups.definitions(ui, &mut self.session, view, under.filter(|_| free), window, &mut cx);
            if let Some(text) = self.editors.get(&view).map(Editor::text_area) {
                self.popups.offer(ui, &mut self.session, view, text, &mut cx);
            }
        }
        self.tabs.finish(ui, cx.acts);
        self.settings.show(ui, &mut self.session, window, &mut cx);
        self.overlay.show(ui, &mut self.session, window, &theme);
        if let Some(mut modal) = self.modal.take() {
            if !modal.show(ui, &mut self.session, window, &theme, &mut acts, &mut self.closing) {
                self.modal = Some(modal);
            } else if modal.given_up {
                self.closing = None;
                if modal.is_closing() {
                    // Whatever else was about to close stays too.
                    self.questions.retain(|q| !q.is_closing());
                }
            }
        }
        if ctx.input(|i| !i.raw.hovered_files.is_empty()) {
            let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, Id::unique("drop")));
            p.rect(
                window.shrink(6.0),
                10,
                c(theme.chrome.accent.with_opacity(0.10)),
                Stroke::new(2.0, c(theme.chrome.accent)),
                egui::StrokeKind::Inside,
            );
            draw::label(&p, window.center(), Align2::CENTER_CENTER, "Drop to open", strong_font(18.0), c(theme.chrome.text));
        }
        self.preedit = preedit;
        self.theme = theme;
        self.act(&ctx, acts);
        self.settle(&ctx);
        self.hold_focus(&ctx);
        self.selected.look(&ctx, &self.session);
        let views = &self.session.views;
        self.editors.retain(|id, _| views.contains_key(id));
        self.bytes.retain(|id, _| views.contains_key(id));
    }

    fn act(&mut self, ctx: &egui::Context, acts: Vec<Act>) {
        for act in acts {
            match act {
                Act::Run(command, args) => {
                    if command == "fold.toggleLine" || command.starts_with("diff.") {
                        self.popups.close();
                    }
                    self.session.run_shown(&command, &args);
                }
                Act::Focus(view) => {
                    if self.session.palette.is_some() {
                        self.session.palette_cancel();
                    }
                    self.focus_text(ctx);
                    if Some(view) == self.session.output {
                        self.session.output_focused = true;
                    } else if self.session.active_view() != Some(view) {
                        self.session.activate(view);
                    }
                }
                Act::FocusText => self.focus_text(ctx),
                Act::FocusBack => self.focus_back(ctx),
                Act::Ask(ask) => self.questions.push_back(Modal::new(ask)),
            }
            ctx.request_repaint();
        }
    }

    /// Keeps egui's keyboard focus on the part that has the keyboard here.
    fn hold_focus(&mut self, ctx: &egui::Context) {
        let open = self.session.settings_window.is_some();
        if self.modal.is_none() && self.session.palette.is_none() && !open {
            self.field = ctx.memory(|m| m.focused()).filter(|_| panel::has_keyboard(ctx));
        }
        if self.modal.is_some()
            || self.session.palette.is_some()
            || open
            || self.panel.focus
            || (self.session.panel_focused && panel::has_keyboard(ctx))
        {
            return;
        }
        let open = || egui::Popup::is_any_open(ctx);
        if self.focus == Focus::Text && self.in_controls && (open() || self.front_bytes().is_some_and(|b| b.has_keyboard(ctx))) {
            return;
        }
        self.in_controls = false;
        let id = match self.focus {
            Focus::Side => side_id(),
            Focus::Text => self.session.active_view().map_or_else(side_id, editor::keyboard_id),
        };
        hold(ctx, id);
    }

    fn groups(&mut self, ui: &mut egui::Ui, area: Rect, inset: f32, set: &notebrace_config::Settings, cx: &mut Cx<'_>, active: bool) {
        let layout = self.session.layout.clone();
        let calm = self.session.focus_mode;
        let at = |x: f32, y: f32| pos2((area.left() + x * area.width()).round(), (area.top() + y * area.height()).round());
        let grid = |list: &[f32], i: usize| list.get(i).copied().unwrap_or(1.0);
        let many = self.session.groups.len() > 1;
        self.tabs.begin(&self.session);
        for index in 0..self.session.groups.len() {
            let Some([x0, y0, x1, y1]) = layout.cells.get(index).copied() else { continue };
            let mut rect =
                Rect::from_min_max(at(grid(&layout.columns, x0), grid(&layout.rows, y0)), at(grid(&layout.columns, x1), grid(&layout.rows, y1)));
            let own_inset = if x0 == 0 && y0 == 0 { inset } else { 0.0 };
            if set.tab_bar && !calm {
                let strip = Rect::from_min_size(rect.min, vec2(rect.width(), TAB_STRIP));
                rect.min.y = strip.bottom();
                self.tabs.show(ui, &self.session, index, strip, own_inset, cx);
            } else if own_inset > 0.0 || (inset > 0.0 && y0 == 0) {
                let strip = Rect::from_min_size(rect.min, vec2(rect.width(), 28.0));
                rect.min.y = strip.bottom();
                ui.painter().rect_filled(strip, 0, c(cx.theme.chrome.tab_bar));
                draw::label(ui.painter(), strip.center(), Align2::CENTER_CENTER, &self.session.title(), ui_font(12.5), c(cx.theme.chrome.text_soft));
                let b = ui.interact(strip, Id::unique(("title", index)), Sense::click_and_drag());
                draw::title_strip(ui, &b);
            }
            if calm {
                let width = rect.width().min(1000.0);
                rect = Rect::from_center_size(rect.center(), vec2(width, rect.height()));
            }
            self.tabs.over_body(ui, index, &self.session, rect, cx);
            let shown = self
                .session
                .groups
                .get(index)
                .map(|g| if g.shown.is_empty() { g.active.into_iter().collect() } else { g.shown.clone() })
                .unwrap_or_default();
            if shown.is_empty() {
                self.empty(ui, rect, index, cx);
                continue;
            }
            let each = rect.width() / shown.len() as f32;
            let current = self.session.active_view();
            for (i, id) in shown.iter().enumerate() {
                let r = Rect::from_min_max(
                    pos2((rect.left() + each * i as f32).round(), rect.top()),
                    pos2((rect.left() + each * (i + 1) as f32).round(), rect.bottom()),
                );
                let here = current == Some(*id);
                let in_text = self.focus == Focus::Text && !self.in_controls && !self.session.panel_focused && !self.session.output_focused;
                cx.focused = here && active && in_text;
                cx.dimmed = set.dim_other_groups && (many || shown.len() > 1) && !here && !self.session.output_focused;
                if self.session.shows_bytes(*id) {
                    self.bytes.entry(*id).or_default().show(ui, &mut self.session, *id, r, cx);
                } else {
                    self.editors.entry(*id).or_default().show(ui, &mut self.session, *id, r, cx);
                }
                if i > 0 {
                    ui.painter().vline(r.left(), r.y_range(), Stroke::new(1.0, c(cx.theme.chrome.border)));
                }
            }
        }
        self.dividers(ui, area, layout, cx);
        if self.session.asks_for_keys() {
            which_keys(ui, area, cx);
        }
    }

    /// The lines between groups, which can be dragged.
    fn dividers(&mut self, ui: &egui::Ui, area: Rect, mut layout: Layout, cx: &Cx<'_>) {
        let mut changed = false;
        for across in [true, false] {
            let list = if across { &layout.columns } else { &layout.rows };
            let n = list.len();
            for i in 1..n.saturating_sub(1) {
                let Some(part) = (if across { &layout.columns } else { &layout.rows }).get(i).copied() else { continue };
                let (from, size) = if across { (area.left(), area.width()) } else { (area.top(), area.height()) };
                let place = (from + part * size).round();
                let end = |k: usize| {
                    let part = (if across { &layout.rows } else { &layout.columns }).get(k).copied().unwrap_or(1.0);
                    (if across { area.top() + part * area.height() } else { area.left() + part * area.width() }).round()
                };
                let runs: Vec<(f32, f32)> = layout.runs(across, i).into_iter().map(|(start, stop)| (end(start), end(stop))).collect();
                let mut b: Option<egui::Response> = None;
                for (run, (start, stop)) in runs.into_iter().enumerate() {
                    let stroke = Stroke::new(1.0, c(cx.theme.chrome.border));
                    let line = if across {
                        ui.painter().vline(place, start..=stop, stroke);
                        Rect::from_min_max(pos2(place - 3.0, start), pos2(place + 3.0, stop))
                    } else {
                        ui.painter().hline(start..=stop, place, stroke);
                        Rect::from_min_max(pos2(start, place - 3.0), pos2(stop, place + 3.0))
                    };
                    let this = ui.interact(line, Id::unique(("divider", across, i, run)), Sense::click_and_drag());
                    b = Some(match b {
                        Some(b) => b | this,
                        None => this,
                    });
                }
                let Some(b) = b else { continue };
                if b.hovered() || b.dragged() {
                    ui.set_cursor_icon(if across { egui::CursorIcon::ResizeHorizontal } else { egui::CursorIcon::ResizeVertical });
                }
                let list = if across { &mut layout.columns } else { &mut layout.rows };
                if b.double_clicked() {
                    *list = (0..n).map(|k| k as f32 / (n - 1) as f32).collect();
                    changed = true;
                } else if b.dragged()
                    && let Some(q) = ui.input(|i| i.pointer.latest_pos())
                {
                    let part = if across { (q.x - area.left()) / area.width() } else { (q.y - area.top()) / area.height() };
                    let low = list.get(i - 1).copied().unwrap_or(0.0) + 0.06;
                    let high = list.get(i + 1).copied().unwrap_or(1.0) - 0.06;
                    if let Some(place) = list.get_mut(i).filter(|_| low < high) {
                        *place = part.clamp(low, high);
                        changed = true;
                    }
                }
            }
        }
        if changed {
            self.session.layout = layout;
            self.session.changes += 1;
            ui.ctx().request_repaint();
        }
    }

    /// A group without tabs: the keys to start with.
    fn empty(&mut self, ui: &egui::Ui, rect: Rect, index: usize, cx: &mut Cx<'_>) {
        let h = &cx.theme.chrome;
        let p = ui.painter_at(rect);
        let b = ui.interact(rect, Id::unique(("empty group", index)), Sense::click());
        if b.double_clicked() {
            cx.acts.push(editor::run("pane.focus", json!({"index": index})));
            cx.acts.push(editor::run("file.new", json!({})));
        } else if b.clicked() {
            cx.acts.push(editor::run("pane.focus", json!({"index": index})));
            cx.acts.push(Act::FocusText);
        }
        if rect.height() < 260.0 || rect.width() < 320.0 {
            return;
        }
        let list = [
            ("New file", "file.new", json!({})),
            ("Open a file", "file.open", json!({})),
            ("Open a folder", "file.openFolder", json!({})),
            ("Open a file by name", "go.byName", json!({})),
            ("Run a command", "tools.commands", json!({})),
        ];
        let mid = rect.center();
        for (i, (text, command, args)) in list.into_iter().enumerate() {
            let y = mid.y - 70.0 + i as f32 * 30.0;
            let r = Rect::from_center_size(pos2(mid.x, y), vec2(300.0, 28.0));
            let b = ui.interact(r, Id::unique(("start", index, i)), Sense::click());
            if b.hovered() {
                p.rect_filled(r, 6, c(h.side_bar_hover));
                ui.set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            draw::label(&p, pos2(r.left() + 14.0, y), Align2::LEFT_CENTER, text, ui_font(14.0), c(h.text_soft));
            let keys = self.session.prefs.shortcut(command, &args).unwrap_or_default();
            draw::label(&p, pos2(r.right() - 14.0, y), Align2::RIGHT_CENTER, &keys, ui_font(13.0), c(h.text_faint));
            b.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, text));
            if b.clicked() {
                cx.acts.push(editor::run("pane.focus", json!({"index": index})));
                cx.acts.push(editor::run(command, args));
            }
        }
    }

    fn dropped(&mut self, ctx: &egui::Context) {
        let files = ctx.input_mut(|i| std::mem::take(&mut i.raw.dropped_files));
        for file in files {
            self.session.run_shown("file.open", &json!({"path": file.path(), "add": true}));
        }
    }

    fn zoom(&mut self, ctx: &egui::Context) {
        self.pinch *= ctx.input(egui::InputState::zoom_delta);
        for (reached, command) in [(self.pinch > 1.08, "view.fontLarger"), (self.pinch < 0.93, "view.fontSmaller")] {
            if reached {
                self.pinch = 1.0;
                self.session.run_shown(command, &json!({}));
            }
        }
    }
}

/// One line at the bottom of a window that was never used before: whose keys would one like to have?
fn which_keys(ui: &egui::Ui, area: Rect, cx: &mut Cx<'_>) {
    const GAP: f32 = 18.0;
    let h = &cx.theme.chrome;
    let p = ui.painter_at(area);
    let write = |text: &str, color| draw::line(&p, text, ui_font(13.0), c(color), area.width());
    let asks = write("Keys you know from another editor?", h.text_faint);
    let others = KeyScheme::ALL.iter().filter(|k| **k != KeyScheme::NoteBrace).map(|k| (k, write(k.title(), h.text_soft)));
    let others: Vec<_> = others.collect();
    let wide: f32 = others.iter().map(|(_, name)| name.size().x + GAP).sum();
    let (middle, mut y) = (area.center().x, area.bottom() - 34.0);
    let mut x = middle - (asks.size().x + wide) / 2.0;
    if x < area.left() + 12.0 {
        // Two lines, where one is too long.
        draw::put(&p, middle - asks.size().x / 2.0, y - 11.0, asks);
        (x, y) = (middle - (wide - GAP) / 2.0, y + 11.0);
    } else {
        x = draw::put(&p, x, y, asks).right() + GAP / 2.0;
    }
    for (i, (scheme, name)) in others.into_iter().enumerate() {
        if i > 0 {
            p.circle_filled(pos2(x - GAP / 2.0, y), 1.2, c(h.text_faint));
        }
        let place = draw::put(&p, x, y, name);
        let b = ui.interact(place.expand(5.0), Id::unique(("keys of", scheme)), Sense::click());
        if b.hovered() {
            p.hline(place.x_range(), place.bottom(), Stroke::new(1.0, c(h.text_soft)));
            ui.set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        b.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Link, true, format!("Keys as in {}", scheme.title())));
        if b.clicked() {
            cx.acts.push(editor::run("settings.keyScheme", json!({"scheme": scheme.word()})));
            cx.acts.push(Act::FocusText);
        }
        x = place.right() + GAP;
    }
}

fn modal_of(request: Request) -> Result<Modal, Request> {
    Modal::from_request(request.clone()).ok_or(request)
}
