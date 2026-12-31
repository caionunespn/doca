use crate::data::Data;
use crate::draw::{paint, Style};
use crate::layout::{area, place, Asks, Placing, What};
use crate::models;
use doca_store::Package;
use doca_types::*;
use smooth_compose::Gfx;
use smooth_shapes::color::{rgb, Palette};
use std::collections::BTreeMap;

fn spec(p: &Package) -> &WidgetSpec {
    match &p.content {
        Content::Widget(w) => w,
        _ => panic!("not a widget"),
    }
}

/// Every model in every form, lying and standing, with its options on and off.
fn every(data: &Data, notes: &str, mut see: impl FnMut(&str, (f32, f32), Vec<Placing>)) {
    let letters = Gfx::fonts().unwrap();
    let measure = |s: &str, size: f32, weight: u16| letters.measure(s, size, weight, None);
    for p in models::all() {
        let w = spec(&p);
        for (form, upright, on) in [&w.compact, &w.full].into_iter().flat_map(|f| [(f, false), (f, true)]).flat_map(|(f, u)| [(f, u, false), (f, u, true)]) {
            let chosen: BTreeMap<_, _> = w.options.iter().map(|o| (o.id.clone(), on)).collect();
            let v = place(&Asks { form, options: &w.options, chosen: &chosen, upright, notes }, data, &measure);
            see(&format!("{} {:?} upright {upright} on {on}", p.info.id, form.size), area(form.size, upright), v);
        }
    }
}

fn empty() -> Data {
    let mut d = Data::sample();
    (d.status.battery, d.music, d.devices) = (None, None, vec![]);
    d.history = Default::default();
    d
}
fn long() -> Data {
    let mut d = Data::sample();
    let m = d.music.as_mut().unwrap();
    (m.title, m.artist) = ("W".repeat(500), "موسيقى ".repeat(60));
    d.status.hour = "12:32 PM".into();
    d.status.battery = Some(Battery { charge: 1.0, charging: true });
    d.devices = (0..12).map(|i| (format!("Aparelho de nome bem comprido {i}"), 100)).collect();
    d
}

#[test]
fn models_pass_the_store_rules() {
    let v = models::all();
    assert_eq!(v.iter().map(|p| p.info.id.as_str()).collect::<Vec<_>>(), ["clock", "calendar", "music", "battery", "usage", "notes"]);
    for p in v {
        assert_eq!(Package::read(&p.write().unwrap()), Ok(p));
    }
}

#[test]
fn nothing_leaves_the_card() {
    for d in [Data::sample(), empty(), long()] {
        every(&d, &"linha comprida de texto ".repeat(80), |what, (w, h), v| {
            assert!(!v.is_empty(), "{what}");
            for p in &v {
                let a = p.at;
                assert!(a.x >= 11.9 && a.y >= 11.9 && a.right() <= w - 11.9 && a.bottom() <= h - 11.9, "{what}: {p:?}");
            }
        });
    }
}

#[test]
fn nothing_covers_anything() {
    for d in [Data::sample(), empty(), long()] {
        every(&d, "", |what, _, v| {
            for (i, a) in v.iter().enumerate() {
                for b in &v[i + 1..] {
                    // The number inside the ring.
                    if matches!((&a.what, &b.what), (What::Ring(_), What::Text { centered: true, .. })) && a.at.contains(b.at.cx(), b.at.cy()) {
                        continue;
                    }
                    let (w, h) = (a.at.right().min(b.at.right()) - a.at.x.max(b.at.x), a.at.bottom().min(b.at.bottom()) - a.at.y.max(b.at.y));
                    assert!(w < 0.6 || h < 0.6, "{what}: {a:?} {b:?}");
                }
            }
        });
    }
}

#[test]
fn the_numbers_show_whole() {
    let letters = Gfx::fonts().unwrap();
    for d in [Data::sample(), long()] {
        every(&d, "", |what, _, v| {
            for p in &v {
                if let What::Text { text, size, strong, .. } = &p.what {
                    if text.chars().any(char::is_numeric) && text.len() < 12 {
                        let w = letters.measure(text, *size, crate::layout::weight(*strong), None).0;
                        assert!(w <= p.at.w + 1.0 && *size >= 11.0, "{what}: {text} has {} and needs {w}", p.at.w);
                    }
                }
            }
        });
    }
}

#[test]
fn long_or_missing_text_keeps_the_buttons() {
    let buttons = |d: &Data| {
        let mut all = vec![];
        every(d, "", |what, _, v| all.extend(v.iter().filter(|p| matches!(p.what, What::Button { .. })).map(|p| (what.to_string(), p.at))));
        all
    };
    let usual = buttons(&Data::sample());
    // Two lying and three standing in the compact one, three either way in the full one, with the cover and without.
    assert_eq!(usual.len(), 22);
    assert_eq!(buttons(&long()), usual);
    assert_eq!(buttons(&empty()), usual);
}

#[test]
fn standing_battery_leaves_room_for_the_devices() {
    every(&Data::sample(), "", |what, _, v| {
        if let Some(p) = v.iter().find(|p| matches!(p.what, What::Devices(_))) {
            assert!(p.at.h >= 78.0, "{what}: {:?}", p.at);
        }
    });
}

#[test]
fn missing_data_shows_a_calm_blank() {
    let mut said = vec![];
    every(&empty(), "", |_, _, v| said.extend(v.into_iter().filter_map(|p| if let What::Text { text, size, .. } = p.what { Some((text, size)) } else { None })));
    for wanted in ["Sem bateria", "Nada tocando"] {
        let sizes: Vec<_> = said.iter().filter(|s| s.0 == wanted).map(|s| s.1).collect();
        assert!(!sizes.is_empty() && sizes.iter().all(|s| *s <= 13.0), "{wanted} {sizes:?}");
    }
    assert!(said.iter().all(|s| !s.0.contains('{')));
}

#[test]
fn only_what_changed_is_different() {
    let ids = |a: &Data, b: &Data| {
        let (mut x, mut y) = (vec![], vec![]);
        every(a, "", |what, _, v| x.push((what.to_string(), v)));
        every(b, "", |what, _, v| y.push((what.to_string(), v)));
        let mut v: Vec<_> = x.into_iter().zip(y).filter(|(a, b)| a.1 != b.1).map(|(a, _)| a.0.split(' ').next().unwrap().to_string()).collect();
        v.dedup();
        v
    };
    let mut a = Data::sample();
    a.music.as_mut().unwrap().playing = false;
    let mut b = a.clone();
    b.status.usage.processor = 0.9;
    assert_eq!(ids(&a, &b), ["usage"]);
    let mut b = a.clone();
    b.status.hour = "14:33".into();
    assert_eq!(ids(&a, &b), ["clock"]);
}

/// `DOCA_PHOTOS=folder cargo test -p doca-widgets pictures`: the models as they show, for looking at.
#[test]
fn pictures_of_every_model() {
    use windows::Win32::System::WinRT::*;
    let _queue =
        unsafe { CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA }) }
            .unwrap();
    let gfx = Gfx::new().unwrap();
    let k = 1.5;
    let look = smooth_shapes::color::Look { accent: rgb(0xdc1f3a), tint: Some((rgb(0x0c0c0c), rgb(0x0c0c0c))), strength: 0.9 };
    let palettes = [
        ("escuro", Palette::new(true, rgb(0x5b7cfa), 0.8), Texture::Smooth),
        ("claro", Palette::new(false, rgb(0x5b7cfa), 0.8), Texture::Smooth),
        ("dots", Palette::new(true, rgb(0xdc1f3a), 0.8).dressed(look), Texture::Dots),
    ];
    for (name, p, texture) in palettes {
        let mut v = vec![];
        every(&Data::sample(), "Antes de sair\nFechar a revisão da loja\nLigar para a Ana às 18h\nComprar gelo", |what, size, places| {
            if what.ends_with("on true") {
                v.push((size, places));
            }
        });
        // In rows, up to 1100 wide.
        let (mut x, mut y, mut high, mut spots) = (12.0f32, 12.0f32, 0.0f32, vec![]);
        for ((w, h), _) in &v {
            if x + w > 1100.0 {
                (x, y, high) = (12.0, y + high + 12.0, 0.0);
            }
            spots.push((x, y));
            (x, high) = (x + w + 12.0, high.max(*h));
        }
        let (w, h) = ((1100.0 * k) as u32, ((y + high + 12.0) * k) as u32);
        let bgra = gfx
            .offscreen(w, h, k, |q| {
                q.fill(q.area(), 0.0, if p.dark { rgb(0x3a4152) } else { rgb(0xb9c4d6) });
                for ((size, places), at) in v.iter().zip(&spots) {
                    let r = smooth_shapes::rect(at.0, at.1, size.0, size.1);
                    q.fill(r, if texture == Texture::Dots { 3.0 } else { 22.0 }, p.solid);
                    q.inner(r, |q| paint(q, places, &Style { p: &p, texture, round: if texture == Texture::Dots { 0.0 } else { 1.0 } }, None));
                }
            })
            .unwrap();
        assert!(bgra.chunks(4).any(|c| c[..3] != bgra[..3]));
        if let Ok(folder) = std::env::var("DOCA_PHOTOS") {
            let file = std::path::Path::new(&folder).join(format!("{name}.bmp"));
            let mut out = vec![0u8; 54];
            out[..2].copy_from_slice(b"BM");
            out[2..6].copy_from_slice(&(54 + bgra.len() as u32).to_le_bytes());
            out[10] = 54;
            out[14] = 40;
            out[18..22].copy_from_slice(&(w as i32).to_le_bytes());
            out[22..26].copy_from_slice(&(-(h as i32)).to_le_bytes());
            (out[26], out[28]) = (1, 32);
            out.extend_from_slice(&bgra);
            std::fs::write(file, out).unwrap();
        }
    }
    crate::draw::drop_cover();
}
