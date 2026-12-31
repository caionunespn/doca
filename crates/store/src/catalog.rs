//! What the store offers. The bytes only get here with the right signature; see `doca_update::store`.
use crate::{image, item, package::TOTAL, Refused};
use doca_types::{Content, Image, ItemInfo};
use serde::{Deserialize, Serialize};

/// In base64: a JPEG of up to 12 KB.
pub const THUMB: usize = 16 << 10;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Catalog {
    /// Only goes up.
    pub number: u32,
    pub items: Vec<Entry>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    #[serde(rename = "item")]
    pub info: ItemInfo,
    #[serde(rename = "conteudo")]
    pub content: Content,
    /// A JPEG of up to 320x180, in base64.
    #[serde(rename = "miniatura", default, skip_serializing_if = "Option::is_none")]
    pub thumb: Option<String>,
    /// The catalog that brought this version of the item: its file is there.
    #[serde(rename = "lancamento")]
    pub release: u32,
    #[serde(rename = "tamanho")]
    pub size: u64,
    /// SHA-256, in hexadecimal.
    #[serde(rename = "resumo")]
    pub digest: String,
}

/// The items stay raw: one from a newer Doca doesn't hide the others.
#[derive(Serialize, Deserialize)]
struct Raw {
    #[serde(rename = "numero")]
    number: u32,
    #[serde(rename = "itens")]
    items: Vec<serde_json::Value>,
}

impl Entry {
    pub fn picture(&self) -> Option<Image> {
        image::decode(&image::from_base64(self.thumb.as_ref()?)?, image::THUMB, None).ok()
    }
    fn good(&self, number: u32) -> bool {
        let hex = |b: u8| matches!(b, b'0'..=b'9' | b'a'..=b'f');
        let base64 = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'=');
        item::check(&self.info, &self.content).is_ok()
            && (1..=number).contains(&self.release)
            && (1..=TOTAL as u64).contains(&self.size)
            && self.digest.len() == 64
            && self.digest.bytes().all(hex)
            && self.thumb.as_ref().is_none_or(|t| t.len() <= THUMB && t.bytes().all(base64))
    }
}

impl Catalog {
    /// `last_seen` is the highest number this Doca has accepted: an older one is an old catalog served again.
    pub fn read(bytes: &[u8], last_seen: u32) -> Result<Catalog, Refused> {
        let raw: Raw = serde_json::from_slice(bytes).map_err(|e| Refused::Header(e.to_string()))?;
        if raw.number < last_seen {
            return Err(Refused::Old);
        }
        let mut items: Vec<Entry> = vec![];
        for e in raw.items.into_iter().filter_map(|v| serde_json::from_value::<Entry>(v).ok()) {
            if e.good(raw.number) && items.iter().all(|i| i.info.id != e.info.id) {
                items.push(e);
            }
        }
        Ok(Catalog { number: raw.number, items })
    }
    /// Only for the publisher.
    pub fn write(&self) -> Result<Vec<u8>, Refused> {
        let bad = |e: serde_json::Error| Refused::Header(e.to_string());
        if let Some(e) = self.items.iter().find(|e| !e.good(self.number)) {
            return Err(Refused::Header(e.info.id.clone()));
        }
        let items = self.items.iter().map(serde_json::to_value).collect::<Result<_, _>>().map_err(bad)?;
        serde_json::to_vec(&Raw { number: self.number, items }).map_err(bad)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(id: &str) -> String {
        format!(
            r#"{{"item":{{"id":"{id}","versao":1,"nome":"Relógio","autor":"Doca","descricao":"Só a hora","licenca":"CC0-1.0","doca_minima":"0.15.0"}},
            "conteudo":{{"widget":{{"compacta":{{"tamanho":"F","raiz":{{"tipo":"texto","valor":"{{hora}}"}}}},"completa":{{"tamanho":"M","raiz":{{"tipo":"mes"}}}}}}}},
            "miniatura":"/9j/4AAQ","lancamento":2,"tamanho":900,"resumo":"{}"}}"#,
            "0a".repeat(32)
        )
    }
    fn catalog(items: &[String]) -> Vec<u8> {
        format!(r#"{{"numero":4,"itens":[{}]}}"#, items.join(",")).into_bytes()
    }
    fn ids(items: &[String]) -> Vec<String> {
        Catalog::read(&catalog(items), 0).unwrap().items.into_iter().map(|e| e.info.id).collect()
    }

    #[test]
    fn older_catalog_is_refused() {
        let c = catalog(&[entry("relogio")]);
        assert_eq!(Catalog::read(&c, 5), Err(Refused::Old));
        let read = Catalog::read(&c, 4).unwrap();
        assert_eq!(Catalog::read(&read.write().unwrap(), 4), Ok(read));
        assert!(matches!(Catalog::read(b"{", 0), Err(Refused::Header(_))));
    }

    #[test]
    fn one_bad_entry_does_not_hide_the_others() {
        let good = entry("relogio");
        for (from, to) in [
            (r#""tipo":"mes""#, r#""tipo":"novidade""#),
            ("0a0a", "0A0A"),
            (r#""lancamento":2"#, r#""lancamento":5"#),
            (r#""lancamento":2"#, r#""lancamento":0"#),
            (r#""tamanho":900"#, r#""tamanho":8388609"#),
            ("/9j/", "<svg"),
            (r#""id":"relogio""#, r#""id":"../fora""#),
        ] {
            let bad = good.replacen(from, to, 1);
            assert_ne!(bad, good);
            assert_eq!(ids(&[bad, entry("mes"), entry("outro")]), ["mes", "outro"], "{to}");
        }
        assert_eq!(ids(&[good.clone(), good]), ["relogio"]);
    }
}
