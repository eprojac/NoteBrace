//! Quick clicks on one spot: two take a word, three a line.

use egui::{Pos2, Ui};

/// How many seconds may lie between two of them.
const QUICK: f64 = 0.45;
/// How far the pointer may wander between them.
const NEAR: f32 = 5.0;

#[derive(Default)]
pub struct Clicks(Option<(f64, Pos2, u32)>);

impl Clicks {
    /// Takes a press at `pos` and tells which of three quick ones it is.
    pub fn press(&mut self, ui: &Ui, pos: Pos2) -> u32 {
        let now = ui.input(|i| i.time);
        let before = self.0.filter(|(at, was, _)| now - at < QUICK && was.distance(pos) < NEAR);
        let count = before.map_or(1, |(.., n)| n % 3 + 1);
        self.0 = Some((now, pos, count));
        count
    }
}
