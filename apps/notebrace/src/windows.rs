//! The windows of the app. There is always one: the last one ends the app instead of being closed.

use egui::ViewportId;

use crate::window::Window;

/// Where a window that is not the first one is drawn.
pub fn beside(key: u64) -> ViewportId {
    ViewportId::from_hash_of(("window", key))
}

pub struct Windows {
    /// Drawn in the window eframe made.
    first: Window,
    /// Drawn in windows beside it.
    beside: Vec<Window>,
    /// The key of the newest one. No key is given out twice.
    newest: u64,
}

impl Windows {
    /// `make` gets the key of the window, here and in [`Windows::add`].
    pub fn new(make: impl FnOnce(u64) -> Window) -> Windows {
        Windows { first: make(1), beside: Vec::new(), newest: 1 }
    }

    pub fn add(&mut self, make: impl FnOnce(u64) -> Window) -> u64 {
        self.newest += 1;
        self.beside.push(make(self.newest));
        self.newest
    }

    pub fn first(&self) -> &Window {
        &self.first
    }

    pub fn first_mut(&mut self) -> &mut Window {
        &mut self.first
    }

    pub fn beside(&self) -> &[Window] {
        &self.beside
    }

    pub fn iter(&self) -> impl Iterator<Item = &Window> {
        std::iter::once(&self.first).chain(&self.beside)
    }

    pub fn iter_mut(&mut self) -> impl Iterator<Item = &mut Window> {
        std::iter::once(&mut self.first).chain(&mut self.beside)
    }

    pub fn get_mut(&mut self, key: u64) -> Option<&mut Window> {
        self.iter_mut().find(|w| w.key == key)
    }

    /// The window `key`, or the first one when it is gone.
    pub fn or_first(&mut self, key: u64) -> &mut Window {
        self.beside.iter_mut().find(|w| w.key == key).unwrap_or(&mut self.first)
    }

    /// Where the window `key` is drawn.
    pub fn viewport(&self, key: u64) -> ViewportId {
        if key == self.first.key { ViewportId::ROOT } else { beside(key) }
    }

    /// Takes a window out, and says which one comes to the front in its place. `None` when it is the
    /// last one, or none of these.
    pub fn remove(&mut self, key: u64) -> Option<(Window, u64)> {
        if key == self.first.key {
            let next = (!self.beside.is_empty()).then(|| self.beside.remove(0))?;
            let neighbour = next.key;
            return Some((std::mem::replace(&mut self.first, next), neighbour));
        }
        let at = self.beside.iter().position(|w| w.key == key)?;
        let gone = self.beside.remove(at);
        let neighbour = at.checked_sub(1).and_then(|before| self.beside.get(before)).unwrap_or(&self.first);
        Some((gone, neighbour.key))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use notebrace_engine::Session;

    fn window(key: u64) -> Window {
        Window::new(key, format!("window-{key}"), Session::new(std::sync::Arc::new(|| {})), None)
    }

    fn three() -> Windows {
        let mut all = Windows::new(window);
        assert_eq!((all.add(window), all.add(window)), (2, 3));
        all
    }

    fn keys(all: &Windows) -> Vec<u64> {
        all.iter().map(|w| w.key).collect()
    }

    #[test]
    fn the_window_before_the_closed_one_comes_to_the_front() {
        for (closed, left, front) in [(1, [2, 3], 2), (2, [1, 3], 1), (3, [1, 2], 2)] {
            let mut all = three();
            let (gone, next) = all.remove(closed).unwrap();
            assert_eq!((gone.key, keys(&all), next), (closed, left.to_vec(), front));
        }
    }

    #[test]
    fn the_last_window_and_a_stranger_are_not_taken_out() {
        let mut all = three();
        assert!(all.remove(7).is_none());
        all.remove(1);
        all.remove(3);
        assert!(all.remove(2).is_none());
        assert_eq!(keys(&all), [2]);
        assert_eq!(all.add(window), 4, "a key is not used again");
    }

    #[test]
    fn the_second_window_moves_into_the_native_window_of_the_first() {
        let mut all = three();
        let own = all.viewport(2);
        assert!(all.viewport(1) == ViewportId::ROOT && own != ViewportId::ROOT);
        all.remove(1);
        assert_eq!((all.viewport(2), all.or_first(1).key, all.or_first(3).key), (ViewportId::ROOT, 2, 3));
    }
}
