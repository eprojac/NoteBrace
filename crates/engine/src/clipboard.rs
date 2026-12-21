//! The clipboard, which remembers the parts a copy from several selections was made of.

/// Copies remembered for Paste from History.
const HISTORY: usize = 20;

#[derive(Clone, PartialEq, Debug)]
pub struct Copied {
    pub text: String,
    /// One per selection, when there were several.
    pub parts: Vec<String>,
    /// Copied with nothing selected: whole lines, pasted above the caret's line.
    pub lines: bool,
    /// Its first line as lists show it while secrets are hidden. A value alone does not tell what it is.
    pub shown: String,
}

impl Copied {
    /// `text` from anywhere.
    pub fn new(text: String) -> Self {
        Self { shown: first_line(&text).trim().to_owned(), text, parts: Vec::new(), lines: false }
    }
}

/// The first line that is not blank.
pub(crate) fn first_line(text: &str) -> &str {
    text.lines().find(|l| !l.trim().is_empty()).unwrap_or_default()
}

#[derive(Default, Debug)]
pub struct Clipboard {
    history: Vec<Copied>,
}

impl Clipboard {
    pub fn push(&mut self, copied: Copied) {
        if copied.text.is_empty() {
            return;
        }
        self.history.retain(|c| c.text != copied.text);
        self.history.insert(0, copied);
        self.history.truncate(HISTORY);
    }

    /// What is known about `text` from the system clipboard: how it was copied when it came from
    /// here, else plain text, which joins the history.
    pub fn resolve(&mut self, text: &str) -> Copied {
        let text = text.replace("\r\n", "\n").replace('\r', "\n");
        match self.history.iter().find(|c| c.text == text) {
            Some(known) => known.clone(),
            None => {
                let copied = Copied::new(text);
                self.push(copied.clone());
                copied
            }
        }
    }

    pub fn latest(&self) -> Option<&Copied> {
        self.history.first()
    }

    pub fn history(&self) -> &[Copied] {
        &self.history
    }
}
