//! From twelve colours to a whole scheme.

use super::{Patch, Rgba, Rule, Scheme};

/// The colours a scheme is made from.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) struct Palette {
    pub background: Rgba,
    pub foreground: Rgba,
    /// The window around the text.
    pub chrome: Rgba,
    pub accent: Rgba,
    pub comment: Rgba,
    pub string: Rgba,
    pub keyword: Rgba,
    pub func: Rgba,
    pub kind: Rgba,
    pub number: Rgba,
    pub tag: Rgba,
    pub selection: Rgba,
    pub dark: bool,
    /// Text reaches a contrast of 7 and lines are stronger.
    pub high_contrast: bool,
}

pub(super) const RED: Rgba = Rgba(0xe5, 0x48, 0x4d, 255);
pub(super) const GREEN: Rgba = Rgba(0x2f, 0xa8, 0x4f, 255);

impl Palette {
    /// The least contrast of code and of everything that has to be read.
    pub fn code(&self) -> f32 {
        if self.high_contrast { 7.0 } else { 4.5 }
    }

    /// The least contrast of comments, line numbers and hints.
    pub fn quiet(&self) -> f32 {
        if self.high_contrast { 7.0 } else { 3.0 }
    }

    /// One amount for most schemes and a stronger one for high contrast.
    pub fn amount(&self, normal: f32, high: f32) -> f32 {
        if self.high_contrast { high } else { normal }
    }

    pub fn red(&self) -> Rgba {
        if self.dark { Rgba(0xf2, 0x77, 0x7a, 255) } else { Rgba(0xb4, 0x23, 0x2a, 255) }
    }

    pub fn amber(&self) -> Rgba {
        if self.dark { Rgba(0xe3, 0xab, 0x52, 255) } else { Rgba(0x8f, 0x5d, 0x00, 255) }
    }
}

/// A ground tinted with `tint`, held back where `text` would no longer be readable on it.
pub(super) fn tinted(ground: Rgba, tint: Rgba, amount: f32, text: Rgba, contrast: f32) -> Rgba {
    (0..=20).map(|step| ground.mix(tint, amount * (1.0 - step as f32 / 20.0))).find(|c| text.contrast(*c) >= contrast).unwrap_or(ground)
}

pub(super) fn scheme(id: String, name: String, about: String, p: Palette) -> Scheme {
    let Palette { background: bg, foreground: fg, accent, dark, .. } = p;
    let toward_text = |amount: f32| bg.mix(fg, amount);
    let line_highlight = toward_text(p.amount(0.045, 0.12));
    let grounds = [bg, line_highlight];
    let code = |c: Rgba| c.legible_on(&grounds, p.code());
    let quiet = |c: Rgba| c.legible_on(&grounds, p.quiet());
    // Marks that are not text still have to be seen.
    let mark = |c: Rgba| c.legible_on(&grounds, 3.0);
    let foreground = code(fg);
    let ground_for_text = |tint: Rgba, amount: f32| tinted(bg, tint, amount, foreground, p.code());
    let selection = ground_for_text(p.selection, 1.0);
    Scheme {
        id,
        name,
        about,
        dark,
        background: bg,
        foreground,
        caret: mark(accent),
        line_highlight,
        selection,
        // Colours that are strong on the ground are not all strong on the selection.
        selection_foreground: p.high_contrast.then_some(foreground),
        inactive_selection: ground_for_text(selection, 0.6),
        selection_border: selection.mix(accent, p.amount(0.3, 1.0)),
        occurrence: mark(bg.mix(accent, 0.6)),
        find_match: ground_for_text(p.kind, 0.3),
        find_current: p.kind.legible_on(&[bg, line_highlight, selection, ground_for_text(selection, 0.6)], 3.0),
        gutter_background: bg,
        gutter_foreground: quiet(toward_text(if dark { 0.42 } else { 0.55 })),
        gutter_active: code(toward_text(0.85)),
        guide: toward_text(p.amount(0.13, 0.4)),
        guide_active: bg.mix(accent, p.amount(0.5, 1.0)),
        ruler: toward_text(p.amount(0.09, 0.4)),
        whitespace: toward_text(p.amount(0.28, 0.55)),
        bracket_match: mark(accent),
        fold_marker: quiet(toward_text(0.6)),
        shadow: Rgba::BLACK.with_opacity(if dark { 0.45 } else { 0.16 }),
        diff_added: mark(GREEN),
        diff_modified: mark(p.kind),
        diff_deleted: mark(RED),
        misspelling: mark(RED),
        error: code(p.red()),
        warning: code(p.amber()),
        minimap_viewport: foreground.with_opacity(p.amount(0.12, 0.25)),
        accent,
        rules: rules(&p, foreground, &grounds, &[selection, ground_for_text(selection, 0.6)]),
        palette: p,
    }
}

/// The colour of every scope the highlighter knows. Scope names go from general to specific, and
/// some things have more than one usual name.
fn rules(p: &Palette, fg: Rgba, grounds: &[Rgba], picked: &[Rgba]) -> Vec<Rule> {
    let code = |c: Rgba| c.legible_on(grounds, p.code());
    let quiet = |c: Rgba| c.legible_on(grounds, p.quiet());
    let bg = p.background;
    let (string, keyword, func, kind, number, tag) = (code(p.string), code(p.keyword), code(p.func), code(p.kind), code(p.number), code(p.tag));
    // A comment is there to be read: on the plain ground it has the contrast of text, on a
    // selection that of a hint.
    let remark = |c: Rgba| {
        let c = code(c);
        // High contrast has a colour of its own for selected text.
        if p.high_contrast { c } else { c.legible_on(&[grounds, picked].concat(), p.quiet()) }
    };
    let comment = remark(p.comment);

    let mut rules = Vec::new();
    let mut add = |scopes: &str, patch: Patch| {
        rules.extend(scopes.split(' ').map(|scope| Rule { scope: scope.to_owned(), patch }));
    };
    let plain = |color: Rgba| Patch { color: Some(color), ..Patch::default() };

    add("comment", plain(comment));
    add("comment.doc", plain(remark(comment.mix(fg, 0.22))));
    add("string", plain(string));
    add("string.escape", plain(number));
    add("string.interpolation", plain(tag));
    add("number constant", plain(number));
    add("keyword storage", plain(keyword));
    add("variable", plain(fg));
    add("variable.parameter", plain(code(fg.mix(kind, 0.4))));
    add("variable.language", plain(keyword));
    add("property variable.property entity.property", plain(tag));
    add("function entity entity.function macro label", plain(func));
    add("type entity.type entity.class support attribute entity.attribute tag.attribute", plain(kind));
    add("namespace entity.namespace entity.module", plain(code(kind.mix(fg, 0.35))));
    add("tag entity.tag", plain(tag));
    add("entity.tag.attribute", plain(kind));
    add("operator keyword.operator.symbol", plain(code(fg.mix(keyword, 0.25))));
    add("punctuation bracket", plain(code(fg.mix(bg, 0.25))));

    add("markup.heading", Patch { color: Some(code(p.accent)), bold: Some(true), ..Patch::default() });
    add("markup.bold", Patch { bold: Some(true), ..Patch::default() });
    add("markup.italic", Patch { italic: Some(true), ..Patch::default() });
    add("markup.strike", Patch { color: Some(quiet(fg.mix(bg, 0.35))), strike: Some(true), ..Patch::default() });
    add("markup.link", Patch { color: Some(tag), underline: Some(true), ..Patch::default() });
    add("markup.code markup.raw", plain(string));
    add("markup.quote", Patch { color: Some(code(fg.mix(p.comment, 0.45))), italic: Some(true), ..Patch::default() });
    add("markup.list", plain(code(p.accent)));

    for (scopes, color) in [("diff.inserted markup.inserted", GREEN), ("diff.deleted markup.deleted", RED), ("diff.changed markup.changed", p.kind)] {
        let ground = tinted(bg, color, p.amount(0.14, 0.2), fg, p.code());
        let text = color.legible_on(&[ground, bg], p.code());
        add(scopes, Patch { color: Some(text), background: Some(ground), ..Patch::default() });
    }
    add("invalid", Patch { color: Some(code(p.red())), underline: Some(true), ..Patch::default() });
    rules
}
