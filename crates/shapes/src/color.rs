//! Colours: the accent taken from the wallpaper and the palettes built from it.
use serde::{Deserialize, Serialize};
use std::cell::Cell;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Color {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

pub const fn rgb(hex: u32) -> Color {
    Color { r: ((hex >> 16) & 255) as f32 / 255.0, g: ((hex >> 8) & 255) as f32 / 255.0, b: (hex & 255) as f32 / 255.0, a: 1.0 }
}

impl Color {
    pub const WHITE: Color = rgb(0xffffff);
    pub const BLACK: Color = rgb(0);
    pub const fn alpha(self, a: f32) -> Color {
        Color { a, ..self }
    }
    pub fn mix(self, o: Color, t: f32) -> Color {
        let m = |a: f32, b: f32| a + (b - a) * t;
        Color { r: m(self.r, o.r), g: m(self.g, o.g), b: m(self.b, o.b), a: m(self.a, o.a) }
    }
    pub fn luminance(self) -> f32 {
        let f = |c: f32| if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) };
        0.2126 * f(self.r) + 0.7152 * f(self.g) + 0.0722 * f(self.b)
    }
    pub fn contrast(self, o: Color) -> f32 {
        let (a, b) = (self.luminance(), o.luminance());
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }
    pub fn hsl(self) -> (f32, f32, f32) {
        let (mx, mn) = (self.r.max(self.g).max(self.b), self.r.min(self.g).min(self.b));
        let (l, d) = ((mx + mn) / 2.0, mx - mn);
        if d < 1e-5 {
            return (0.0, 0.0, l);
        }
        let s = d / (1.0 - (2.0 * l - 1.0).abs()).max(1e-5);
        let h = if mx == self.r {
            ((self.g - self.b) / d).rem_euclid(6.0)
        } else if mx == self.g {
            (self.b - self.r) / d + 2.0
        } else {
            (self.r - self.g) / d + 4.0
        };
        (h * 60.0, s.min(1.0), l)
    }
    pub fn from_hsl(h: f32, s: f32, l: f32) -> Color {
        let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
        let hp = h.rem_euclid(360.0) / 60.0;
        let x = c * (1.0 - (hp % 2.0 - 1.0).abs());
        let (r, g, b) = match hp as u32 {
            0 => (c, x, 0.0),
            1 => (x, c, 0.0),
            2 => (0.0, c, x),
            3 => (0.0, x, c),
            4 => (x, 0.0, c),
            _ => (c, 0.0, x),
        };
        let m = l - c / 2.0;
        Color { r: r + m, g: g + m, b: b + m, a: 1.0 }
    }
    pub fn hex(self) -> String {
        let q = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        format!("#{:02x}{:02x}{:02x}", q(self.r), q(self.g), q(self.b))
    }
    /// 0xRRGGBB.
    pub fn number(self) -> u32 {
        let q = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u32;
        q(self.r) << 16 | q(self.g) << 8 | q(self.b)
    }
    pub fn rgb_text(self) -> String {
        let q = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        format!("rgb({}, {}, {})", q(self.r), q(self.g), q(self.b))
    }
    pub fn hsl_text(self) -> String {
        let (h, s, l) = self.hsl();
        // 359.6 rounds up to the start of the circle.
        format!("hsl({}, {}%, {}%)", h.round() as u32 % 360, (s * 100.0).round(), (l * 100.0).round())
    }
    /// A color the way people write it: `#rgb`, `#rrggbb`, `rgb(…)` or `hsl(…)`, and nothing else around it.
    pub fn read(s: &str) -> Option<Color> {
        if let Some(h) = s.strip_prefix('#') {
            let v = u32::from_str_radix(h, 16).ok().filter(|_| h.bytes().all(|b| b.is_ascii_hexdigit()))?;
            return match h.len() {
                3 => Some(rgb(((v >> 8 & 15) * 0x110000) | ((v >> 4 & 15) * 0x1100) | ((v & 15) * 0x11))),
                6 => Some(rgb(v)),
                _ => None,
            };
        }
        let low = s.to_ascii_lowercase();
        let (name, rest) = low.strip_suffix(')')?.split_once('(')?;
        let parts: Vec<&str> = rest.split([',', ' ']).filter(|p| !p.is_empty()).collect();
        // `rgb(100%, 0%, 0%)`: all of them, or none.
        let percent = name == "rgb" && parts.iter().any(|p| p.ends_with('%'));
        if percent && !parts.iter().all(|p| p.ends_with('%')) {
            return None;
        }
        let n: Vec<f32> = parts.iter().map(|p| Some(p.trim_end_matches('%').parse::<f32>().ok()? * if percent { 2.55 } else { 1.0 })).collect::<Option<_>>()?;
        match (name, &n[..]) {
            ("rgb", [r, g, b]) if n.iter().all(|v| (0.0..=255.01).contains(v)) => Some(Color { r: (r / 255.0).min(1.0), g: (g / 255.0).min(1.0), b: (b / 255.0).min(1.0), a: 1.0 }),
            ("hsl", [h, s, l]) if (0.0..=360.0).contains(h) && [s, l].iter().all(|v| (0.0..=100.0).contains(*v)) => Some(Color::from_hsl(*h, s / 100.0, l / 100.0)),
            _ => None,
        }
    }
    pub fn parse(s: &str) -> Option<Color> {
        let h = s.trim().trim_start_matches('#');
        (h.len() == 6).then(|| u32::from_str_radix(h, 16).ok()).flatten().map(rgb)
    }
}

/// The hue covering the most of an image, weighted towards colours that read as colours.
/// `None` for a grey image.
pub fn accent(rgba: &[u8]) -> Option<Color> {
    accent_colors(rgba.as_chunks::<4>().0.iter().filter(|p| p[3] > 128).map(|p| Color { r: p[0] as f32 / 255.0, g: p[1] as f32 / 255.0, b: p[2] as f32 / 255.0, a: 1.0 }))
}

/// Same as `accent`, for premultiplied BGRA pixels.
pub fn accent_bgra(bgra: &[u8]) -> Option<Color> {
    accent_colors(bgra.as_chunks::<4>().0.iter().filter(|p| p[3] > 128).map(|p| {
        let a = p[3] as f32;
        Color { r: (p[2] as f32 / a).min(1.0), g: (p[1] as f32 / a).min(1.0), b: (p[0] as f32 / a).min(1.0), a: 1.0 }
    }))
}

fn accent_colors(pixels: impl Iterator<Item = Color>) -> Option<Color> {
    let mut w = [0f32; 36];
    let mut sum = [(0f32, 0f32, 0f32); 36];
    let mut n = 0f32;
    for c in pixels {
        let (h, s, l) = c.hsl();
        n += 1.0;
        let k = s * (1.0 - (2.0 * l - 1.0).abs()).powf(0.7);
        if k < 0.06 {
            continue;
        }
        let i = (h / 10.0) as usize % 36;
        w[i] += k;
        sum[i].0 += c.r * k;
        sum[i].1 += c.g * k;
        sum[i].2 += c.b * k;
    }
    let smooth = |i: usize| w[i] + 0.6 * (w[(i + 1) % 36] + w[(i + 35) % 36]);
    let i = (0..36).max_by(|&a, &b| smooth(a).total_cmp(&smooth(b)))?;
    if w[i] < n * 0.004 || w[i] == 0.0 {
        return None;
    }
    let c = Color { r: sum[i].0 / w[i], g: sum[i].1 / w[i], b: sum[i].2 / w[i], a: 1.0 };
    Some(vivid(c))
}

/// Same hue, in the range where it works as an accent on dark and light glass.
pub fn vivid(c: Color) -> Color {
    let (h, s, l) = c.hsl();
    let mut out = Color::from_hsl(h, s.clamp(0.55, 0.85), l.clamp(0.58, 0.68));
    // Blues and violets look darker than their lightness says.
    for _ in 0..8 {
        if out.contrast(rgb(0x131318)) >= 5.0 {
            break;
        }
        out = out.mix(Color::WHITE, 0.08);
    }
    out
}

/// The colors of a Windows contrast theme.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Contrast {
    pub window: Color,
    pub text: Color,
    pub highlight: Color,
    pub highlight_text: Color,
    pub link: Color,
}

impl Contrast {
    pub fn is_dark(&self) -> bool {
        self.window.luminance() < self.text.luminance()
    }
    /// The highlight and what is written on it. Handmade themes can have one that disappears into the background.
    pub fn accent(&self) -> (Color, Color) {
        if self.highlight.contrast(self.window) >= 3.0 {
            (self.highlight, self.highlight_text)
        } else {
            (self.text, self.window)
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    pub dark: bool,
    pub text: Color,
    pub dim: Color,
    pub faint: Color,
    pub card: Color,
    /// Buttons and the empty part of sliders, rings and switches.
    pub track: Color,
    /// What fields and pickers sit in, and what lies on top there: the chosen item.
    pub well: Color,
    pub raised: Color,
    /// Under the pointer.
    pub glow: Color,
    pub line: Color,
    pub accent: Color,
    pub on_accent: Color,
    /// Glass tint, top and bottom.
    pub tint: (Color, Color),
    /// The opaque fallback when Windows' transparency effects are off.
    pub solid: Color,
    pub rim: Color,
    pub good: Color,
    pub warn: Color,
    pub bad: Color,
    /// The colors come from a contrast theme: nothing else may color what must be read.
    pub is_contrast: bool,
}

/// The colors of a store theme, over the usual palette.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    pub accent: Color,
    /// Top and bottom of the glass.
    pub tint: Option<(Color, Color)>,
    /// How much of the tint, up to 1.
    pub strength: f32,
}

thread_local! {
    static LOOK: Cell<Option<Look>> = const { Cell::new(None) };
}

impl Look {
    /// For everything painted by this thread from now on.
    pub fn wear(look: Option<Look>) {
        LOOK.set(look);
    }
    pub fn worn() -> Option<Look> {
        LOOK.get()
    }
}

impl Palette {
    /// The text color stays Doca's: only the glass and the accent change, and the accent only as far as it can be seen.
    pub fn dressed(self, l: Look) -> Self {
        if self.is_contrast {
            return self;
        }
        let toward = if self.dark { Color::WHITE } else { Color::BLACK };
        let k = l.strength.clamp(0.0, 1.0);
        let tints = |c: Color, t: Color| c.mix(t.alpha(c.a), k);
        let tint = l.tint.map_or(self.tint, |(a, b)| (tints(self.tint.0, a), tints(self.tint.1, b)));
        let mut solid = l.tint.map_or(self.solid, |(a, _)| tints(self.solid, a));
        // A tint in the middle of the scale would leave no room for any text.
        while self.text.contrast(solid) < 7.0 {
            solid = solid.mix(if self.dark { Color::BLACK } else { Color::WHITE }, 0.07);
        }
        let mut accent = l.accent.alpha(1.0);
        while accent.contrast(solid) < 3.6 {
            accent = accent.mix(toward, 0.07);
        }
        let on_accent = [Color::WHITE, rgb(0x101014)].into_iter().find(|c| c.contrast(accent) >= 4.5).unwrap_or(Color::BLACK);
        // Over the worst wallpaper, as readable as Doca's own glass of the same thickness, or enough.
        let worst = if self.dark { Color::WHITE } else { Color::BLACK };
        let reads = |c: Color| self.text.contrast(worst.mix(c.alpha(1.0), c.a));
        let clear = |c: Color, own: Color| {
            let mut c = c;
            let least = reads(own).min(4.5);
            while self.text.contrast(c.alpha(1.0)) < 7.0 || reads(c) < least {
                c = c.mix(if self.dark { Color::BLACK } else { Color::WHITE }.alpha(c.a), 0.07);
            }
            c
        };
        Self { accent, on_accent, tint: (clear(tint.0, self.tint.0), clear(tint.1, self.tint.1)), solid, ..self }
    }
    pub fn new(dark: bool, accent: Color, strength: f32) -> Self {
        let (h, _, _) = accent.hsl();
        let strength = strength.clamp(0.3, 0.95);
        let on_accent = if accent.contrast(rgb(0x101014)) >= accent.contrast(Color::WHITE) { rgb(0x101014) } else { Color::WHITE };
        if dark {
            let base = Color::from_hsl(h, 0.16, 0.075);
            let deep = Color::from_hsl(h, 0.20, 0.055);
            Self {
                dark,
                text: rgb(0xf6f6f8),
                dim: Color::WHITE.alpha(0.66),
                faint: Color::WHITE.alpha(0.42),
                card: Color::WHITE.alpha(0.065),
                track: Color::WHITE.alpha(0.12),
                well: Color::WHITE.alpha(0.065),
                raised: Color::WHITE.alpha(0.17),
                glow: Color::WHITE.alpha(0.065),
                line: Color::WHITE.alpha(0.09),
                accent,
                on_accent,
                tint: (base.alpha(strength), deep.alpha((strength + 0.08).min(0.97))),
                solid: Color::from_hsl(h, 0.10, 0.09),
                rim: Color::WHITE.alpha(0.16),
                good: rgb(0x4ade80),
                warn: rgb(0xfbbf24),
                bad: rgb(0xf87171),
                is_contrast: false,
            }
        } else {
            // White glass needs more body than black, or a dark wallpaper makes it look dirty.
            let strength = 1.0 - (1.0 - strength) * 0.62;
            let base = Color::from_hsl(h, 0.30, 0.97);
            let mut accent = accent;
            while accent.contrast(Color::WHITE) < 4.5 {
                accent = accent.mix(Color::BLACK, 0.06);
            }
            Self {
                dark,
                text: rgb(0x16161a),
                dim: Color::BLACK.alpha(0.62),
                faint: Color::BLACK.alpha(0.44),
                card: Color::WHITE.alpha(0.46),
                track: Color::BLACK.alpha(0.08),
                well: Color::BLACK.alpha(0.055),
                raised: Color::WHITE.alpha(0.88),
                glow: Color::BLACK.alpha(0.045),
                line: Color::BLACK.alpha(0.08),
                accent,
                on_accent: Color::WHITE,
                tint: (base.alpha(strength), base.mix(Color::from_hsl(h, 0.35, 0.9), 0.6).alpha((strength + 0.06).min(0.97))),
                solid: Color::from_hsl(h, 0.16, 0.95),
                rim: Color::WHITE.alpha(0.7),
                good: rgb(0x16a34a),
                warn: rgb(0xb45309),
                bad: rgb(0xdc2626),
                is_contrast: false,
            }
        }
    }
    /// The usual colors, dressed in the store theme in use, or the contrast theme's when one is on.
    pub fn under(theme: Option<Contrast>, dark: bool, accent: Color, strength: f32) -> Self {
        match theme {
            Some(c) => Self::contrast(c),
            None => {
                let p = Self::new(dark, accent, strength);
                Look::worn().map_or(p, |l| p.dressed(l))
            }
        }
    }
    /// Only the theme's colors, and nothing that lets the desktop through.
    pub fn contrast(c: Contrast) -> Self {
        let (accent, on_accent) = c.accent();
        let warn = if c.link.contrast(c.window) >= 4.5 { c.link } else { c.text };
        // On a theme with little contrast of its own, not even this fits under the text.
        let track = Some(c.window.mix(c.text, 0.25)).filter(|t| c.text.contrast(*t) >= 4.5).unwrap_or(c.window);
        Self {
            dark: c.is_dark(),
            text: c.text,
            dim: c.text,
            faint: c.text,
            card: c.window,
            track,
            well: c.window,
            raised: track,
            glow: accent.alpha(0.3),
            line: c.text,
            accent,
            on_accent,
            tint: (c.window, c.window),
            solid: c.window,
            rim: c.text,
            good: c.text,
            warn,
            bad: warn,
            is_contrast: true,
        }
    }
    /// The text color, softer when no contrast theme is on.
    pub fn soft(&self, a: f32) -> Color {
        if self.is_contrast {
            self.text
        } else {
            self.text.alpha(a)
        }
    }
    /// The knob of a slider or switch, over the track.
    pub fn knob(&self) -> Color {
        if self.is_contrast {
            self.text
        } else {
            Color::WHITE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_contrast_theme_stays_readable() {
        let theme = |[window, text, highlight, highlight_text, link]: [u32; 5]| Contrast {
            window: rgb(window),
            text: rgb(text),
            highlight: rgb(highlight),
            highlight_text: rgb(highlight_text),
            link: rgb(link),
        };
        // The four that come with Windows 11.
        for t in [
            [0x2d3236, 0xffffff, 0xa1bfde, 0x212d3b, 0x70ebde],
            [0x000000, 0xffffff, 0xd6b4fd, 0x2b2b2b, 0x8080ff],
            [0x202020, 0xffffff, 0x8ee3f0, 0x263b50, 0x75e9fc],
            [0xfffaef, 0x3d3d3d, 0x903909, 0xfff5e3, 0x1c5e75],
        ] {
            let p = Palette::contrast(theme(t));
            assert_eq!((p.text, p.solid, p.accent, p.dark), (rgb(t[1]), rgb(t[0]), rgb(t[2]), t[0] < 0x808080));
            for ink in [p.text, p.dim, p.faint, p.good, p.warn, p.bad] {
                assert!(ink.contrast(p.solid) >= 4.5, "{t:x?}: {}", ink.contrast(p.solid));
            }
            assert!(p.text.contrast(p.track) >= 4.5 && p.on_accent.contrast(p.accent) >= 4.5 && p.knob().contrast(p.track) >= 3.0, "{t:x?}");
            assert!([p.tint.0, p.tint.1, p.rim, p.card, p.track].iter().all(|c| c.a == 1.0), "nothing shows through");
        }
        // One made by hand, with a highlight and links nobody could see.
        let p = Palette::contrast(theme([0x000000, 0xffffff, 0x101010, 0x202020, 0x000033]));
        assert_eq!((p.accent, p.on_accent, p.warn), (Color::WHITE, Color::BLACK, Color::WHITE));
        // Gray on black: the background of the controls doesn't take what little contrast there is.
        let p = Palette::contrast(theme([0x000000, 0x808080, 0xffffff, 0x000000, 0xffffff]));
        assert!(p.text.contrast(p.track) >= 4.5 && p.text.contrast(p.raised) >= 4.5);
    }
    #[test]
    fn reads_a_written_color_and_writes_it_back() {
        let c = Color::read("#3A7BFF").unwrap();
        assert_eq!((c.hex(), c.rgb_text(), c.hsl_text()), ("#3a7bff".into(), "rgb(58, 123, 255)".into(), "hsl(220, 100%, 61%)".into()));
        assert_eq!(Color::read("#f0a"), Some(rgb(0xff00aa)));
        assert_eq!(Color::read("rgb(58 123 255)").map(Color::hex), Some("#3a7bff".into()));
        assert_eq!(Color::read("rgb(100%, 0%, 0%)").map(Color::hex), Some("#ff0000".into()));
        assert_eq!(Color::read("rgb(100%, 0, 0)"), None);
        assert_eq!(Color::read("hsl(120, 100%, 50%)").map(Color::hex), Some("#00ff00".into()));
        for s in ["3a7bff", "#12", "#+12345", "#1234567", "rgb(1, 2)", "rgb(300, 0, 0)", "hsl(1, 2, 3", "calc(1, 2, 3)", "#ação", ""] {
            assert_eq!(Color::read(s), None, "{s}");
        }
    }

    #[test]
    fn hsl_round_trip() {
        for c in [0x336699, 0xffcc00, 0x10ff80, 0x7f7f7f, 0xd76689] {
            let (h, s, l) = rgb(c).hsl();
            assert_eq!(Color::from_hsl(h, s, l).hex(), rgb(c).hex());
        }
    }
    #[test]
    fn accent_follows_the_image() {
        let img = |hex: u32, n: usize| [(hex >> 16) as u8, (hex >> 8) as u8, hex as u8, 255].repeat(n);
        let mut px = img(0x808080, 600);
        px.extend(img(0xd05070, 300));
        px.extend(img(0x3060c0, 100));
        let (h, ..) = accent(&px).unwrap().hsl();
        assert!(!(20.0..=330.0).contains(&h), "{h}");
        assert_eq!(accent(&img(0x404040, 100)), None);
        assert_eq!(accent(&[]), None);
        // Premultiplied BGRA: pure red at ~78% alpha must still read as red, not blue.
        let red_bgra = [0, 0, 180, 200].repeat(100);
        let (h, ..) = accent_bgra(&red_bgra).unwrap().hsl();
        assert!(h < 15.0 || h > 345.0, "{h}");
        assert_eq!(accent_bgra(&[80, 80, 80, 255].repeat(100)), None);
    }
    #[test]
    fn text_stays_readable_with_any_theme() {
        // Over the whitest and the blackest wallpaper, with frosted glass.
        let over = |c: Color, below: Color| below.mix(c.alpha(1.0), c.a);
        for h in (0..360).step_by(5) {
            for (s, l) in [(1.0, 0.5), (0.9, 0.2), (0.6, 0.85), (0.0, 0.5), (0.0, 0.0), (0.0, 1.0)] {
                for dark in [true, false] {
                    for strength in [0.0, 0.45, 0.9] {
                        let c = Color::from_hsl(h as f32, s, l);
                        let p = Palette::new(dark, rgb(0x5b7cfa), if dark { 0.84 } else { 0.80 }).dressed(Look { accent: c, tint: Some((c, c)), strength });
                        let what = format!("{} dark {dark} {strength}", c.hex());
                        assert!(p.on_accent.contrast(p.accent) >= 4.5 && p.accent.contrast(p.solid) >= 3.5, "{what}");
                        for below in [Color::WHITE, Color::BLACK] {
                            assert!([p.tint.0, p.tint.1].iter().all(|t| p.text.contrast(over(*t, below)) >= 4.5), "{what}");
                        }
                        assert!(p.text.contrast(p.solid) >= 6.9, "{what}");
                    }
                }
            }
        }
    }
    #[test]
    fn a_theme_never_reads_worse_than_doca_on_thin_glass() {
        let over = |c: Color, below: Color| below.mix(c.alpha(1.0), c.a);
        for (dark, below) in [(true, Color::WHITE), (false, Color::BLACK)] {
            for strength in [0.3, 0.46, 0.6, 0.84] {
                let plain = Palette::new(dark, rgb(0x5b7cfa), strength);
                for h in (0..360).step_by(20) {
                    let c = Color::from_hsl(h as f32, 0.6, 0.5);
                    let p = plain.dressed(Look { accent: c, tint: Some((c, c)), strength: 0.9 });
                    for (t, was) in [(p.tint.0, plain.tint.0), (p.tint.1, plain.tint.1)] {
                        let least = p.text.contrast(over(was, below)).min(4.5);
                        assert!(p.text.contrast(over(t, below)) >= least, "{} dark {dark} {strength}", c.hex());
                    }
                }
            }
        }
    }
    #[test]
    fn contrast_theme_ignores_the_look() {
        let c = Contrast { window: rgb(0), text: rgb(0xffffff), highlight: rgb(0xd6b4fd), highlight_text: rgb(0x2b2b2b), link: rgb(0x8080ff) };
        let usual = Palette::under(None, true, rgb(0x5b7cfa), 0.5);
        Look::wear(Some(Look { accent: rgb(0xdc1f3a), tint: None, strength: 0.0 }));
        assert_eq!(Palette::under(Some(c), true, rgb(0x5b7cfa), 0.5), Palette::contrast(c));
        assert_ne!(Palette::under(None, true, rgb(0x5b7cfa), 0.5).accent, usual.accent);
        Look::wear(None);
        assert_eq!(Palette::under(None, true, rgb(0x5b7cfa), 0.5), usual);
    }
    #[test]
    fn text_is_readable_on_every_accent() {
        for h in (0..360).step_by(15) {
            for dark in [true, false] {
                let p = Palette::new(dark, vivid(Color::from_hsl(h as f32, 0.9, 0.4)), 0.7);
                assert!(p.text.contrast(p.solid) > 7.0);
                assert!(p.on_accent.contrast(p.accent) > 3.0, "hue {h} dark {dark}: {}", p.on_accent.contrast(p.accent));
            }
        }
    }
}
