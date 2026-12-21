//! What the lexer remembers between two lines: the stack of open contexts.

use std::sync::Arc;

use crate::registry::{LangId, registry};

/// Something the opener left for the closer.
#[derive(Clone, PartialEq, Eq, Hash, Debug, Default)]
pub(crate) enum Carry {
    #[default]
    None,
    Text(Arc<str>),
    /// Column of the opener.
    Indent(u32),
}

/// An open context.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub(crate) struct Frame {
    pub lang: LangId,
    pub context: u16,
    /// Pushed by the `interrupt` of a context further down, whose `until` rests meanwhile.
    pub interrupts: bool,
    /// How many times in a row: nested blocks share one frame, so deep nesting stays cheap.
    pub repeat: u32,
    pub carry: Carry,
}

impl Frame {
    pub fn new(lang: LangId, context: u16) -> Frame {
        Frame { lang, context, interrupts: false, repeat: 1, carry: Carry::None }
    }

    /// Whether another push of `next` can be counted on this frame.
    pub fn absorbs(&self, next: &Frame) -> bool {
        self.lang == next.lang
            && self.context == next.context
            && !self.interrupts
            && !next.interrupts
            && self.carry == Carry::None
            && next.carry == Carry::None
            && self.repeat < u32::MAX
    }
}

/// The contexts that were open at an `#if`.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub(crate) struct Saved {
    /// The language of the `#if`. Forgotten together with the last context of it.
    pub lang: LangId,
    pub frames: Arc<[Frame]>,
    /// What the first part that opens or closes something leaves open. It counts after the `#endif`.
    pub first: Option<Arc<[Frame]>>,
}

#[derive(PartialEq, Eq, Hash, Debug)]
pub(crate) struct Inner {
    pub frames: Vec<Frame>,
    /// One for each `#if` that is open.
    pub branches: Vec<Saved>,
    /// The last token was a value, so a following `/` divides.
    pub value: bool,
}

/// What the lexer carries from one line to the next. Cheap to clone and compare.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct LineState(pub(crate) Arc<Inner>);

impl LineState {
    pub(crate) fn new(frames: Vec<Frame>, branches: Vec<Saved>, value: bool) -> LineState {
        LineState(Arc::new(Inner { frames, branches, value }))
    }

    /// Contexts kept apart on the stack.
    #[cfg(test)]
    pub(crate) fn depth(&self) -> usize {
        self.0.frames.len()
    }

    /// The innermost language: JavaScript inside a `<script>` of an HTML file.
    pub fn language(&self) -> LangId {
        self.0.frames.last().map_or(LangId::PLAIN, |frame| registry().shown(frame.lang))
    }
}

/// The state before the first line of a file.
pub fn initial_state(lang: LangId) -> LineState {
    registry().initial_state(lang)
}
