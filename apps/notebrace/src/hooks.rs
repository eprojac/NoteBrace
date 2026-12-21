//! What eframe tells about every native window: the handles that dialogs attach to, and the way in
//! for typing that comes from a script.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};

use eframe::{ViewportHooks, ViewportWindowKey};
use egui::{Event, RawInput, ViewportId};
use winit::window::Window;

#[derive(Default)]
pub struct Hooks {
    windows: Mutex<HashMap<ViewportId, (ViewportWindowKey, Weak<Window>)>>,
    typed: Mutex<HashMap<ViewportId, Vec<Event>>>,
}

/// A panic elsewhere must not take the windows away: what a lock guards here is always whole.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Hooks {
    /// The native window of `viewport`. Keep it only for the call that needs it.
    pub fn window(&self, viewport: ViewportId) -> Option<Arc<Window>> {
        lock(&self.windows).get(&viewport)?.1.upgrade()
    }

    /// Hands `events` to `viewport` with its next input, as if they came from the keyboard.
    pub fn type_into(&self, viewport: ViewportId, events: Vec<Event>) {
        lock(&self.typed).entry(viewport).or_default().extend(events);
    }
}

impl ViewportHooks for Hooks {
    fn window_attached(&self, key: ViewportWindowKey, window: Weak<Window>) {
        lock(&self.windows).insert(key.viewport_id(), (key, window));
    }

    fn window_detached(&self, key: ViewportWindowKey) {
        // Not by the viewport: that may have another window by now.
        lock(&self.windows).retain(|_, (attached, _)| *attached != key);
    }

    fn raw_input(&self, _ctx: &egui::Context, input: &mut RawInput) {
        if let Some(events) = lock(&self.typed).remove(&input.viewport_id) {
            input.events.extend(events);
        }
    }
}
