//! Puts the icon, name and version of the product in `doca.exe`: whoever signs the program checks them. The resource
//! is written here, already in the final format, so it doesn't depend on each toolchain's resource compiler.
use std::path::Path;

fn text(s: &str) -> Vec<u8> {
    s.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect()
}

fn align_to(b: &mut Vec<u8>) {
    b.resize(b.len().next_multiple_of(4), 0);
}

/// A VERSIONINFO node: size, value size, type, key, value and children, each part aligned to 4.
fn node(key_id: &str, letters: bool, value: &[u8], children: &[Vec<u8>]) -> Vec<u8> {
    let calc = if letters { value.len() / 2 } else { value.len() };
    let mut b = vec![0, 0];
    b.extend((calc as u16).to_le_bytes());
    b.extend((letters as u16).to_le_bytes());
    b.extend(text(key_id));
    align_to(&mut b);
    b.extend(value);
    for f in children {
        align_to(&mut b);
        b.extend(f);
    }
    let n = (b.len() as u16).to_le_bytes();
    b[..2].copy_from_slice(&n);
    b
}

fn version(v: &str) -> Vec<u8> {
    let n: Vec<u32> = v.split('.').map(|p| p.parse().expect("version with digits only")).collect();
    let (high, low) = (n[0] << 16 | n[1], n[2] << 16);
    // VS_FIXEDFILEINFO: signature, format, file and product version, mask, flags, Windows, application.
    let fixed: Vec<u8> = [0xfeef04bd, 0x10000, high, low, high, low, 0x3f, 0, 0x40004, 1, 0, 0, 0].iter().flat_map(|d: &u32| d.to_le_bytes()).collect();
    let pair = |k: &str, v: &str| node(k, true, &text(v), &[]);
    let pairs = [
        pair("CompanyName", "Caio Nunes"),
        pair("FileDescription", "Doca"),
        pair("FileVersion", v),
        pair("InternalName", "doca"),
        pair("LegalCopyright", "Caio Nunes, MIT license"),
        pair("OriginalFilename", "doca.exe"),
        pair("ProductName", "Doca"),
        pair("ProductVersion", v),
    ];
    // Brazilian Portuguese, Unicode.
    let texts = node("StringFileInfo", true, &[], &[node("041604b0", true, &[], &pairs)]);
    let tongue = node("VarFileInfo", true, &[], &[node("Translation", false, &[0x16, 0x04, 0xb0, 0x04], &[])]);
    node("VS_VERSION_INFO", false, &fixed, &[texts, tongue])
}

/// A `.res` file item, with type and name by number.
fn resource(kind: u16, name: u16, tongue: u16, info_data: &[u8]) -> Vec<u8> {
    let mut b: Vec<u8> = [info_data.len() as u32, 32].iter().flat_map(|n| n.to_le_bytes()).collect();
    b.extend([0xffff, kind, 0xffff, name, 0, 0, 0x30, tongue, 0, 0, 0, 0].iter().flat_map(|n| n.to_le_bytes()));
    b.extend(info_data);
    align_to(&mut b);
    b
}

/// The `.ico` becomes one resource per image (3 is RT_ICON) plus the list of them (14 is RT_GROUP_ICON), which swaps
/// the file offset for the resource number.
fn icon(ico: &[u8]) -> Vec<u8> {
    let number = |i: usize| u32::from_le_bytes(ico[i..i + 4].try_into().expect("four bytes")) as usize;
    let mut list = ico[..6].to_vec();
    let mut b = Vec::new();
    for (n, item) in (1..=u16::from_le_bytes([ico[4], ico[5]])).zip((6..).step_by(16)) {
        let (size, placement) = (number(item + 8), number(item + 12));
        b.extend(resource(3, n, 0, &ico[placement..placement + size]));
        list.extend(&ico[item..item + 12]);
        list.extend(n.to_le_bytes());
    }
    b.extend(resource(14, 1, 0, &list));
    b
}

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-changed=../../installer/doca.ico");
    let output = std::env::var("OUT_DIR").expect("cargo sets OUT_DIR");
    let file = Path::new(&output).join("doca.res");
    // Every `.res` starts with an empty item; 16 is RT_VERSION.
    let ico = std::fs::read("../../installer/doca.ico").expect("installer/doca.ico is missing");
    let contents = [resource(0, 0, 0, &[]), icon(&ico), resource(16, 1, 0x416, &version(env!("CARGO_PKG_VERSION")))].concat();
    std::fs::write(&file, contents).expect("could not write the resources");
    println!("cargo::rustc-link-arg-bins={}", file.display());
}
