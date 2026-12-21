//! The colours of the window around the text, worked out from a scheme.

use super::derive::{GREEN, RED, tinted};
use super::{Rgba, Scheme};

/// Interface colours. Each text colour can be read on the grounds its comment names.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Chrome {
    pub title_bar: Rgba,

    pub side_bar: Rgba,
    /// File names, on the side bar and its selected and hovered rows.
    pub side_bar_text: Rgba,
    /// The words above each part of the side bar.
    pub side_bar_heading: Rgba,
    /// The ground of the row of the file in front.
    pub side_bar_selected: Rgba,
    pub side_bar_hover: Rgba,

    /// The strip behind the tabs.
    pub tab_bar: Rgba,
    /// The tab in front; the same as the text's ground.
    pub tab_active: Rgba,
    pub tab_inactive: Rgba,
    pub tab_text: Rgba,
    /// Names on tabs that are not in front, hovered or not.
    pub tab_text_inactive: Rgba,
    pub tab_hover: Rgba,
    /// The line at the edge of the tab in front.
    pub tab_accent: Rgba,
    pub tab_border: Rgba,

    /// The find and output panels.
    pub panel: Rgba,
    pub panel_text: Rgba,
    /// Text fields; `text`, `text_soft` and `text_faint` can be read on them.
    pub input: Rgba,
    pub input_border: Rgba,
    /// The border of the field with the keyboard.
    pub input_focus: Rgba,

    pub button: Rgba,
    pub button_hover: Rgba,
    pub button_text: Rgba,

    /// Menus, the list of commands and the completion list.
    pub popup: Rgba,
    /// Text on popups and their selected row.
    pub popup_text: Rgba,
    pub popup_selected: Rgba,
    pub popup_border: Rgba,
    /// Partly transparent.
    pub popup_shadow: Rgba,

    pub status_bar: Rgba,
    pub status_text: Rgba,

    /// Main text, on every ground above but buttons and the accent.
    pub text: Rgba,
    /// Second line of an entry, labels.
    pub text_soft: Rgba,
    /// Hints and shortcuts.
    pub text_faint: Rgba,
    /// The letters of an entry that match what was typed.
    pub text_match: Rgba,
    /// Lines between the parts of the window.
    pub border: Rgba,

    /// Filled buttons, switches that are on.
    pub accent: Rgba,
    /// Text on the accent colour.
    pub on_accent: Rgba,

    pub scrollbar: Rgba,
    pub scrollbar_hover: Rgba,

    /// Names of files git reports, on the rows of the side bar.
    pub git_modified: Rgba,
    pub git_added: Rgba,
    pub git_untracked: Rgba,
    pub git_conflict: Rgba,

    pub error: Rgba,
    pub warning: Rgba,
}

pub(super) fn derive(scheme: &Scheme) -> Chrome {
    let p = &scheme.palette;
    let (bg, fg, accent, frame, dark) = (scheme.background, scheme.foreground, scheme.accent, p.chrome, scheme.dark);
    let on_frame = |amount: f32| frame.mix(fg, amount);

    let side_bar_hover = on_frame(p.amount(0.09, 0.1));
    let side_bar_selected = tinted(frame, accent, p.amount(0.17, 0.14), fg, p.code());
    let popup = if dark { bg.mix(fg, 0.06) } else { bg.mix(Rgba::WHITE, 0.6) };
    let popup_selected = tinted(popup, accent, p.amount(0.22, 0.14), fg, p.code());
    let input = if dark { bg } else { popup };
    let button = on_frame(p.amount(0.14, 0.2));
    let button_hover = on_frame(p.amount(0.22, 0.3));

    let rows = [frame, side_bar_hover, side_bar_selected];
    let everywhere = [frame, side_bar_hover, side_bar_selected, bg, input, popup, popup_selected];
    let read_on = |c: Rgba, grounds: &[Rgba]| c.legible_on(grounds, p.code());
    let soft = on_frame(if dark { 0.62 } else { 0.74 });
    let faint = on_frame(if dark { 0.42 } else { 0.55 });

    let side_bar_text = read_on(on_frame(0.88), &rows);
    let (git_modified, git_added, git_conflict) = (read_on(p.kind, &rows), read_on(GREEN, &rows), read_on(RED, &rows));
    // New files get whichever code colour is easiest to tell from the other names.
    let others = [side_bar_text, git_modified, git_added, git_conflict];
    let git_untracked = [p.string, p.func, p.number, p.keyword]
        .map(|c| read_on(c, &rows))
        .into_iter()
        .max_by_key(|c| others.iter().map(|o| c.distance(*o)).min())
        .unwrap_or(side_bar_text);

    Chrome {
        title_bar: frame,
        side_bar: frame,
        side_bar_text,
        side_bar_heading: read_on(soft, &[frame]),
        side_bar_selected,
        side_bar_hover,
        tab_bar: frame,
        tab_active: bg,
        tab_inactive: frame,
        tab_text: read_on(fg, &[bg]),
        tab_text_inactive: read_on(soft, &[frame, side_bar_hover]),
        tab_hover: side_bar_hover,
        tab_accent: accent.legible_on(&[bg, frame], 3.0),
        tab_border: on_frame(p.amount(0.13, 0.5)),
        panel: frame,
        panel_text: read_on(fg, &[frame]),
        input,
        input_border: on_frame(p.amount(0.28, 0.6)),
        input_focus: accent.legible_on(&[frame, input], 3.0),
        button,
        button_hover,
        button_text: read_on(fg, &[button, button_hover]),
        popup,
        popup_text: read_on(fg, &[popup, popup_selected]),
        popup_selected,
        popup_border: popup.mix(fg, p.amount(0.16, 0.6)),
        popup_shadow: Rgba::BLACK.with_opacity(if dark { 0.5 } else { 0.2 }),
        status_bar: frame,
        status_text: read_on(soft, &[frame, side_bar_hover]),
        text: read_on(fg, &everywhere),
        text_soft: read_on(soft, &everywhere),
        text_faint: faint.legible_on(&everywhere, p.quiet()),
        text_match: read_on(accent, &everywhere),
        border: on_frame(p.amount(0.13, 0.5)),
        accent,
        on_accent: on_accent(accent, dark, p.code()),
        scrollbar: on_frame(p.amount(0.24, 0.5)),
        scrollbar_hover: on_frame(p.amount(0.4, 0.75)),
        git_modified,
        git_added,
        git_untracked,
        git_conflict,
        error: read_on(p.red(), &[frame, bg, popup]),
        warning: read_on(p.amber(), &[frame, bg, popup]),
    }
}

/// Near-black or white, whichever the scheme prefers and the accent allows.
fn on_accent(accent: Rgba, dark: bool, contrast: f32) -> Rgba {
    const INK: Rgba = Rgba(0x14, 0x14, 0x13, 255);
    let preferred = if dark { [INK, Rgba::WHITE] } else { [Rgba::WHITE, INK] };
    preferred
        .into_iter()
        .find(|c| c.contrast(accent) >= contrast)
        .unwrap_or_else(|| if Rgba::BLACK.contrast(accent) > Rgba::WHITE.contrast(accent) { Rgba::BLACK } else { Rgba::WHITE })
}
