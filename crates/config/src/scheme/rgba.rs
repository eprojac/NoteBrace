//! A colour, and the arithmetic schemes are made with.

use std::fmt;

/// Red, green, blue and opacity, 0 to 255 each, in sRGB.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Rgba(pub u8, pub u8, pub u8, pub u8);

fn channel(value: f32) -> u8 {
    (value.clamp(0.0, 1.0) * 255.0).round() as u8
}

impl Rgba {
    pub const BLACK: Rgba = Rgba(0, 0, 0, 255);
    pub const WHITE: Rgba = Rgba(255, 255, 255, 255);

    /// Reads `#rrggbb`, `#rrggbbaa` or the short forms `#rgb` and `#rgba`.
    pub fn parse(text: &str) -> Result<Rgba, String> {
        let wrong = || {
            let short: String = text.chars().take(24).collect();
            format!("\"{}\" is not a colour; write it as \"#rrggbb\" or \"#rrggbbaa\"", short.escape_debug())
        };
        let digits: Vec<u8> = text.trim().strip_prefix('#').ok_or_else(wrong)?.chars().map_while(|c| c.to_digit(16)).map(|d| d as u8).collect();
        if digits.len() + 1 != text.trim().len() {
            return Err(wrong());
        }
        match digits[..] {
            [r, g, b] => Ok(Rgba(r * 17, g * 17, b * 17, 255)),
            [r, g, b, a] => Ok(Rgba(r * 17, g * 17, b * 17, a * 17)),
            [r, r2, g, g2, b, b2] => Ok(Rgba(r * 16 + r2, g * 16 + g2, b * 16 + b2, 255)),
            [r, r2, g, g2, b, b2, a, a2] => Ok(Rgba(r * 16 + r2, g * 16 + g2, b * 16 + b2, a * 16 + a2)),
            _ => Err(wrong()),
        }
    }

    /// The same colour with another opacity, from 0 to 1.
    #[must_use]
    pub fn with_opacity(self, opacity: f32) -> Rgba {
        Rgba(self.0, self.1, self.2, channel(opacity))
    }

    /// What is seen when this colour lies over `below`.
    #[must_use]
    pub fn over(self, below: Rgba) -> Rgba {
        let (top, under) = (f32::from(self.3) / 255.0, f32::from(below.3) / 255.0);
        let opacity = top + under * (1.0 - top);
        if opacity <= 0.0 {
            return Rgba(0, 0, 0, 0);
        }
        let blend = |a: u8, b: u8| channel((f32::from(a) * top + f32::from(b) * under * (1.0 - top)) / opacity / 255.0);
        Rgba(blend(self.0, below.0), blend(self.1, below.1), blend(self.2, below.2), channel(opacity))
    }

    /// A step from this colour towards `other`: 0 is this one, 1 the other.
    #[must_use]
    pub fn mix(self, other: Rgba, amount: f32) -> Rgba {
        let amount = amount.clamp(0.0, 1.0);
        let blend = |a: u8, b: u8| channel((f32::from(a) * (1.0 - amount) + f32::from(b) * amount) / 255.0);
        Rgba(blend(self.0, other.0), blend(self.1, other.1), blend(self.2, other.2), blend(self.3, other.3))
    }

    /// Relative luminance as WCAG defines it: 0 for black, 1 for white. Opacity is ignored.
    pub fn luminance(self) -> f32 {
        let linear = |c: u8| {
            let c = f32::from(c) / 255.0;
            if c <= 0.040_45 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * linear(self.0) + 0.7152 * linear(self.1) + 0.0722 * linear(self.2)
    }

    /// The contrast of two colours as WCAG defines it, from 1 to 21.
    pub fn contrast(self, other: Rgba) -> f32 {
        let (a, b) = (self.luminance(), other.luminance());
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    /// How different two colours are: the differences of red, green and blue added up, from 0 to 765.
    pub(super) fn distance(self, other: Rgba) -> u32 {
        [(self.0, other.0), (self.1, other.1), (self.2, other.2)].iter().map(|(a, b)| u32::from(a.abs_diff(*b))).sum()
    }

    /// The nearest colour, of the same hue but lighter or darker, whose contrast is at least
    /// `contrast` on every one of `grounds`. When no such colour exists, white or black.
    #[must_use]
    pub fn legible_on(self, grounds: &[Rgba], contrast: f32) -> Rgba {
        let fits = |c: Rgba| grounds.iter().all(|g| c.contrast(*g) >= contrast);
        if fits(self) {
            return self;
        }
        let darkest = grounds.iter().map(|g| g.luminance()).fold(1.0, f32::min);
        let lightest = grounds.iter().map(|g| g.luminance()).fold(0.0, f32::max);
        // Whichever end of the scale has more room.
        let lighter = 1.05 / (lightest + 0.05) >= (darkest + 0.05) / 0.05;
        let (hue, saturation, lightness) = self.to_hsl();
        (1..=200)
            .map(|step| lightness + step as f32 * if lighter { 0.005 } else { -0.005 })
            .take_while(|l| (0.0..=1.0).contains(l))
            .map(|l| Rgba::from_hsl(hue, saturation, l, self.3))
            .find(|c| fits(*c))
            .unwrap_or(if lighter { Rgba::WHITE } else { Rgba::BLACK })
    }

    /// Hue in sixths of a turn, saturation and lightness from 0 to 1.
    fn to_hsl(self) -> (f32, f32, f32) {
        let [r, g, b] = [self.0, self.1, self.2].map(|c| f32::from(c) / 255.0);
        let (max, min) = (r.max(g).max(b), r.min(g).min(b));
        let (lightness, spread) = (f32::midpoint(max, min), max - min);
        if spread <= 0.0 {
            return (0.0, 0.0, lightness);
        }
        let hue = if max == r {
            ((g - b) / spread).rem_euclid(6.0)
        } else if max == g {
            (b - r) / spread + 2.0
        } else {
            (r - g) / spread + 4.0
        };
        (hue, spread / (1.0 - (2.0 * lightness - 1.0).abs()), lightness)
    }

    fn from_hsl(hue: f32, saturation: f32, lightness: f32, opacity: u8) -> Rgba {
        let chroma = (1.0 - (2.0 * lightness - 1.0).abs()) * saturation;
        let second = chroma * (1.0 - (hue % 2.0 - 1.0).abs());
        let [r, g, b] = match hue as u8 {
            0 => [chroma, second, 0.0],
            1 => [second, chroma, 0.0],
            2 => [0.0, chroma, second],
            3 => [0.0, second, chroma],
            4 => [second, 0.0, chroma],
            _ => [chroma, 0.0, second],
        };
        let base = lightness - chroma / 2.0;
        Rgba(channel(r + base), channel(g + base), channel(b + base), opacity)
    }
}

/// `#rrggbb`, with the opacity only when it is not full.
impl fmt::Display for Rgba {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "#{:02x}{:02x}{:02x}", self.0, self.1, self.2)?;
        if self.3 == 255 { Ok(()) } else { write!(f, "{:02x}", self.3) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_are_read_in_all_four_lengths() {
        assert_eq!(Rgba::parse("#a6d93a"), Ok(Rgba(0xa6, 0xd9, 0x3a, 255)));
        assert_eq!(Rgba::parse(" #A6D93A80 "), Ok(Rgba(0xa6, 0xd9, 0x3a, 0x80)));
        assert_eq!(Rgba::parse("#fff"), Ok(Rgba::WHITE));
        assert_eq!(Rgba::parse("#0008"), Ok(Rgba(0, 0, 0, 0x88)));
    }

    #[test]
    fn text_that_is_no_colour_is_refused() {
        for text in ["", "#", "a6d93a", "#12", "#12345", "#1234567", "#123456789", "#ggg", "#+1+2+3", "#é0é", "# 12345", "red"] {
            assert!(Rgba::parse(text).is_err(), "{text}");
        }
    }

    #[test]
    fn a_colour_survives_being_written_and_read() {
        for c in [Rgba(1, 2, 3, 255), Rgba(250, 0, 128, 0), Rgba(9, 99, 199, 17)] {
            assert_eq!(Rgba::parse(&c.to_string()), Ok(c));
        }
    }

    #[test]
    fn black_and_white_have_the_highest_contrast() {
        assert!((Rgba::BLACK.contrast(Rgba::WHITE) - 21.0).abs() < 0.01);
        assert!((Rgba::WHITE.contrast(Rgba::WHITE) - 1.0).abs() < 0.01);
        // The grey that is known to just reach 4.5 on white.
        assert!((Rgba(0x76, 0x76, 0x76, 255).contrast(Rgba::WHITE) - 4.54).abs() < 0.01);
    }

    #[test]
    fn mixing_and_layering_agree() {
        let (a, b) = (Rgba(200, 10, 60, 255), Rgba(20, 220, 90, 255));
        assert_eq!(a.mix(b, 0.0), a);
        assert_eq!(a.mix(b, 1.0), b);
        assert_eq!(b.with_opacity(0.2).over(a), a.mix(b, 0.2));
        assert_eq!(Rgba(1, 2, 3, 0).over(Rgba(4, 5, 6, 0)), Rgba(0, 0, 0, 0));
    }

    #[test]
    fn hue_is_kept_through_hsl() {
        for c in
            [Rgba(0xe5, 0x48, 0x4d, 255), Rgba(0x5f, 0x94, 0x12, 255), Rgba(0x31, 0x54, 0xd6, 255), Rgba(200, 30, 190, 255), Rgba(80, 80, 80, 255)]
        {
            let (h, s, l) = c.to_hsl();
            let back = Rgba::from_hsl(h, s, l, 255);
            for (x, y) in [(c.0, back.0), (c.1, back.1), (c.2, back.2)] {
                assert!(x.abs_diff(y) <= 1, "{c} became {back}");
            }
        }
    }

    #[test]
    fn a_colour_is_only_moved_as_far_as_needed() {
        let paper = Rgba(0xfa, 0xfb, 0xf4, 255);
        let dark = Rgba(0x3f, 0x7d, 0x0c, 255);
        assert_eq!(dark.legible_on(&[paper], 4.5), dark);
        let moved = Rgba(0x8b, 0x94, 0x79, 255).legible_on(&[paper], 4.5);
        assert!((4.5..4.75).contains(&moved.contrast(paper)), "{moved}");
        assert_eq!(Rgba(128, 128, 128, 255).legible_on(&[Rgba::BLACK, Rgba::WHITE], 7.0).3, 255);
    }
}
