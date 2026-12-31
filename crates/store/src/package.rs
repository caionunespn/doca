//! A `.doca` file: a line with the header's length, the header in JSON, and the pictures one after the other.
use crate::{image, item, Refused};
use doca_types::{Content, ItemInfo};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

const MARK: &str = "DOCA1 ";
pub const TOTAL: usize = 8 << 20;
const HEADER: usize = 64 << 10;
const PICTURES: usize = 65;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Package {
    pub info: ItemInfo,
    pub content: Content,
    pub images: BTreeMap<String, Vec<u8>>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Header {
    item: ItemInfo,
    #[serde(rename = "content")]
    content: Content,
    #[serde(rename = "images", default)]
    pictures: Vec<Picture>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Picture {
    #[serde(rename = "name")]
    name: String,
    #[serde(rename = "size")]
    size: usize,
}

impl Package {
    pub fn read(bytes: &[u8]) -> Result<Package, Refused> {
        if bytes.len() > TOTAL {
            return Err(Refused::TooBig);
        }
        let from = bytes.strip_prefix(MARK.as_bytes()).ok_or(Refused::NotOne)?;
        // Twenty digits hold any length; without a line end by then, it isn't one of ours.
        let end = from.iter().take(21).position(|b| *b == b'\n').ok_or(Refused::NotOne)?;
        let digits = std::str::from_utf8(&from[..end]).ok().filter(|d| d.bytes().all(|b| b.is_ascii_digit()));
        let size: usize = digits.and_then(|d| d.parse().ok()).ok_or(Refused::NotOne)?;
        if size > HEADER {
            return Err(Refused::TooBig);
        }
        let (header, mut rest) = from[end + 1..].split_at_checked(size).ok_or(Refused::NotOne)?;
        let header: Header = serde_json::from_slice(header).map_err(|e| Refused::Header(e.to_string()))?;
        if header.pictures.len() > PICTURES {
            return Err(Refused::TooBig);
        }
        let mut images = BTreeMap::new();
        for p in header.pictures {
            let (b, after) = rest.split_at_checked(p.size).ok_or(Refused::NotOne)?;
            rest = after;
            if images.insert(p.name.clone(), b.to_vec()).is_some() {
                return Err(Refused::Header(format!("picture {} twice", p.name)));
            }
        }
        if !rest.is_empty() {
            return Err(Refused::NotOne);
        }
        let p = Package { info: header.item, content: header.content, images };
        p.check()?;
        Ok(p)
    }

    pub fn write(&self) -> Result<Vec<u8>, Refused> {
        self.check()?;
        let pictures = self.images.iter().map(|(n, b)| Picture { name: n.clone(), size: b.len() }).collect();
        let header = serde_json::to_vec(&Header { item: self.info.clone(), content: self.content.clone(), pictures }).map_err(|e| Refused::Header(e.to_string()))?;
        let mut out = format!("{MARK}{}\n", header.len()).into_bytes();
        out.extend(&header);
        self.images.values().for_each(|b| out.extend(b));
        if header.len() > HEADER || out.len() > TOTAL || self.images.len() > PICTURES {
            return Err(Refused::TooBig);
        }
        Ok(out)
    }

    /// Its wallpaper, the size of the store's previews.
    pub fn picture(&self) -> Option<doca_types::Image> {
        let Content::Theme(t) = &self.content else { return None };
        image::decode(self.images.get(t.wallpaper.as_ref()?)?, image::WALLPAPER, Some(image::THUMB)).ok()
    }

    /// The same for what comes in and what goes out.
    fn check(&self) -> Result<(), Refused> {
        item::check(&self.info, &self.content)?;
        let (wallpaper, icons) = match &self.content {
            Content::Theme(t) => (t.wallpaper.as_ref(), t.icons.values().collect()),
            Content::Widget(_) => (None, BTreeSet::new()),
        };
        // One that nobody uses would be a way to carry something else.
        let used: BTreeSet<_> = icons.iter().copied().chain(wallpaper).collect();
        if let Some(n) = used.symmetric_difference(&self.images.keys().collect()).next() {
            return Err(Refused::Header(format!("picture {n} missing or unused")));
        }
        for (n, b) in &self.images {
            if !item::good_picture_name(n) {
                return Err(Refused::Header(format!("picture {n}")));
            }
            image::check(n, b, if icons.contains(n) { image::ICON } else { image::WALLPAPER })?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 1x1, opaque red.
    const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x01\0\0\0\x01\x08\x02\0\0\0\x90wS\xde\0\0\0\x0cIDAT\x08\xd7c\xf8\xcf\xc0\0\0\x03\x01\x01\0\x18\xdd\x8d\xb0\0\0\0\0IEND\xaeB`\x82";
    const INFO: &str = r#"{"id":"sangue","version":1,"name":"Sangue","author":"Doca","description":"Inspirado na linguagem Blood","license":"CC0-1.0","min_doca":"0.15.0"}"#;
    const THEME: &str = r##"{"theme":{"mode":"dark","glass":"frosted","corners":"square","zoom":"wave","magnify":60,"accent":"#dc1f3a","tint":["#0c0c0c"],"tint_strength":60,"font":"mono","texture":"dots","wallpaper":"wallpaper.png","icons":{"explorer.exe":"folder.png"}}}"##;

    fn raw(header: &str, rest: &[u8]) -> Vec<u8> {
        [format!("{MARK}{}\n", header.len()).as_bytes(), header.as_bytes(), rest].concat()
    }
    fn with(info: &str, content: &str, pictures: &[(&str, &[u8])]) -> Vec<u8> {
        let list: Vec<_> = pictures.iter().map(|(n, b)| format!(r#"{{"name":"{n}","size":{}}}"#, b.len())).collect();
        raw(&format!(r#"{{"item":{info},"content":{content},"images":[{}]}}"#, list.join(",")), &pictures.iter().flat_map(|p| p.1).copied().collect::<Vec<_>>())
    }
    fn theme() -> Vec<u8> {
        with(INFO, THEME, &[("wallpaper.png", PNG), ("folder.png", PNG)])
    }
    fn widget(root: &str) -> Vec<u8> {
        with(INFO, &format!(r#"{{"widget":{{"compact":{{"size":"tiny","root":{{"type":"month"}}}},"full":{{"size":"medium","root":{root}}}}}}}"#), &[])
    }
    fn why(b: &[u8]) -> String {
        match Package::read(b) {
            Err(Refused::Header(s)) => s,
            r => panic!("{r:?}"),
        }
    }
    /// A PNG that only has the size.
    fn png(w: u32, h: u32) -> Vec<u8> {
        [b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR", &w.to_be_bytes()[..], &h.to_be_bytes(), &[0; 9]].concat()
    }

    #[test]
    fn what_is_written_is_read_back() {
        let line = r#"{"type":"row","gap":8,"items":[{"type":"cover"},{"type":"text","value":"{time} · {music.title}","size":40,"bold":true,"color":"dim"},{"type":"space"},{"type":"button","action":"music.play"}]}"#;
        for b in [theme(), widget(line)] {
            let p = Package::read(&b).unwrap();
            assert_eq!(Package::read(&p.write().unwrap()), Ok(p));
        }
    }

    #[test]
    fn the_guide_only_shows_what_is_accepted() {
        for guide in [include_str!("../../../docs/CREATE.md"), include_str!("../../../docs/CREATE.pt-BR.md")] {
            let examples: Vec<_> = guide.split("```json").skip(1).map(|e| e.split("```").next().unwrap()).collect();
            assert_eq!(examples.len(), 2);
            for e in examples {
                let sheet: serde_json::Value = serde_json::from_str(e).unwrap();
                let pictures: Vec<_> = e.split('"').filter(|n| item::good_picture_name(n)).map(|n| (n, PNG)).collect();
                let p = Package::read(&with(&sheet["item"].to_string(), &sheet["content"].to_string(), &pictures));
                assert!(p.is_ok(), "{p:?}");
            }
            for (name, _) in doca_types::Datum::ALL {
                assert!(guide.contains(&format!("`{name}`")), "{name}");
            }
        }
    }

    #[test]
    fn unknown_field_is_refused() {
        assert!(why(&with(&INFO.replace("\"version\"", "\"script\":\"x\",\"version\""), THEME, &[])).contains("script"));
        assert!(why(&widget(r#"{"type":"month","command":"x"}"#)).contains("command"));
        assert!(why(&widget(r#"{"type":"page"}"#)).contains("page"));
        assert!(why(&widget(r#"{"type":"text","value":"{windows}"}"#)).contains("windows"));
        assert!(why(&widget(r#"{"type":"text","value":"sobra }"}"#)).contains("sobra"));
        assert!(why(&widget(r#"{"type":"button","action":"abrir"}"#)).contains("abrir"));
    }

    #[test]
    fn over_the_limits_is_refused() {
        assert_eq!(Package::read(&vec![b' '; TOTAL + 1]), Err(Refused::TooBig));
        assert_eq!(Package::read(&raw(&" ".repeat(HEADER + 1), &[])), Err(Refused::TooBig));
        let names: Vec<_> = (0..=PICTURES).map(|i| format!("i{i}.png")).collect();
        assert_eq!(Package::read(&with(INFO, THEME, &names.iter().map(|n| (n.as_str(), PNG)).collect::<Vec<_>>())), Err(Refused::TooBig));
        let many = |n: usize| widget(&format!(r#"{{"type":"column","items":[{}]}}"#, vec![r#"{"type":"month"}"#; n].join(",")));
        assert!(Package::read(&many(63)).is_ok());
        why(&many(64));
        let deep = |n: usize| widget(&format!("{}{}{}", r#"{"type":"stack","items":["#.repeat(n - 1), r#"{"type":"month"}"#, "]}".repeat(n - 1)));
        assert!(Package::read(&deep(8)).is_ok());
        why(&deep(9));
        why(&deep(1000));
    }

    #[test]
    fn options_only_switch_pieces() {
        let of = |options: &str, root: &str| {
            let form = format!(r#"{{"size":"medium","root":{root},"upright":{root}}}"#);
            with(INFO, &format!(r#"{{"widget":{{"options":[{options}],"compact":{form},"full":{form}}}}}"#), &[])
        };
        let option = |id: &str| format!(r#"{{"id":"{id}","name":"Show the cover","on":true}}"#);
        let when = r#"{"type":"if","option":"cover","items":[{"type":"cover"}],"else":[{"type":"month","monday":true}]}"#;
        let good = of(&option("cover"), when);
        let p = Package::read(&good).unwrap();
        assert_eq!(Package::read(&p.write().unwrap()), Ok(p));
        assert!(why(&of("", when)).contains("cover"));
        assert!(why(&of(&[option("cover"), option("cover")].join(","), when)).contains("options"));
        let five: Vec<_> = (0..5).map(|i| option(&format!("option-{i}"))).collect();
        assert!(why(&of(&five.join(","), r#"{"type":"month"}"#)).contains("options"));
        // What is hidden also counts.
        let many = format!(r#"{{"type":"if","option":"cover","items":[],"else":[{}]}}"#, vec![r#"{"type":"month"}"#; 64].join(","));
        why(&of(&option("cover"), &many));
    }

    #[test]
    fn a_lying_length_is_refused() {
        let good = theme();
        assert_eq!(Package::read(&good[..good.len() - 1]), Err(Refused::NotOne));
        assert_eq!(Package::read(&[&good[..], b"x"].concat()), Err(Refused::NotOne));
        let header = |size: &str| format!(r#"{{"item":{INFO},"content":{THEME},"images":[{{"name":"wallpaper.png","size":{size}}},{{"name":"folder.png","size":{size}}}]}}"#);
        assert_eq!(Package::read(&raw(&header("18446744073709551615"), PNG)), Err(Refused::NotOne));
        for b in ["", "DOCA1 ", "DOCA1 5\n", "DOCA1 -1\n{}", "DOCA1 +2\n{}", "DOCA2 2\n{}", "DOCA1 99999999999999999999\n{}"] {
            assert_eq!(Package::read(b.as_bytes()), Err(Refused::NotOne), "{b:?}");
        }
    }

    #[test]
    fn bad_ids_are_refused() {
        for id in ["../x", "A-b", "ab", "con", "com1", "a.b", "ação", &"a".repeat(41)] {
            assert_eq!(why(&with(&INFO.replace("sangue", id), THEME, &[("wallpaper.png", PNG), ("folder.png", PNG)])), "id", "{id}");
        }
    }

    #[test]
    fn huge_picture_is_refused_before_decoding() {
        let paper = |b: &[u8]| Package::read(&with(INFO, THEME, &[("wallpaper.png", b), ("folder.png", PNG)]));
        assert!(paper(&png(3840, 2160)).is_ok());
        for (w, h) in [(60000, 60000), (3841, 100), (0, 10)] {
            assert_eq!(paper(&png(w, h)), Err(Refused::Picture("wallpaper.png".into())));
        }
        assert_eq!(Package::read(&with(INFO, THEME, &[("wallpaper.png", PNG), ("folder.png", &png(513, 10))])), Err(Refused::Picture("folder.png".into())));
    }

    #[test]
    fn only_png_and_jpeg() {
        let jpeg = b"\xff\xd8\xff\xe0\0\x04ab\xff\xc0\0\x0b\x08\0\x10\0\x20\x01\x01\x11\0";
        assert_eq!(image::size(jpeg), Some((32, 16)));
        for b in [&b"BM\0\0\0\0"[..], b"GIF89a\x01\0\x01\0", b"<svg/>", b"", b"\xff\xd8\xff", b"\xff\xd8\xff\xe0\xff\xff", b"\x89PNG"] {
            assert_eq!(Package::read(&with(INFO, THEME, &[("wallpaper.png", b), ("folder.png", PNG)])), Err(Refused::Picture("wallpaper.png".into())));
        }
    }

    #[test]
    fn names_lose_control_characters() {
        for name in ["San\u{202e}gue", "San\u{200b}gue", "San\\ngue", " Sangue", "", &"a".repeat(41)] {
            assert_eq!(why(&with(&INFO.replace("\"Sangue\"", &format!("\"{name}\"")), THEME, &[("wallpaper.png", PNG), ("folder.png", PNG)])), "name", "{name:?}");
        }
    }

    #[test]
    fn pictures_are_the_ones_it_uses() {
        // Missing, left over, repeated and with a path.
        why(&with(INFO, THEME, &[("wallpaper.png", PNG)]));
        why(&with(INFO, THEME, &[("wallpaper.png", PNG), ("folder.png", PNG), ("outra.png", PNG)]));
        why(&with(INFO, THEME, &[("wallpaper.png", PNG), ("folder.png", PNG), ("folder.png", PNG)]));
        why(&with(INFO, &THEME.replace("folder.png", "../pasta.png"), &[("wallpaper.png", PNG), ("../pasta.png", PNG)]));
    }

    #[test]
    fn windows_opens_what_passes() {
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
        }
        let i = image::decode(PNG, image::ICON, None).unwrap();
        assert_eq!((i.width, i.height, &i.bgra[..]), (1, 1, &[0, 0, 255, 255][..]));
        // It says it is a picture, and has nothing inside.
        assert!(image::decode(&png(10, 10), image::ICON, None).is_err());
    }
}
