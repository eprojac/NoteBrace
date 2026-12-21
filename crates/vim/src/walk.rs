//! Going over a text by words.

use crate::text::{BLANK, Pos, Step, Text};

/// A place that moves through a text.
pub struct Walk<'a> {
    text: &'a Text,
    pub at: Pos,
    /// Only white space separates words.
    pub big: bool,
}

impl<'a> Walk<'a> {
    pub fn new(text: &'a Text, at: Pos, big: bool) -> Self {
        Self { text, at, big }
    }

    pub fn class(&self) -> u8 {
        self.text.class(self.at, self.big)
    }

    pub fn next(&mut self) -> Step {
        self.text.next(&mut self.at)
    }

    pub fn prev(&mut self) -> Step {
        self.text.prev(&mut self.at)
    }

    fn on_empty_line(&self) -> bool {
        self.at.col == 0 && self.text.is_empty(self.at.line)
    }

    /// Goes on while the class is `class`. False at the edge of the text.
    fn skip(&mut self, class: u8, forward: bool) -> bool {
        while self.class() == class {
            if (if forward { self.next() } else { self.prev() }) == Step::Over {
                return false;
            }
        }
        true
    }

    /// `w`. With `in_line` the last word ends with its line. False when there is no further word.
    pub fn word(&mut self, count: usize, in_line: bool) -> bool {
        for left in (0..count).rev() {
            let class = self.class();
            let on_last = self.at.line == self.text.last();
            let stop = in_line && left == 0;
            let step = self.next();
            if step == Step::Over || (step != Step::Char && on_last) {
                return false;
            }
            if step != Step::Char && stop {
                return true;
            }
            while class != BLANK && self.class() == class {
                let step = self.next();
                if step == Step::Over || (step != Step::Char && stop) {
                    return true;
                }
            }
            while self.class() == BLANK && !self.on_empty_line() {
                let step = self.next();
                if step == Step::Over || (step != Step::Char && (on_last || stop)) {
                    return true;
                }
            }
        }
        true
    }

    /// `b`. With `stop` the start of the word is far enough when the cursor was not in it.
    pub fn word_back(&mut self, count: usize, mut stop: bool) -> bool {
        for _ in 0..count {
            let class = self.class();
            if self.prev() == Step::Over {
                return false;
            }
            if !stop || class == self.class() || class == BLANK {
                while self.class() == BLANK && !self.on_empty_line() {
                    if self.prev() == Step::Over {
                        return true;
                    }
                }
                if self.class() == BLANK {
                    stop = false;
                    continue;
                }
                if !self.skip(self.class(), false) {
                    return true;
                }
            }
            self.next();
            stop = false;
        }
        true
    }

    /// `e`. With `stop` the end of the word under the cursor is far enough, and with `empty` an empty line.
    pub fn word_end(&mut self, count: usize, mut stop: bool, empty: bool) -> bool {
        for _ in 0..count {
            let class = self.class();
            if self.next() == Step::Over {
                return false;
            }
            // A word ends before the end of its line, where no word is, so going over one never reaches the
            // end of the text.
            if self.class() == class && class != BLANK {
                self.skip(class, true);
            } else if !stop || class == BLANK {
                while self.class() == BLANK && !(empty && self.on_empty_line()) {
                    if self.next() == Step::Over {
                        return false;
                    }
                }
                if self.class() == BLANK {
                    stop = false;
                    continue;
                }
                self.skip(self.class(), true);
            }
            self.prev();
            stop = false;
        }
        true
    }

    /// Back to the end of the word before, or to the start of the line.
    pub fn word_end_back(&mut self) -> bool {
        let class = self.class();
        let mut step = self.prev();
        if step == Step::Over {
            return false;
        }
        while step == Step::Char && class != BLANK && self.class() == class {
            step = self.prev();
        }
        while step == Step::Char && self.class() == BLANK && !self.on_empty_line() {
            step = self.prev();
        }
        true
    }

    /// The first character of the same class in this line.
    pub fn onto_line_start(&mut self) {
        let class = self.class();
        while self.at.col > 0 {
            let here = self.at;
            self.prev();
            if self.class() != class {
                self.at = here;
                break;
            }
        }
    }
}
