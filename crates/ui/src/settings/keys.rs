//! The key schemes on cards, each with a few of its keys.

use std::collections::HashMap;

use egui::{Painter, Rect, Ui, vec2};
use notebrace_config::Platform;
use notebrace_config::keys::{KeyScheme, Keymap, defaults};
use notebrace_config::pages::Row;
use notebrace_engine::Session;
use serde_json::{Value, json};

use super::SettingsUi;
use super::controls::At;
use crate::draw;
use crate::theme::{Theme, c, ui_font};

/// What people know the keys of, and the command they run. Together they tell one scheme from the other.
const SHOWN: [(&str, &str); 5] = [
    ("Run a command", "tools.commands"),
    ("Go to a symbol", "go.symbol"),
    ("Duplicate", "lines.duplicate"),
    ("Select more", "select.expand"),
    ("Side bar", "view.sideBar"),
];
/// The same for Vim, whose own keys are not in the key files.
const VIM: [(&str, &str); 5] = [("Type", "i"), ("Stop typing", "Esc"), ("Delete a word", "d w"), ("Change a word", "c i w"), ("Save", ": w")];

/// An action, and its keys: one step after the other, each with the caps that are down in it.
type Line = (&'static str, Vec<Vec<String>>);

/// The lines of the cards that were drawn before.
#[derive(Default)]
pub struct Cards(HashMap<(KeyScheme, Platform), Vec<Line>>);

impl Cards {
    fn of(&mut self, scheme: KeyScheme, platform: Platform) -> &[Line] {
        self.0.entry((scheme, platform)).or_insert_with(|| lines(scheme, platform))
    }
}

fn lines(scheme: KeyScheme, platform: Platform) -> Vec<Line> {
    if scheme == KeyScheme::Vim {
        return VIM.map(|(what, keys)| (what, keys.split(' ').map(|key| vec![key.to_owned()]).collect())).into();
    }
    let map = Keymap::new(vec![defaults(scheme, platform).to_vec()]);
    let line = |(what, command)| Some((what, map.shortcut(command, &Value::Null)?.keys.iter().map(|step| step.caps(platform)).collect()));
    SHOWN.into_iter().filter_map(line).collect()
}

/// Space between two cards, and around what is on them.
const GAP: f32 = 14.0;
const PAD: f32 = 12.0;
/// The height of a line.
const LINE: f32 = 24.0;
/// A card this wide has room for long keys.
const WIDE: f32 = 250.0;

/// Draws key caps that end at `right`. Returns where they begin.
fn caps(p: &Painter, t: &Theme, right: f32, y: f32, keys: &[Vec<String>]) -> f32 {
    let h = &t.chrome;
    let mut x = right;
    for step in keys.iter().rev() {
        for cap in step.iter().rev() {
            let text = draw::line(p, cap, ui_font(11.0), c(h.popup_text), f32::INFINITY);
            let width = (text.size().x + 9.0).max(18.0).round();
            let place = Rect::from_min_size(egui::pos2(x - width, y - 9.0), vec2(width, 18.0));
            p.rect_filled(place.translate(vec2(0.0, 1.0)), 4, c(h.popup_border));
            draw::frame(p, place, 4, c(h.button), c(h.popup_border));
            draw::put(p, place.center().x - text.size().x / 2.0, y, text);
            x -= width + 3.0;
        }
        x -= 5.0;
    }
    x
}

impl SettingsUi {
    pub(super) fn key_schemes(&mut self, ui: &mut Ui, s: &mut Session, at: At<'_>, row: &Row) {
        let room = ui.available_width();
        let width = if room < 2.0 * WIDE + GAP { room } else { ((room - GAP) / 2.0).floor() };
        let size = vec2(width, SHOWN.len() as f32 * LINE + PAD);
        let names: Vec<(&str, bool)> = KeyScheme::ALL.iter().map(|k| (k.title(), *k == self.mine.key_scheme)).collect();
        let (cards, platform) = (&mut self.keys, s.prefs.platform);
        let picked = Self::cards(ui, at, size, &names, |p, i, card| {
            let Some(scheme) = KeyScheme::ALL.get(i) else { return };
            p.rect_filled(card, 7, c(at.t.chrome.side_bar));
            for (line, (what, keys)) in cards.of(*scheme, platform).iter().enumerate() {
                let y = card.top() + PAD / 2.0 + (line as f32 + 0.5) * LINE;
                let room = caps(p, at.t, card.right() - PAD, y, keys) - card.left() - PAD;
                draw::put(p, card.left() + PAD, y, draw::line(p, what, ui_font(12.5), at.ink(), room));
            }
        });
        if let Some(scheme) = picked.and_then(|i| KeyScheme::ALL.get(i)) {
            self.change(s, row, json!(scheme.word()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_card_is_full_and_unlike_the_others() {
        for platform in [Platform::Mac, Platform::Windows, Platform::Linux] {
            let cards: Vec<Vec<Line>> = KeyScheme::ALL.iter().map(|k| lines(*k, platform)).collect();
            assert!(cards.iter().all(|card| card.len() == SHOWN.len()), "{platform:?}: {cards:?}");
            for (i, card) in cards.iter().enumerate() {
                assert!(!cards[i + 1..].contains(card), "{platform:?}: {card:?}");
            }
        }
    }
}
