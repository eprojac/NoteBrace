//! The fonts of this computer, found in the background.

use std::sync::mpsc::{Receiver, TryRecvError, channel};

use fontique::{Collection, CollectionOptions};
use skrifa::raw::{FontRef, TableProvider as _};

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct Font {
    /// Every letter is as wide as the others, as code wants it.
    pub even: bool,
    pub name: String,
}

#[derive(Default)]
pub struct Fonts {
    coming: Option<Receiver<Vec<Font>>>,
    list: Vec<Font>,
    asked: bool,
    /// The list was clicked before the fonts were known. It opens once they are.
    pub clicked: bool,
}

impl Fonts {
    /// The fonts, or `None` while they are looked for. They come a moment after they were asked for the
    /// first time, and do not change after that.
    pub fn get(&mut self, ctx: &egui::Context) -> Option<&[Font]> {
        if !std::mem::replace(&mut self.asked, true) {
            let (send, coming) = channel();
            self.coming = Some(coming);
            let ctx = ctx.clone();
            let _ = std::thread::Builder::new().name("fonts".into()).spawn(move || {
                let _ = send.send(installed());
                ctx.request_repaint();
            });
        }
        if let Some(coming) = &self.coming {
            match coming.try_recv() {
                Err(TryRecvError::Empty) => return None,
                // A search that could not start or end found nothing.
                found => (self.list, self.coming) = (found.unwrap_or_default(), None),
            }
        }
        Some(&self.list)
    }
}

/// Every family, by name, without the ones a system hides from its users.
fn installed() -> Vec<Font> {
    let mut all = Collection::new(CollectionOptions { shared: false, system_fonts: true });
    let names: Vec<String> = all.family_names().filter(|n| !n.starts_with('.')).map(str::to_owned).collect();
    let mut list: Vec<Font> = names
        .into_iter()
        .filter_map(|name| {
            let font = all.family_by_name(&name)?.default_font()?.clone();
            let data = font.load(None)?;
            let even = FontRef::from_index(data.as_ref(), font.index()).ok()?.post().ok()?.is_fixed_pitch() != 0;
            Some(Font { even, name })
        })
        .collect();
    list.sort_by_key(|f| f.name.to_lowercase());
    list.dedup();
    list
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs on computers without any fonts as well, so it only checks what it finds.
    #[test]
    fn installed_fonts_are_listed_once_by_name() {
        let fonts = installed();
        assert!(fonts.is_sorted_by_key(|f| f.name.to_lowercase()));
        assert!(fonts.iter().all(|f| !f.name.is_empty() && !f.name.starts_with('.')));
        if let Some(menlo) = fonts.iter().find(|f| f.name == "Menlo") {
            assert!(menlo.even && fonts.iter().any(|f| !f.even));
        }
    }
}
