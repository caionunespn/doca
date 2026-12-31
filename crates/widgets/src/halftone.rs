//! The texture of dots: an ordered dither with the four by four Bayer matrix, in five shades of the accent.
use smooth_shapes::color::{Color, Palette};

const BAYER: [u8; 16] = [0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5];

fn threshold(x: u32, y: u32) -> f32 {
    (f32::from(BAYER[((y & 3) * 4 + (x & 3)) as usize]) + 0.5) / 16.0
}

/// The shade of one dot, or none below the first.
pub fn tone(level: f32, x: u32, y: u32, ramp: &[Color; 5]) -> Option<Color> {
    let v = level * 5.0 + threshold(x, y) - 1.0;
    (v >= 0.0).then(|| ramp[(v as usize).min(4)])
}

/// Dots as premultiplied BGRA, ready for a bitmap.
pub struct Dots {
    pub w: u32,
    pub h: u32,
    pub bgra: Vec<u8>,
}
impl Dots {
    fn new(w: u32, h: u32, at: impl Fn(u32, u32) -> Option<Color>) -> Dots {
        let bytes = |c: Color| [c.b * c.a, c.g * c.a, c.r * c.a, c.a].map(|v| (v * 255.0).round() as u8);
        Dots { w, h, bgra: (0..h).flat_map(|y| (0..w).map(move |x| (x, y))).flat_map(|(x, y)| at(x, y).map_or([0; 4], bytes)).collect() }
    }
}

pub struct Shades {
    /// From what is nearly the glass to what stands out most.
    pub ramp: [Color; 5],
    /// Top and bottom of the big numbers.
    pub digits: (Color, Color),
    track: Color,
}

impl Shades {
    pub fn new(p: &Palette) -> Shades {
        let (toward, away) = if p.dark { (Color::WHITE, Color::BLACK) } else { (Color::BLACK, Color::WHITE) };
        // A dot that has to be read, against the glass.
        let seen = |mut c: Color, least: f32| {
            for _ in 0..40 {
                if c.contrast(p.solid) >= least {
                    break;
                }
                c = c.mix(toward, 0.08);
            }
            c
        };
        let a = p.accent.alpha(1.0);
        Shades {
            ramp: [a.mix(away, 0.55), a.mix(away, 0.28), seen(a, 3.0), seen(a.mix(toward, 0.35), 3.0), seen(a.mix(toward, 0.7), 4.5)],
            digits: (seen(a.mix(toward, 0.85), 4.5), seen(a, 3.2)),
            track: p.text.alpha(0.22),
        }
    }

    /// The alpha of the number turns into dots of the two shades, brighter at the top.
    pub fn digits(&self, w: u32, h: u32, alpha: &[u8]) -> Dots {
        let used = |y: &u32| alpha[(y * w) as usize..((y + 1) * w) as usize].iter().any(|a| *a >= 120);
        let (top, bottom) = ((0..h).find(used).unwrap_or(0), (0..h).rev().find(used).unwrap_or(h));
        let tall = bottom.saturating_sub(top).max(1) as f32;
        Dots::new(w, h, |x, y| {
            let level = 1.25 - y.saturating_sub(top) as f32 / tall * 1.35;
            (alpha[(y * w + x) as usize] >= 120).then_some(if level > threshold(x, y) { self.digits.0 } else { self.digits.1 })
        })
    }

    pub fn ring(&self, n: u32, value: f32) -> Dots {
        let (middle, thick) = ((n as f32 - 1.0) / 2.0, (n as f32 / 8.0).max(2.0));
        Dots::new(n, n, |x, y| {
            let (dx, dy) = (x as f32 - middle, y as f32 - middle);
            let far = dx.hypot(dy);
            if far > middle || far < middle - thick {
                return None;
            }
            let turn = (dx.atan2(-dy) / std::f32::consts::TAU + 1.0) % 1.0;
            if turn > value || value <= 0.0 {
                return ((x + y) % 4 == 0 && y % 2 == 0).then_some(self.track);
            }
            tone(0.44 + 0.42 * turn / value, x, y, &self.ramp).or(Some(self.ramp[1]))
        })
    }

    pub fn bar(&self, w: u32, h: u32, value: f32) -> Dots {
        let n = (w as f32 * value).round();
        Dots::new(w, h, |x, y| if (x as f32) < n { tone(0.42 + 0.42 * x as f32 / n, x, y, &self.ramp).or(Some(self.ramp[1])) } else { ((x + y) % 3 == 0).then_some(self.track) })
    }

    /// A picture in the five shades, from premultiplied BGRA.
    pub fn picture(&self, n: u32, (w, h): (u32, u32), bgra: &[u8], glass: Color) -> Dots {
        Dots::new(n, n, |x, y| {
            let side = w.min(h);
            let (px, py) = ((w - side) / 2 + x * side / n, (h - side) / 2 + y * side / n);
            let i = ((py * w + px) * 4) as usize;
            let [b, g, r] = [0, 1, 2].map(|c| f32::from(bgra[i + c]) / 255.0);
            let light = (Color { r, g, b, a: 1.0 }).luminance().powf(0.55);
            tone(light * 0.98, x, y, &self.ramp).or(Some(glass.alpha(1.0)))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use smooth_shapes::color::rgb;

    #[test]
    fn halftone_keeps_the_digits_readable() {
        for dark in [true, false] {
            for h in (0..360).step_by(10) {
                let p = Palette::new(dark, Color::from_hsl(h as f32, 0.8, 0.3), 0.8);
                let s = Shades::new(&p);
                assert!([s.digits.0, s.digits.1].iter().all(|c| c.contrast(p.solid) >= 3.0), "{h} {dark}");
            }
        }
    }

    #[test]
    fn more_light_gives_more_dots() {
        let ramp = [rgb(0xffffff); 5];
        let count = |l: f32| (0..256).filter(|i| tone(l, i % 16, i / 16, &ramp).is_some()).count();
        let v: Vec<_> = (0..=10).map(|i| count(i as f32 / 10.0)).collect();
        assert!(v.windows(2).all(|p| p[0] <= p[1]), "{v:?}");
        assert_eq!((v[0], v[10]), (0, 256));
    }

    #[test]
    fn ring_and_bar_fill_with_the_value() {
        let s = Shades::new(&Palette::new(true, rgb(0xdc1f3a), 0.8));
        let solid = |d: Dots| d.bgra.chunks(4).filter(|p| p[3] == 255).count();
        assert_eq!((solid(s.ring(56, 0.0)), solid(s.bar(100, 3, 0.0)), solid(s.bar(100, 3, 0.5)), solid(s.bar(100, 3, 1.0))), (0, 0, 150, 300));
        assert!(solid(s.ring(56, 0.3)) < solid(s.ring(56, 0.9)));
    }
}
