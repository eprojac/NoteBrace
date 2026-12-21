//! Colours from the scheme, fonts, and the sizes everything is drawn with.

use std::sync::Arc;

use egui::{Color32, Context, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Id, Stroke, Vec2, vec2};
use fontique::{Collection, CollectionOptions, QueryFamily, QueryStatus, SourceCache, SourceCacheOptions};
use notebrace_config::Settings;
use notebrace_config::scheme::{Chrome, Rgba, Scheme, Style};
use notebrace_syntax::Scope;

pub const TAB_STRIP: f32 = 34.0;
pub const STATUS: f32 = 26.0;
pub const ROW: f32 = 25.0;
pub const MENU_BAR: f32 = 30.0;

pub fn c(color: Rgba) -> Color32 {
    let Rgba(r, g, b, a) = color;
    Color32::from_rgba_unmultiplied(r, g, b, a)
}

/// What egui's widgets are dressed in.
#[derive(Clone, Copy, PartialEq)]
struct Worn {
    dark: bool,
    chrome: Chrome,
    animation: bool,
}

pub struct Theme {
    pub scheme: Scheme,
    pub chrome: Chrome,
    styles: Vec<Style>,
}

impl Theme {
    pub fn new(scheme: &Scheme) -> Self {
        Self { chrome: scheme.chrome(), styles: Scope::ALL.iter().map(|s| scheme.style(s.name())).collect(), scheme: scheme.clone() }
    }

    pub fn style(&self, scope: Scope) -> Style {
        self.styles.get(scope as usize).copied().unwrap_or(Style {
            color: self.scheme.foreground,
            background: None,
            bold: false,
            italic: false,
            underline: false,
            strike: false,
        })
    }

    /// All windows share egui's widgets. Dresses them again when the window drawn last had other
    /// colours.
    pub fn apply_again(&self, ctx: &Context, settings: &Settings) {
        if ctx.data(|d| d.get_temp::<Worn>(Id::NULL)) != Some(self.worn(settings)) {
            self.apply(ctx, settings);
        }
    }

    fn worn(&self, settings: &Settings) -> Worn {
        Worn { dark: self.scheme.dark, chrome: self.chrome, animation: settings.smooth_motion }
    }

    /// Dresses egui's own widgets (fields, menus, buttons) in the scheme's colours.
    pub fn apply(&self, ctx: &Context, settings: &Settings) {
        let h = &self.chrome;
        ctx.data_mut(|d| d.insert_temp(Id::NULL, self.worn(settings)));
        ctx.set_theme(if self.scheme.dark { egui::Theme::Dark } else { egui::Theme::Light });
        ctx.all_styles_mut(|style| {
            let mut v = if self.scheme.dark { egui::Visuals::dark() } else { egui::Visuals::light() };
            v.override_text_color = Some(c(h.text));
            v.panel_fill = c(h.panel);
            v.window_fill = c(h.popup);
            v.window_stroke = Stroke::new(1.0, c(h.popup_border));
            v.window_corner_radius = CornerRadius::same(8);
            v.menu_corner_radius = CornerRadius::same(8);
            v.extreme_bg_color = c(h.input);
            v.text_edit_bg_color = Some(c(h.input));
            v.selection.bg_fill = c(h.accent.with_opacity(0.35));
            v.selection.stroke = Stroke::new(1.0, c(h.text));
            v.hyperlink_color = c(h.accent);
            v.error_fg_color = c(h.error);
            v.warn_fg_color = c(h.warning);
            v.popup_shadow.color = c(h.popup_shadow);
            v.window_shadow.color = c(h.popup_shadow);
            v.text_cursor.stroke = Stroke::new(1.5, c(h.accent));
            for (w, fill) in [
                (&mut v.widgets.noninteractive, h.popup),
                (&mut v.widgets.inactive, h.button),
                (&mut v.widgets.hovered, h.button_hover),
                (&mut v.widgets.active, h.button_hover),
                (&mut v.widgets.open, h.button_hover),
            ] {
                w.bg_fill = c(fill);
                w.weak_bg_fill = c(fill);
                w.fg_stroke = Stroke::new(1.0, c(h.text));
                w.bg_stroke = Stroke::NONE;
                w.corner_radius = CornerRadius::same(5);
            }
            v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, c(h.border));
            style.visuals = v;
            for (text, size) in [(egui::TextStyle::Body, 13.0), (egui::TextStyle::Button, 13.0), (egui::TextStyle::Small, 11.5)] {
                style.text_styles.insert(text, FontId::proportional(size));
            }
            style.text_styles.insert(egui::TextStyle::Monospace, FontId::monospace(13.0));
            style.spacing.button_padding = vec2(8.0, 4.0);
            style.spacing.menu_margin = egui::Margin::same(5);
            style.spacing.item_spacing = vec2(6.0, 2.0);
            style.animation_time = if settings.smooth_motion { 0.08 } else { 0.0 };
            style.interaction.selectable_labels = false;
        });
    }
}

pub fn ui_font(size: f32) -> FontId {
    FontId::proportional(size)
}

pub fn strong_font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("strong".into()))
}

/// The bundled fonts, with `face` from the system in front for code when it names one, and whether
/// there is such a font.
pub fn fonts(face: &str) -> (FontDefinitions, bool) {
    fonts_of(face, || Collection::new(CollectionOptions { shared: false, system_fonts: true }))
}

/// [`fonts`] with the fonts of a system, which are only read when one of them is wanted.
fn fonts_of(face: &str, system: impl FnOnce() -> Collection) -> (FontDefinitions, bool) {
    let mut defs = FontDefinitions::default();
    let mut add = |name: &str, bytes: &'static [u8]| defs.font_data.insert(name.into(), Arc::new(FontData::from_static(bytes)));
    add("JetBrains Mono", include_bytes!("../../../assets/fonts/JetBrainsMono-Regular.ttf"));
    add("Inter", include_bytes!("../../../assets/fonts/Inter-Regular.ttf"));
    add("Inter SemiBold", include_bytes!("../../../assets/fonts/Inter-SemiBold.ttf"));
    let fallback = defs.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    let with = |first: &[&str]| first.iter().map(|s| (*s).to_owned()).chain(fallback.iter().cloned()).collect::<Vec<_>>();
    defs.families.insert(FontFamily::Proportional, with(&["Inter"]));
    defs.families.insert(FontFamily::Name("strong".into()), with(&["Inter SemiBold", "Inter"]));
    let mut mono = with(&["JetBrains Mono"]);
    let mut found = face.trim().is_empty() || face.eq_ignore_ascii_case("JetBrains Mono");
    if !found && let Some(data) = named(face, &mut system()) {
        defs.font_data.insert(face.into(), Arc::new(data));
        mono.insert(0, face.into());
        found = true;
    }
    defs.families.insert(FontFamily::Monospace, mono);
    (defs, found)
}

fn named(face: &str, collection: &mut Collection) -> Option<FontData> {
    let mut cache = SourceCache::new(SourceCacheOptions::default());
    let mut query = collection.query(&mut cache);
    query.set_families([QueryFamily::Named(face)]);
    let mut found = None;
    query.matches_with(|font| {
        found = Some(FontData { index: font.index, ..FontData::from_owned(font.blob.as_ref().to_vec()) });
        QueryStatus::Stop
    });
    found
}

/// The grid code is drawn on.
#[derive(Clone, PartialEq, Debug)]
pub struct Grid {
    pub font: FontId,
    /// Size of one column and one row.
    pub cell: Vec2,
    /// From the top of a row to the top of its text.
    pub pad: f32,
}

impl Grid {
    pub fn new(ctx: &Context, s: &Settings) -> Self {
        let font = FontId::monospace(s.text_size);
        const SAMPLE: usize = 64;
        let (width, text) = ctx.fonts_mut(|f| {
            let g = f.layout_no_wrap("0".repeat(SAMPLE), font.clone(), Color32::WHITE);
            (g.rect.width() / SAMPLE as f32, f.row_height(&font))
        });
        let px = ctx.pixels_per_point();
        let height = ((text + s.space_above_lines + s.space_below_lines) * px).round() / px;
        Self { font, cell: vec2(width.max(1.0), height.max(1.0)), pad: s.space_above_lines }
    }
}

#[cfg(test)]
mod tests {
    use fontique::{Blob, FontInfoOverride};

    use super::*;

    #[test]
    fn code_is_drawn_with_the_font_of_the_system_that_has_the_name() {
        let bytes: &[u8] = include_bytes!("../../../assets/fonts/Inter-Regular.ttf");
        let system = || {
            let mut all = Collection::new(CollectionOptions { shared: false, system_fonts: false });
            all.register_fonts(Blob::from(bytes.to_vec()), Some(FontInfoOverride { family_name: Some("Plain Letters"), ..Default::default() }));
            all
        };
        let code = |defs: &FontDefinitions| defs.families.get(&FontFamily::Monospace).unwrap().clone();
        let (usual, found) = fonts_of("", || panic!("no font of the system is wanted"));
        assert!(found && code(&usual).first().is_some_and(|f| f == "JetBrains Mono"));
        let (defs, found) = fonts_of("plain letters", system);
        assert!(found && defs.font_data.get("plain letters").is_some_and(|d| (*d.font).as_ref() == bytes));
        assert_eq!(code(&defs), [vec!["plain letters".to_owned()], code(&usual)].concat());
        let (defs, found) = fonts_of("No Such Letters", system);
        assert!(!found && code(&defs) == code(&usual));
    }
}
