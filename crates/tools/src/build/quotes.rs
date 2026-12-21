//! Where in a shell line quotes are open.

/// The quotes a piece of a shell line stands in.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) enum Quote {
    #[default]
    None,
    Single,
    Double,
}

/// The line itself, or a command inside of it: quotes start afresh in `$(...)` and between backticks.
#[derive(Default)]
struct Level {
    quote: Quote,
    /// The sign that ends it, and parentheses that are still open before that.
    end: Option<char>,
    open: usize,
}

/// Reads a shell line from left to right.
pub(super) struct Reader {
    /// The line is for `cmd.exe` and not for a shell like `/bin/sh`.
    for_cmd: bool,
    line: Level,
    inner: Vec<Level>,
    escaped: bool,
    comment: bool,
    /// The last character. `None` behind a value and behind an escaped character.
    before: Option<char>,
}

impl Reader {
    pub fn new(for_cmd: bool) -> Reader {
        Reader { for_cmd, line: Level::default(), inner: Vec::new(), escaped: false, comment: false, before: Some('\n') }
    }

    /// The quotes open at this place, where a value is put in.
    pub fn value(&mut self) -> Quote {
        self.escaped = false;
        self.before = None;
        self.level().quote
    }

    pub fn read(&mut self, text: &str) {
        for c in text.chars() {
            if self.for_cmd {
                self.next_for_cmd(c);
            } else {
                self.next(c);
            }
        }
    }

    /// `cmd.exe` knows double quotes, and outside of them `^` in front of a sign that stands for itself.
    fn next_for_cmd(&mut self, c: char) {
        match (self.line.quote, c) {
            _ if std::mem::take(&mut self.escaped) => {}
            (Quote::Double, '"') => self.line.quote = Quote::None,
            (Quote::Double, _) => {}
            (_, '"') => self.line.quote = Quote::Double,
            (_, c) => self.escaped = c == '^',
        }
    }

    fn level(&mut self) -> &mut Level {
        self.inner.last_mut().unwrap_or(&mut self.line)
    }

    fn next(&mut self, c: char) {
        let before = self.before.replace(c);
        if self.comment {
            self.comment = c != '\n';
            return;
        }
        if std::mem::take(&mut self.escaped) {
            self.before = None;
            return;
        }
        let level = self.level();
        match (level.quote, c) {
            (_, '`') if level.end == Some('`') => _ = self.inner.pop(),
            (Quote::Single, '\'') | (Quote::Double, '"') => level.quote = Quote::None,
            (Quote::Single, _) => {}
            (_, '\\') => self.escaped = true,
            (_, '`') => self.inner.push(Level { end: Some('`'), ..Level::default() }),
            (_, '(') if before == Some('$') => self.inner.push(Level { end: Some(')'), ..Level::default() }),
            (Quote::Double, _) => {}
            (Quote::None, '\'') => level.quote = Quote::Single,
            (Quote::None, '"') => level.quote = Quote::Double,
            (Quote::None, '(') => level.open += 1,
            (Quote::None, ')') if level.open > 0 => level.open -= 1,
            (Quote::None, ')') if level.end == Some(')') => _ = self.inner.pop(),
            // Only at the start of a word.
            (Quote::None, '#') => self.comment = before.is_some_and(|c| c.is_whitespace() || ";&|()".contains(c)),
            (Quote::None, _) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quotes_start_afresh_in_commands_inside_of_a_line() {
        for (text, quote) in [
            ("a ", Quote::None),
            ("a '", Quote::Single),
            ("a \"", Quote::Double),
            ("a \"b\" ", Quote::None),
            ("a \\\"", Quote::None),
            ("a '\\' ", Quote::None),
            ("a \"it's ", Quote::Double),
            ("cd \"$(dirname ", Quote::None),
            ("cd \"$(dirname \"", Quote::Double),
            ("cd \"$(dirname 'x')", Quote::Double),
            ("cd \"$(dirname 'x')\" ", Quote::None),
            ("echo \"\\$(x ", Quote::Double),
            ("echo `cat \"", Quote::Double),
            ("echo \"`cat \"x\"` ", Quote::Double),
            ("echo $(( (1 + 2) * 3 )) '", Quote::Single),
            ("(a; b) \"", Quote::Double),
            ("a # don't\nb ", Quote::None),
            ("# don't\nb \"", Quote::Double),
            ("a#b' ", Quote::Single),
        ] {
            let mut reader = Reader::new(false);
            reader.read(text);
            assert_eq!(reader.value(), quote, "{text:?}");
        }
    }

    #[test]
    fn windows_only_knows_double_quotes() {
        for (text, quote) in [
            ("a ", Quote::None),
            ("echo it's ", Quote::None),
            ("a \"", Quote::Double),
            ("a \"it's^\" ", Quote::None),
            ("a \\\"", Quote::Double),
            ("a ^\"", Quote::None),
            ("a ^^\"", Quote::Double),
            ("a \"b\" # \"", Quote::Double),
            ("cd \"$(dirname ", Quote::Double),
        ] {
            let mut reader = Reader::new(true);
            reader.read(text);
            assert_eq!(reader.value(), quote, "{text:?}");
        }
    }
}
