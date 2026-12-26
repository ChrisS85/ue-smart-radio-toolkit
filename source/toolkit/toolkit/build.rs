// build.rs - puts the icon and the file details (description, version, product, copyright, as Windows shows them under Properties, Details) into the exe file; other systems and linkers build without them
//
// The icon is assets/icon_exe.res (icon_exe.ico as a Windows resource file). The details are written here behind it, in the same format
// (a Windows resource file, which Microsoft's linker takes as it is), so no resource compiler is needed and the version is
// always the one of Cargo.toml.

const NAME: &str = "UE Smart Radio Toolkit";
const OWNER: &str = "Hieronymus Fox";
const FILE: &str = "UESmartRadioToolkit";

fn main() {
    let res = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../assets/icon_exe.res");
    println!("cargo:rerun-if-changed={}", res.display());
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=Cargo.toml");
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("msvc") {
        return;
    }
    // without the icon's file, an empty resource file's first entry
    let mut all = std::fs::read(&res).unwrap_or_else(|_| resource(0, 0, 0, &[]));
    all.extend(resource(16, 1, 0x30, &details(env!("CARGO_PKG_VERSION"))));
    let out = std::path::Path::new(&std::env::var("OUT_DIR").unwrap()).join("toolkit.res");
    std::fs::write(&out, all).unwrap();
    println!("cargo:rustc-link-arg-bins={}", out.display());
}

fn numbers(out: &mut Vec<u8>, list: &[u16]) {
    list.iter().for_each(|n| out.extend(n.to_le_bytes()));
}

fn pad(out: &mut Vec<u8>) {
    out.resize(out.len().next_multiple_of(4), 0);
}

/// One entry of a resource file; type and name are numbers, the language is US English.
fn resource(kind: u16, name: u16, flags: u16, data: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend((data.len() as u32).to_le_bytes());
    out.extend(32u32.to_le_bytes());
    numbers(&mut out, &[0xFFFF, kind, 0xFFFF, name, 0, 0, flags, if kind == 0 { 0 } else { 0x409 }, 0, 0, 0, 0]);
    out.extend(data);
    pad(&mut out);
    out
}

/// One block of the details: its length, its value's length, whether that is text, its key, the value, then the blocks in it.
fn block(key: &str, text: bool, value_len: usize, value: &[u8], inner: &[Vec<u8>]) -> Vec<u8> {
    let mut out = Vec::new();
    numbers(&mut out, &[0, value_len as u16, text as u16]);
    numbers(&mut out, &key.encode_utf16().chain(Some(0)).collect::<Vec<u16>>());
    pad(&mut out);
    out.extend(value);
    for b in inner {
        pad(&mut out);
        out.extend(b);
    }
    let len = (out.len() as u16).to_le_bytes();
    out[..2].copy_from_slice(&len);
    out
}

fn details(version: &str) -> Vec<u8> {
    let part = |n: usize| version.split('.').nth(n).and_then(|p| p.parse::<u16>().ok()).unwrap_or(0);
    let (high, low) = ((part(0) as u32) << 16 | part(1) as u32, (part(2) as u32) << 16);
    // VS_FIXEDFILEINFO: its mark and form, the file's and the product's version, no flags, Windows, a program
    let fixed: Vec<u8> = [0xFEEF04BD, 0x10000, high, low, high, low, 0x3F, 0, 0x40004, 1, 0, 0, 0].iter().flat_map(|n: &u32| n.to_le_bytes()).collect();
    let line = |key: &str, words: &str| {
        let mut value = Vec::new();
        let wide: Vec<u16> = words.encode_utf16().chain(Some(0)).collect();
        numbers(&mut value, &wide);
        block(key, true, wide.len(), &value, &[])
    };
    let lines = [
        line("CompanyName", OWNER),
        // Task Manager shows this line as the program's name
        line("FileDescription", "UE Smart Radio firmware and package manager"),
        line("FileVersion", version),
        line("InternalName", FILE),
        line("LegalCopyright", &format!("\u{a9} 2026 {OWNER}")),
        line("OriginalFilename", &format!("{FILE}.exe")),
        line("ProductName", NAME),
        line("ProductVersion", version),
    ];
    // US English, Unicode
    let table = block("040904B0", true, 0, &[], &lines);
    let language = block("Translation", false, 4, &[0x09, 0x04, 0xB0, 0x04], &[]);
    block("VS_VERSION_INFO", false, fixed.len(), &fixed, &[block("StringFileInfo", true, 0, &[], &[table]), block("VarFileInfo", true, 0, &[], &[language])])
}
