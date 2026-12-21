//! Pictures in the settings window: what a theme or a caret looks like, and the signs of the pages.

use std::collections::HashMap;

use egui::text::{LayoutJob, TextFormat};
use egui::{Color32, CornerRadius, FontId, Painter, Pos2, Rect, Stroke, StrokeKind, pos2, vec2};
use notebrace_config::scheme::Scheme;
use notebrace_config::settings::CaretMotion;
use notebrace_syntax::Scope;

use crate::draw;
use crate::theme::{Theme, c};

/// A small window in the colours of a theme, inside `rect`.
pub fn window(p: &Painter, rect: Rect, t: &Theme) {
    let p = p.with_clip_rect(rect.intersect(p.clip_rect()));
    let at = |x: f32, y: f32| pos2(rect.left() + x * rect.width(), rect.top() + y * rect.height());
    p.rect_filled(rect, 7, c(t.scheme.background));
    p.rect_filled(Rect::from_min_max(rect.min, at(0.28, 1.0)), 7, c(t.chrome.side_bar));
    p.rect_filled(Rect::from_min_max(at(0.2, 0.0), at(0.28, 1.0)), 0, c(t.chrome.side_bar));
    p.rect_filled(Rect::from_min_max(at(0.28, 0.0), at(1.0, 0.16)), CornerRadius { ne: 7, ..CornerRadius::ZERO }, c(t.chrome.tab_bar));
    p.rect_filled(Rect::from_min_max(at(0.28, 0.0), at(0.56, 0.16)), 0, c(t.chrome.tab_active));
    let bar = |x: f32, y: f32, width: f32, color: Color32| p.rect_filled(Rect::from_min_size(at(x, y), vec2(width * rect.width(), 3.0)), 1, color);
    for (i, width) in [0.14, 0.17, 0.11, 0.15].into_iter().enumerate() {
        bar(0.05, 0.22 + i as f32 * 0.13, width, c(t.chrome.side_bar_text).gamma_multiply(0.45));
    }
    let lines: [&[(f32, f32, Scope)]; 5] = [
        &[(0.0, 0.11, Scope::Keyword), (0.13, 0.17, Scope::FunctionDef), (0.32, 0.09, Scope::Text)],
        &[(0.06, 0.08, Scope::Keyword), (0.16, 0.2, Scope::Text), (0.38, 0.1, Scope::Number)],
        &[(0.06, 0.16, Scope::Function), (0.24, 0.26, Scope::String)],
        &[(0.06, 0.38, Scope::Comment)],
        &[(0.0, 0.03, Scope::Text)],
    ];
    for (i, line) in lines.into_iter().enumerate() {
        for (x, width, scope) in line {
            bar(0.34 + x, 0.28 + i as f32 * 0.13, *width, c(t.style(*scope).color));
        }
    }
}

/// Three lines of code in the colours of a theme.
pub fn code(p: &Painter, rect: Rect, t: &Theme) {
    let p = p.with_clip_rect(rect.intersect(p.clip_rect()));
    p.rect_filled(rect, 7, c(t.scheme.background));
    let lines: [&[(&str, Scope)]; 3] = [
        &[("let", Scope::Keyword), (" count = ", Scope::Text), ("12", Scope::Number), (";", Scope::Punctuation)],
        &[("print", Scope::Function), ("(", Scope::Bracket), ("\"Hello\"", Scope::String), (");", Scope::Bracket)],
        &[("// all done", Scope::Comment)],
    ];
    for (i, line) in lines.into_iter().enumerate() {
        let mut job = LayoutJob::default();
        for (text, scope) in line {
            job.append(text, 0.0, TextFormat::simple(FontId::monospace(10.0), c(t.style(*scope).color)));
        }
        draw::put(&p, rect.left() + 10.0, rect.top() + 14.0 + i as f32 * 15.0, p.layout_job(job));
    }
}

/// The frame around something that can be picked.
pub fn picked(p: &Painter, rect: Rect, t: &Theme, on: bool, hovered: bool) {
    let (width, color) = if on { (2.0, t.chrome.accent) } else { (1.0, if hovered { t.chrome.text_faint } else { t.chrome.popup_border }) };
    p.rect_stroke(rect, 7, Stroke::new(width, c(color)), StrokeKind::Inside);
}

/// How much of the caret shows `t` seconds after the last key, and how long it stays that way.
pub fn caret_shows(style: CaretMotion, t: f64) -> (f32, f64) {
    const HALF: f64 = 0.53;
    const FADE: f64 = 0.12;
    let (part, on) = (t % HALF, ((t / HALF) as u64).is_multiple_of(2));
    match style {
        CaretMotion::Steady => (1.0, f64::INFINITY),
        CaretMotion::Fade if t > HALF && part < FADE => {
            let x = (part / FADE) as f32;
            (if on { x } else { 1.0 - x }, 0.016)
        }
        CaretMotion::Pulse if t > HALF => ((0.55 + 0.45 * ((t - HALF) / HALF * std::f64::consts::PI).cos()) as f32, 0.033),
        _ => (f32::from(u8::from(on)), HALF - part + 0.002),
    }
}

/// Two letters with a caret between them.
pub fn caret(p: &Painter, rect: Rect, t: &Theme, shows: f32, thick: bool, block: bool) {
    p.rect_filled(rect, 7, c(t.scheme.background));
    let font = FontId::monospace(18.0);
    let letter = |text: &str| p.layout_no_wrap(text.into(), font.clone(), c(t.scheme.foreground));
    let (a, b) = (letter("a"), letter("b"));
    let (cell, middle) = (a.size(), rect.center());
    let width = if block {
        cell.x
    } else if thick {
        3.0
    } else {
        1.5
    };
    let caret = Rect::from_min_size(pos2(middle.x, middle.y - cell.y / 2.0), vec2(width, cell.y));
    p.rect_filled(caret, 0, c(t.scheme.caret).gamma_multiply(shows * if block { 0.5 } else { 1.0 }));
    draw::put(p, middle.x - cell.x, middle.y, a);
    draw::put(p, middle.x, middle.y, b);
}

/// The sign of a page, about 16 points wide.
pub fn sign(p: &Painter, page: &str, at: Pos2, color: Color32) {
    let stroke = Stroke::new(1.3, color);
    let line = |points: &[(f32, f32)]| {
        p.line(points.iter().map(|(x, y)| at + vec2(*x, *y)).collect(), stroke);
    };
    let frame = |x0: f32, y0: f32, x1: f32, y1: f32| {
        p.rect_stroke(Rect::from_min_max(at + vec2(x0, y0), at + vec2(x1, y1)), 2, stroke, StrokeKind::Middle);
    };
    match page {
        "look" => {
            p.circle_stroke(at, 6.5, stroke);
            p.add(egui::epaint::PathShape::convex_polygon(
                (0..=12).map(|i| at + egui::Vec2::angled(std::f32::consts::PI * (i as f32 / 12.0 - 0.5)) * 6.5).collect(),
                color,
                Stroke::NONE,
            ));
        }
        "text" => {
            line(&[(-7.0, 6.0), (-2.5, -6.0), (2.0, 6.0)]);
            line(&[(-5.4, 2.0), (0.4, 2.0)]);
            line(&[(6.0, -6.5), (6.0, 6.5)]);
        }
        "edges" => {
            line(&[(-6.5, -5.0), (-5.0, -5.0)]);
            line(&[(-6.5, 0.0), (-5.0, 0.0)]);
            line(&[(-6.5, 5.0), (-5.0, 5.0)]);
            line(&[(-2.0, -7.0), (-2.0, 7.0)]);
            line(&[(1.5, -5.0), (7.0, -5.0)]);
            line(&[(1.5, 0.0), (5.0, 0.0)]);
            line(&[(1.5, 5.0), (7.0, 5.0)]);
        }
        "secrets" => {
            // An eye with a line through it.
            let arc = |up: f32| (0..=10).map(|i| (i as f32 * 1.5 - 7.5, up * (4.6 - (i as f32 - 5.0).powi(2) * 0.184))).collect::<Vec<_>>();
            line(&arc(1.0));
            line(&arc(-1.0));
            p.circle_stroke(at, 1.9, stroke);
            line(&[(-6.0, 6.0), (6.0, -6.0)]);
        }
        "typing" => {
            frame(-7.5, -5.0, 7.5, 5.0);
            line(&[(-4.5, -1.5), (-3.5, -1.5)]);
            line(&[(-0.5, -1.5), (0.5, -1.5)]);
            line(&[(3.5, -1.5), (4.5, -1.5)]);
            line(&[(-3.0, 2.0), (3.0, 2.0)]);
        }
        "keys" => {
            // A key cap with the sign of the Control key.
            frame(-6.5, -6.5, 6.5, 6.5);
            line(&[(-3.0, 0.5), (0.0, -2.5), (3.0, 0.5)]);
            line(&[(-3.5, 3.6), (3.5, 3.6)]);
        }
        "indent" => {
            line(&[(-7.0, -5.5), (7.0, -5.5)]);
            line(&[(0.0, -1.5), (7.0, -1.5)]);
            line(&[(0.0, 2.5), (7.0, 2.5)]);
            line(&[(-7.0, 6.0), (7.0, 6.0)]);
            line(&[(-6.5, -2.0), (-4.0, 0.5), (-6.5, 3.0)]);
        }
        "spelling" => {
            line(&[(-7.0, 2.0), (-4.0, -6.0), (-1.0, 2.0)]);
            line(&[(-6.0, -0.8), (-2.0, -0.8)]);
            line(&[(0.0, 3.0), (2.5, 6.0), (7.5, -2.0)]);
        }
        "files" => {
            line(&[(-5.0, -7.0), (1.5, -7.0), (5.0, -3.5), (5.0, 7.0), (-5.0, 7.0), (-5.0, -7.0)]);
            line(&[(1.5, -7.0), (1.5, -3.5), (5.0, -3.5)]);
        }
        "types" => {
            frame(-7.0, -7.0, 3.0, 3.0);
            line(&[(6.5, -3.0), (6.5, 6.5), (-3.0, 6.5)]);
        }
        "project" => {
            p.circle_stroke(at + vec2(-1.5, -1.5), 4.8, stroke);
            line(&[(2.2, 2.2), (6.8, 6.8)]);
        }
        "window" => {
            frame(-7.5, -6.0, 7.5, 6.0);
            line(&[(-2.5, -6.0), (-2.5, 6.0)]);
        }
        "code" => {
            p.circle_stroke(at + vec2(-4.0, -5.0), 2.0, stroke);
            p.circle_stroke(at + vec2(-4.0, 5.0), 2.0, stroke);
            p.circle_stroke(at + vec2(4.5, -2.0), 2.0, stroke);
            line(&[(-4.0, -3.0), (-4.0, 3.0)]);
            line(&[(4.5, 0.0), (4.0, 1.5), (-2.5, 4.0)]);
        }
        "own" => {
            line(&[(-3.0, -6.0), (-5.5, -5.0), (-5.5, -1.5), (-7.5, 0.0), (-5.5, 1.5), (-5.5, 5.0), (-3.0, 6.0)]);
            line(&[(3.0, -6.0), (5.5, -5.0), (5.5, -1.5), (7.5, 0.0), (5.5, 1.5), (5.5, 5.0), (3.0, 6.0)]);
        }
        _ => {
            p.circle_stroke(at, 6.5, stroke);
            p.circle_filled(at, 2.5, color);
        }
    }
}

/// Themes of schemes that were drawn before, by the id of the scheme.
#[derive(Default)]
pub struct Themes(HashMap<String, Theme>);

impl Themes {
    pub fn of(&mut self, scheme: &Scheme) -> &Theme {
        let theme = self.0.entry(scheme.id.clone()).or_insert_with(|| Theme::new(scheme));
        // A scheme can have changed in its file.
        if theme.scheme != *scheme {
            *theme = Theme::new(scheme);
        }
        theme
    }
}
