//! For the community's repository; see its README.
//! `loja abrir <arquivo.doca> <itens>` writes the item's folder, to send it.
//! `loja conferir <itens>` says what is wrong with each item.
//! `loja montar <itens> <saída> <número> [catálogo anterior]` writes the catalog and the files that are new in it. The
//! signature of the earlier one is next to it: `anterior.json` and `anterior.assinatura`.
use doca_store::{image, Catalog, Entry, Package, Refused};
use doca_types::{Content, Image, ItemInfo};
use doca_widgets::models;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;
use windows::core::*;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::StructuredStorage::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Variant::*;

type Answer<T> = std::result::Result<T, String>;

/// `item.json`; everything else in the folder is a picture.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Sheet {
    item: ItemInfo,
    #[serde(rename = "conteudo")]
    content: Content,
}

fn main() -> Answer<()> {
    unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok() }.map_err(|e| e.message())?;
    let a: Vec<String> = std::env::args().skip(1).collect();
    match a.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["abrir", file, items] => unpack(file.as_ref(), items.as_ref()),
        ["conferir", items] => {
            let all = read_all(items.as_ref())?;
            println!("{} itens certos", all.len());
            Ok(())
        }
        ["montar", items, out, number] => assemble(items.as_ref(), out.as_ref(), number, None),
        ["montar", items, out, number, before] => {
            // What it says goes into the next one, which gets the store's signature.
            let get = |f: &Path| std::fs::read(f).map_err(|e| format!("{}: {e}", f.display()));
            let s = doca_update::store::Signed { catalog: get(before.as_ref())?, signature: get(&Path::new(before).with_extension("assinatura"))? };
            if !s.is_ours() {
                return Err("o catálogo anterior não tem a assinatura da loja: alguém pode ter mexido na release".into());
            }
            assemble(items.as_ref(), out.as_ref(), number, Some(before.as_ref()))
        }
        _ => Err("uso: loja abrir <arquivo.doca> <itens> | loja conferir <itens> | loja montar <itens> <saída> <número> [catálogo anterior]".into()),
    }
}

fn why(r: Refused) -> String {
    match r {
        Refused::TooBig => "passa do tamanho permitido".into(),
        Refused::NotOne => "não é um item".into(),
        Refused::Header(e) => format!("item.json: {e}"),
        Refused::Old => "o catálogo anterior é mais novo".into(),
        Refused::Picture(n) => format!("a imagem {n} não serve: só PNG ou JPEG, até 3840x2160, e ícones até 512x512"),
    }
}

fn unpack(file: &Path, items: &Path) -> Answer<()> {
    let p = std::fs::read(file).map_err(|e| e.to_string()).and_then(|b| Package::read(&b).map_err(why)).map_err(|e| format!("{}: {e}", file.display()))?;
    let folder = items.join(&p.info.id);
    std::fs::create_dir(&folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    let sheet = serde_json::to_string_pretty(&Sheet { item: p.info, content: p.content }).map_err(|e| e.to_string())? + "\n";
    let files = p.images.into_iter().chain([("item.json".into(), sheet.into_bytes())]);
    files.into_iter().try_for_each(|(n, b)| std::fs::write(folder.join(n), b).map_err(|e| e.to_string()))?;
    println!("{}", folder.display());
    Ok(())
}

fn read_item(folder: &Path) -> Answer<Package> {
    let id = folder.file_name().unwrap_or_default().to_string_lossy();
    let sheet = std::fs::read(folder.join("item.json")).map_err(|e| format!("item.json: {e}"))?;
    let Sheet { item, content } = serde_json::from_slice(&sheet).map_err(|e| format!("item.json: {e}"))?;
    if item.id != id {
        return Err(format!("o id é {}, e a pasta não tem esse nome", item.id));
    }
    if models::get(&id).is_some() {
        return Err("este id é de um widget que vem com a Doca".into());
    }
    let mut images = BTreeMap::new();
    for f in std::fs::read_dir(folder).map_err(|e| e.to_string())?.flatten() {
        let name = f.file_name().to_string_lossy().into_owned();
        if name != "item.json" {
            images.insert(name, std::fs::read(f.path()).map_err(|e| e.to_string())?);
        }
    }
    // Reading back is what Doca will do.
    let p = Package::read(&Package { info: item, content, images }.write().map_err(why)?).map_err(why)?;
    for (n, b) in &p.images {
        image::decode(b, image::WALLPAPER, None).map_err(|_| why(Refused::Picture(n.clone())))?;
    }
    Ok(p)
}

/// In the order of the ids; says everything that is wrong at once.
fn read_all(items: &Path) -> Answer<Vec<Package>> {
    let mut folders: Vec<_> = std::fs::read_dir(items).map_err(|e| format!("{}: {e}", items.display()))?.flatten().map(|f| f.path()).collect();
    folders.sort();
    let mut good: Vec<Package> = vec![];
    let mut bad = vec![];
    for f in folders {
        match read_item(&f) {
            Ok(p) => match good.iter().find(|g| g.info.name.to_lowercase() == p.info.name.to_lowercase()) {
                Some(g) => bad.push(format!("{}: o nome já é de {}", p.info.id, g.info.id)),
                None => good.push(p),
            },
            Err(e) => bad.push(format!("{}: {e}", f.file_name().unwrap_or_default().to_string_lossy())),
        }
    }
    if bad.is_empty() {
        Ok(good)
    } else {
        Err(bad.join("\n"))
    }
}

fn assemble(items: &Path, out: &Path, number: &str, before: Option<&Path>) -> Answer<()> {
    let number: u32 = number.parse().ok().filter(|n| *n > 0).ok_or("o número do catálogo começa em 1")?;
    let before = before.map(|f| std::fs::read(f).map_err(|e| e.to_string()).and_then(|b| Catalog::read(&b, 0).map_err(why))).transpose()?;
    if before.as_ref().is_some_and(|b| b.number >= number) {
        return Err("o número do catálogo só sobe".into());
    }
    std::fs::create_dir_all(out).map_err(|e| e.to_string())?;
    let put = |name: &str, b: &[u8]| std::fs::write(out.join(name), b).map_err(|e| format!("{name}: {e}"));
    let mut entries = vec![];
    // `ordem.txt`, next to the items: the ids that come first in the store.
    let first = std::fs::read_to_string(items.with_file_name("ordem.txt")).unwrap_or_default();
    let first: Vec<_> = first.split_whitespace().collect();
    let mut all = read_all(items)?;
    all.sort_by_key(|p| first.iter().position(|i| *i == p.info.id).unwrap_or(first.len()));
    for p in all {
        let b = p.write().map_err(why)?;
        let digest = doca_update::in_hex(&doca_update::signature::digest(&b[..])?);
        let id = p.info.id.clone();
        let old = before.iter().flat_map(|b| &b.items).find(|e| e.info.id == id);
        // The same file stays in the release where it is.
        let release = old.filter(|o| o.digest == digest).map_or(number, |o| o.release);
        if release == number {
            if let Some(o) = old.filter(|o| p.info.version <= o.info.version) {
                return Err(format!("{id}: mudou, e a versão ainda é {}", o.info.version));
            }
            put(&format!("{id}.doca"), &b)?;
            println!("{id} {}", p.info.version);
        }
        entries.push(Entry { thumb: p.picture().map(|i| thumb(&i)).transpose()?, info: p.info, content: p.content, release, size: b.len() as u64, digest });
    }
    put("catalogo.json", &Catalog { number, items: entries }.write().map_err(why)?)
}

/// The best quality that fits.
fn thumb(i: &Image) -> Answer<String> {
    for quality in [0.92, 0.85, 0.75, 0.6, 0.45, 0.3] {
        let s = image::to_base64(&jpeg(i, quality).map_err(|e| e.message())?);
        if s.len() <= doca_store::THUMB {
            return Ok(s);
        }
    }
    Err("a miniatura não coube no catálogo".into())
}

fn jpeg(i: &Image, quality: f32) -> Result<Vec<u8>> {
    unsafe {
        let maker: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let flow = CreateStreamOnHGlobal(Default::default(), true)?;
        let encoder = maker.CreateEncoder(&GUID_ContainerFormatJpeg, std::ptr::null())?;
        encoder.Initialize(&flow, WICBitmapEncoderNoCache)?;
        let (mut frame, mut options) = (None, None);
        encoder.CreateNewFrame(&mut frame, &mut options)?;
        let (Some(frame), Some(options)) = (frame, options) else { return Err(windows::Win32::Foundation::E_POINTER.into()) };
        let mut name: Vec<u16> = "ImageQuality\0".encode_utf16().collect();
        let which = PROPBAG2 { pstrName: PWSTR(name.as_mut_ptr()), ..Default::default() };
        options.Write(1, &which, &VARIANT::from(quality))?;
        frame.Initialize(&options)?;
        frame.SetSize(i.width, i.height)?;
        let source = maker.CreateBitmapFromMemory(i.width, i.height, &GUID_WICPixelFormat32bppPBGRA, i.width * 4, &i.bgra)?;
        frame.WriteSource(&WICConvertBitmapSource(&GUID_WICPixelFormat24bppBGR, &source)?, std::ptr::null())?;
        frame.Commit()?;
        encoder.Commit()?;
        let mut size = STATSTG::default();
        flow.Stat(&mut size, STATFLAG_NONAME)?;
        flow.Seek(0, STREAM_SEEK_SET, None)?;
        let mut b = vec![0; size.cbSize as usize];
        flow.Read(b.as_mut_ptr() as _, b.len() as u32, None).ok()?;
        Ok(b)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(folder: &Path, id: &str, version: u32, line: &str) {
        let f = folder.join(id);
        std::fs::create_dir_all(&f).unwrap();
        let form = r#"{"tamanho":"F","raiz":{"tipo":"texto","valor":"{hora}"}}"#;
        let sheet = format!(
            r#"{{"item":{{"id":"{id}","versao":{version},"nome":"{id}","autor":"Doca","descricao":"{line}","licenca":"CC0-1.0","doca_minima":"0.15.0"}},"conteudo":{{"widget":{{"compacta":{form},"completa":{form}}}}}}}"#
        );
        std::fs::write(f.join("item.json"), sheet).unwrap();
    }

    #[test]
    fn what_did_not_change_stays_where_it_was_published() {
        let base = std::env::temp_dir().join(format!("doca-loja-montar-{}", std::process::id()));
        let (items, one, two) = (base.join("itens"), base.join("1"), base.join("2"));
        item(&items, "igual", 1, "Um");
        item(&items, "muda", 1, "Um");
        assemble(&items, &one, "1", None).unwrap();
        let before = one.join("catalogo.json");
        item(&items, "muda", 1, "Dois");
        assert!(assemble(&items, &two, "2", Some(&before)).unwrap_err().contains("muda"));
        item(&items, "muda", 2, "Dois");
        assert!(assemble(&items, &two, "1", Some(&before)).is_err());
        assemble(&items, &two, "2", Some(&before)).unwrap();
        let c = Catalog::read(&std::fs::read(two.join("catalogo.json")).unwrap(), 2).unwrap();
        assert_eq!(c.items.iter().map(|e| (e.info.id.as_str(), e.release)).collect::<Vec<_>>(), [("igual", 1), ("muda", 2)]);
        assert!(!two.join("igual.doca").exists() && two.join("muda.doca").exists());
        // A `.doca` goes back to being the same folder, and never over another one.
        let back = base.join("volta");
        std::fs::create_dir(&back).unwrap();
        unpack(&two.join("muda.doca"), &back).unwrap();
        // The text always comes from the folder.
        let mut forged = Catalog::read(&std::fs::read(&before).unwrap(), 0).unwrap();
        forged.items[0].info.name = "Falso".into();
        let (file, three) = (base.join("falso.json"), base.join("3"));
        std::fs::write(&file, forged.write().unwrap()).unwrap();
        assemble(&items, &three, "3", Some(&file)).unwrap();
        assert!(!std::fs::read_to_string(three.join("catalogo.json")).unwrap().contains("Falso"));
        assert_eq!(read_item(&back.join("muda")), read_item(&items.join("muda")));
        assert!(unpack(&two.join("muda.doca"), &back).is_err());
        // The folder's name, one of Doca's own and what isn't a picture.
        item(&items, "relogio", 1, "Um");
        std::fs::write(items.join("igual").join("script.js"), "x").unwrap();
        std::fs::rename(items.join("muda"), items.join("outra")).unwrap();
        let e = read_all(&items).unwrap_err();
        assert_eq!(e.lines().map(|l| l.split(':').next().unwrap()).collect::<Vec<_>>(), ["igual", "outra", "relogio"], "{e}");
        std::fs::remove_dir_all(&base).unwrap();
    }
}
