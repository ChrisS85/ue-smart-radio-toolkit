// check.rs - checks the folder of a 3rd party package, with the rules and the words of check_package.py (making-apps)
use crate::lua::Lua;
use crate::rules::*;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::io::Read;
use std::path::Path;

/// A folder's files: path below it to its bytes; a folder in it is "path/" with None.
type Files = BTreeMap<String, Option<Vec<u8>>>;

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Checked {
    /// One text per problem.
    pub problems: Vec<String>,
    /// The checker's line PASS, whole.
    pub passed: Option<String>,
    /// The lines `name` and `version` of package.ini, when they are in order.
    pub name: Option<String>,
    pub version: Option<String>,
}

#[derive(Default)]
struct Report {
    problems: Vec<(&'static str, String)>,
}

impl Report {
    fn add(&mut self, id: &'static str, values: &[(&str, &str)]) {
        let template = MESSAGES.iter().find(|(name, _)| *name == id).expect("a message of check_package.py").1;
        // one pass, so that a value with braces is not looked into
        let (mut text, mut rest) = (String::new(), template);
        while let Some(open) = rest.find('{') {
            let close = open + rest[open..].find('}').expect("a closed place");
            let value = values.iter().find(|(name, _)| *name == &rest[open + 1..close]).expect("a value for the place").1;
            text += &rest[..open];
            text += &shown(value);
            rest = &rest[close + 1..];
        }
        text += rest;
        if !self.problems.iter().any(|p| p.0 == id && p.1 == text) {
            self.problems.push((id, text));
        }
    }
}

/// Whether Python prints the character as it is.
fn printable(c: char) -> bool {
    let hidden = matches!(c as u32, 0xAD | 0x600..=0x605 | 0x61C | 0x6DD | 0x70F | 0x180E | 0x200B..=0x200F | 0x202A..=0x202E
        | 0x2060..=0x206F | 0xFEFF | 0xFFF0..=0xFFFB | 0xE000..=0xF8FF | 0xE0000..=0x10FFFF);
    c == ' ' || !(c.is_control() || c.is_whitespace() || hidden)
}

/// A value as it is printed: control characters visible, long text cut.
pub fn shown(value: &str) -> String {
    let text: Vec<char> = value.chars().flat_map(|c| if printable(c) { vec![c] } else { format!("\\x{:02x}", c as u32).chars().collect() }).collect();
    if text.len() <= 120 {
        text.into_iter().collect()
    } else {
        text[..117].iter().chain(&['.', '.', '.']).collect()
    }
}

// ---- reading a folder ----------------------------------------------------------------------------------------------

/// What a system adds by itself is passed over everywhere.
fn is_junk(path: &str) -> bool {
    path.split('/').any(|part| {
        let part = part.to_lowercase();
        part.starts_with("._") || matches!(part.as_str(), "__macosx" | ".ds_store" | "thumbs.db" | "desktop.ini")
    })
}

/// The files of a folder; None when they are more than a package may hold.
fn read_folder(folder: &Path, report: &mut Report) -> Option<Files> {
    let (mut files, mut total, mut largest) = (Files::new(), 0u64, (0u64, String::new()));
    let mut open = vec![(folder.to_path_buf(), String::new())];
    while let Some((path, below)) = open.pop() {
        let mut entries: Vec<_> = std::fs::read_dir(&path).into_iter().flatten().flatten().collect();
        entries.sort_by_key(|e| e.file_name());
        for entry in entries {
            let name = format!("{below}{}", entry.file_name().to_string_lossy());
            let passed = is_junk(&name) || name.starts_with('.');
            let Ok(kind) = entry.file_type() else { continue };
            if kind.is_symlink() || !(kind.is_dir() || kind.is_file()) {
                if !passed {
                    report.add("link", &[("file", &name)]);
                }
            } else if kind.is_dir() {
                open.push((entry.path(), format!("{name}/")));
                if !passed {
                    files.insert(format!("{name}/"), None);
                }
            } else {
                let size = entry.metadata().map_or(0, |m| m.len());
                total += size;
                largest = largest.max((size, name.clone()));
                if !passed {
                    // what is over the limit is counted, not read
                    let data = if total <= MAX_BYTES as u64 { std::fs::read(entry.path()).unwrap_or_default() } else { Vec::new() };
                    files.insert(name, Some(data));
                }
            }
        }
    }
    if total <= MAX_BYTES as u64 {
        return Some(files);
    }
    report.add("big", &[("size", &format!("{:.1}", total as f64 / 1048576.0)), ("file", &largest.1)]);
    None
}

// ---- package.ini ---------------------------------------------------------------------------------------------------

#[derive(Default)]
struct Ini {
    good: HashMap<String, String>,
    seen: HashMap<String, usize>,
}

fn numbers(version: &str) -> Vec<u32> {
    version.split('.').map(|n| n.parse().unwrap_or(0)).collect()
}

const SPACES: [char; 2] = [' ', '\t'];

fn check_ini(data: &[u8], report: &mut Report) -> Ini {
    let mut ini = Ini::default();
    let text = std::str::from_utf8(data.strip_prefix(b"\xef\xbb\xbf").unwrap_or(data)).unwrap_or("\0");
    if text.contains('\0') {
        report.add("ini_encoding", &[]);
        return ini;
    }
    let (mut section, mut said) = (None::<String>, false);
    for (at, line) in text.replace("\r\n", "\n").split('\n').enumerate() {
        let (at, line) = ((at + 1).to_string(), line.trim_matches(SPACES));
        let hidden = |c: &char| matches!(*c as u32, 0..=8 | 0x0A..=0x1F | 0x7F..=0x9F | 0x2028 | 0x2029 | 0xFEFF);
        if let Some(c) = line.chars().find(hidden) {
            report.add("ini_control", &[("line", &at), ("code", &format!("{:02x}", c as u32))]);
            said = true; // what follows from it is not reported as well
            continue;
        }
        if line.starts_with("```") {
            report.add("fence", &[("file", "package.ini"), ("line", &at)]);
            continue;
        }
        if line.is_empty() || line.starts_with([';', '#']) {
            continue;
        }
        if line.len() > 1 && line.starts_with('[') && line.ends_with(']') {
            if line[1..line.len() - 1].trim_matches(SPACES) != "package" {
                section = Some(line.to_string());
                report.add("ini_section", &[("line", &at), ("text", line)]);
            } else if section.as_deref() == Some("package") {
                report.add("ini_twice", &[("line", &at), ("key", "[package]")]);
            } else {
                section = Some("package".to_string());
            }
            continue;
        }
        match section.as_deref() {
            None => {
                if !said {
                    report.add("ini_before", &[("line", &at)]);
                }
                said = true;
            }
            Some("package") => {}
            Some(_) => continue,
        }
        let (key, value) = line.split_once('=').map_or((line, None), |(k, v)| (k.trim_matches(SPACES), Some(v.trim_matches(SPACES))));
        let Some(value) = value.filter(|_| !key.is_empty()) else {
            report.add("ini_form", &[("line", &at), ("text", line)]);
            continue;
        };
        if !LINES.iter().any(|l| l.0 == key) {
            report.add("ini_unknown", &[("line", &at), ("key", key)]);
        } else if ini.seen.contains_key(key) {
            report.add("ini_twice", &[("line", &at), ("key", key)]);
        } else {
            ini.seen.insert(key.to_string(), at.parse().unwrap());
            if check_value(key, value, &at, report) {
                ini.good.insert(key.to_string(), value.to_string());
            }
        }
    }
    for (key, _, required, example) in LINES {
        if *required && !ini.seen.contains_key(*key) && !report.problems.iter().any(|p| p.0 == "ini_control") {
            report.add("ini_needed", &[("key", key), ("example", example)]);
        }
    }
    if let Some(toolkit) = ini.good.get("toolkit") {
        // a line that came with a later Toolkit requires that Toolkit; nothing requires a newer one
        let first = LINES.iter().filter(|l| ini.seen.contains_key(l.0)).map(|l| l.1).max_by_key(|v| numbers(v)).unwrap();
        if toolkit != first {
            report.add("ini_toolkit", &[("line", &ini.seen["toolkit"].to_string()), ("first", first)]);
        }
    }
    ini
}

fn plain(name: &str) -> String {
    name.to_lowercase().chars().filter(|c| c.is_ascii_digit() || c.is_ascii_lowercase()).collect()
}

/// A letter or digit of a name; accented Latin letters are among them.
fn is_letter(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '\u{c0}'..='\u{d6}' | '\u{d8}'..='\u{f6}' | '\u{f8}'..='\u{17f}')
}

fn is_text(value: &str) -> bool {
    let c: Vec<char> = value.chars().collect();
    let good = |i: usize| is_letter(c[i]) || ".-_'&+".contains(c[i]) || c[i] == ' ' && i + 1 < c.len() && c[i + 1] != ' ';
    !c.is_empty() && is_letter(c[0]) && (1..c.len()).all(good)
}

fn is_version(value: &str) -> bool {
    let part = |p: &str| (1..=4).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_digit()) && (p == "0" || !p.starts_with('0'));
    value.split('.').count() == 3 && value.split('.').all(part)
}

fn check_value(key: &str, value: &str, at: &str, report: &mut Report) -> bool {
    if key == "kind" {
        if value != KIND {
            report.add("ini_kind", &[("line", at), ("value", value)]);
            return false;
        }
    } else if key == "name" || key == "author" {
        let most = if key == "name" { MAX_NAME } else { MAX_AUTHOR };
        if !is_text(value) || value.chars().count() > most {
            report.add("ini_text", &[("line", at), ("key", key), ("value", value), ("most", &most.to_string())]);
            return false;
        }
        if key == "name" && (value.contains(". ") || value.ends_with('.')) {
            report.add("ini_dot", &[("line", at), ("value", value)]);
            return false;
        }
        if key == "name" && TAKEN.iter().chain(PRODUCTS).any(|t| plain(t) == plain(value)) {
            report.add("ini_taken", &[("line", at), ("value", value)]);
            return false;
        }
    } else if !is_version(value) {
        report.add("ini_version", &[("line", at), ("key", key), ("value", value)]);
        return false;
    }
    true
}

// ---- the files -----------------------------------------------------------------------------------------------------

/// Windows cannot have such a file.
fn is_reserved(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    let stem = name.split('.').next().unwrap_or("");
    let numbered = stem.len() == 4 && (stem.starts_with("com") || stem.starts_with("lpt")) && matches!(stem.as_bytes()[3], b'1'..=b'9');
    matches!(stem, "con" | "prn" | "aux" | "nul") || numbered
}

fn is_beside(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    let ends = |e: &str| name.len() > e.len() && name.ends_with(e);
    ends(".txt") || ends(".md") || matches!(name.as_str(), "license" | "copying" | "notice" | "readme")
}

fn is_app_name(name: &str) -> bool {
    (3..=30).contains(&name.len()) && name.starts_with(|c: char| c.is_ascii_uppercase()) && name.bytes().all(|b| b.is_ascii_alphanumeric())
}

fn is_file_name(name: &str) -> bool {
    let good = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-');
    name.chars().all(good) && name.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_') && !name.ends_with('.') && name.len() <= MAX_FILE_NAME
}

/// (app folder, its files, package.ini)
fn check_files(files: Files, report: &mut Report) -> (Option<String>, BTreeMap<String, Vec<u8>>, Option<Vec<u8>>) {
    let mut files: Files = files.into_iter().filter(|(n, _)| !n.starts_with('.')).collect();
    let mut ini = files.get("package.ini").cloned().flatten();
    if ini.is_none() {
        let near = files.iter().find(|(n, d)| d.is_some() && matches!(n.rsplit('/').next().unwrap().to_lowercase().as_str(), "package.ini" | "package.ini.txt"));
        match near.map(|(n, _)| n.clone()) {
            Some(name) if name.contains('/') => {
                report.add("ini_deep", &[("file", &name)]);
                return (None, BTreeMap::new(), None);
            }
            Some(name) => {
                report.add("ini_name", &[("file", &name)]);
                ini = files.remove(&name).flatten();
            }
            None => report.add("ini_missing", &[]),
        }
    }
    for name in files.keys().filter(|n| !n.contains('/') && *n != "package.ini" && !is_beside(n)) {
        report.add("beside", &[("file", name)]);
    }
    let folders: BTreeSet<&str> = files.keys().filter_map(|n| n.split_once('/')).map(|(f, _)| f).collect();
    if folders.is_empty() {
        report.add("app_missing", &[]);
        return (None, BTreeMap::new(), ini);
    }
    if folders.len() > 1 {
        report.add("app_several", &[("list", &folders.into_iter().collect::<Vec<_>>().join(", "))]);
        return (None, BTreeMap::new(), ini);
    }
    let app = folders.into_iter().next().unwrap().to_string();
    if is_reserved(&app) {
        report.add("file_reserved", &[("file", &app)]);
    } else if !is_app_name(&app) {
        report.add("app_name", &[("file", &app)]);
    } else if TAKEN.iter().any(|t| t.eq_ignore_ascii_case(&app)) {
        report.add("app_taken", &[("file", &app)]);
    }
    let start = format!("{app}/");
    let inside: Files = files.into_iter().filter_map(|(n, d)| n.strip_prefix(&start).filter(|r| !r.is_empty()).map(|r| (r.to_string(), d))).collect();
    check_names(&app, &inside, report);
    (Some(app), inside.into_iter().filter_map(|(n, d)| d.map(|d| (n, d))).collect(), ini)
}

fn check_names(app: &str, inside: &Files, report: &mut Report) {
    let needed = [format!("{app}Meta.lua"), format!("{app}Applet.lua")];
    let by_lower: HashMap<String, &String> = inside.keys().map(|n| (n.to_lowercase(), n)).collect();
    for right in needed.iter().filter(|r| !inside.contains_key(*r)) {
        let lower = right.to_lowercase();
        match by_lower.get(&lower).or_else(|| by_lower.get(&format!("{lower}.txt"))) {
            Some(near) => report.add("file_rename", &[("file", &format!("{app}/{near}")), ("right", right)]),
            None => report.add("file_missing", &[("file", &format!("{app}/{right}"))]),
        }
    }
    let mut paths: HashMap<String, (String, bool)> = HashMap::new(); // every file and folder, in small letters
    for name in inside.iter().filter(|(_, d)| d.is_some()).map(|(n, _)| n) {
        let full = format!("{app}/{name}");
        let parts: Vec<&str> = name.split('/').collect();
        let last = *parts.last().unwrap();
        let lower = name.to_lowercase();
        let doubled = [".lua.txt", ".png.txt", ".txt.txt"].iter().any(|e| lower.ends_with(e));
        if parts.iter().any(|p| !is_file_name(p)) {
            report.add("file_name", &[("file", &full)]);
        } else if parts.iter().any(|p| is_reserved(p)) {
            report.add("file_reserved", &[("file", &full)]);
        } else if full.chars().count() > MAX_PATH {
            report.add("file_long", &[("file", &full)]);
        } else if doubled && !needed.iter().any(|n| n.to_lowercase() == lower[..lower.len() - 4]) {
            report.add("file_rename", &[("file", &full), ("right", &last[..last.len() - 4])]);
        }
        for i in 1..=parts.len() {
            let here = (parts[..i].join("/"), i == parts.len());
            let other = paths.entry(here.0.to_lowercase()).or_insert_with(|| here.clone());
            if *other != here {
                report.add("file_case", &[("file", &format!("{app}/{}", here.0)), ("other", &format!("{app}/{}", other.0))]);
            }
        }
        for i in (1..parts.len()).filter(|i| matches!(parts[i - 1], "etc" | "root")) {
            // after a firmware update the radio keeps such files and deletes the rest
            report.add("file_kept", &[("file", &format!("{app}/{}", parts[..i].join("/")))]);
        }
        if parts.len() == 1 && last.to_lowercase() == "loadpriority.lua" {
            report.add("file_priority", &[("file", &full)]);
        } else if last.ends_with("settings.lua") || last.to_lowercase() == "settings.lua" {
            report.add("file_settings", &[("file", &full)]);
        }
    }
    for name in inside.iter().filter(|(_, d)| d.is_none()).map(|(n, _)| n) {
        if !inside.keys().any(|n| n != name && n.starts_with(name.as_str())) {
            report.add("file_empty", &[("file", &format!("{app}/{}", name.trim_end_matches('/')))]);
        }
    }
    if paths.len() > MAX_FILES {
        report.add("many", &[("count", &paths.len().to_string())]);
    }
}

fn number(data: &[u8], at: usize, size: usize) -> usize {
    (0..size).rev().fold(0, |n, i| n << 8 | data.get(at.saturating_add(i)).copied().unwrap_or(0) as usize)
}

fn part(data: &[u8], at: usize, size: usize) -> &[u8] {
    let from = at.min(data.len());
    &data[from..at.saturating_add(size).min(data.len()).max(from)]
}

fn holds(data: &[u8], what: &[u8]) -> bool {
    data.windows(what.len()).any(|w| w == what)
}

/// A Linux kernel for ARM (as image, zImage or uImage) or a kernel module, also packed with gzip.
fn is_kernel(data: &[u8]) -> bool {
    let unpacked;
    let mut data = data;
    if data.starts_with(b"\x1f\x8b") {
        let mut out = Vec::new();
        match flate2::read::GzDecoder::new(data).take(4 * MAX_BYTES as u64).read_to_end(&mut out) {
            Err(e) if e.kind() != std::io::ErrorKind::UnexpectedEof => return false,
            _ => unpacked = out,
        }
        data = &unpacked;
    }
    let module = data.starts_with(b"\x7fELF") && matches!(part(data, 16, 2), b"\x01\x00" | b"\x00\x01") && holds(data, b".modinfo");
    module || data.starts_with(b"\xd3\xf0\x21\xe3") || data.starts_with(b"\x27\x05\x19\x56") || part(data, 0x24, 4) == b"\x18\x28\x6f\x01"
}

/// For an ELF file: why it does not run on the radio (ARMv5, no hardware floating point, Linux 2.6.26); or None.
fn why_not_a_radio_program(data: &[u8]) -> Option<String> {
    let because = |s: &str| Some(s.to_string());
    if part(data, 4, 2) != b"\x01\x01" || number(data, 18, 2) != 40 {
        return because("it is for another system");
    }
    let (kind, table, count) = (number(data, 16, 2), number(data, 28, 4), number(data, 44, 2));
    if kind == 3 && (0..count).any(|i| number(data, table + 32 * i, 4) == 3) {
        return because("it is not linked statically");
    }
    if kind != 2 {
        return because("it is a library, a part of a program or a position-independent program");
    }
    let (sections, many) = (number(data, 32, 4), number(data, 48, 2));
    if count == 0 || number(data, 42, 2) != 32 || table + 32 * count > data.len() || sections + 40 * many > data.len() {
        return because("it is not complete");
    }
    for at in (0..count).map(|i| table + 32 * i) {
        let (kind, start, size) = (number(data, at, 4), number(data, at + 4, 4), number(data, at + 16, 4));
        if start + size > data.len() {
            return because("it is not complete");
        }
        if kind == 3 {
            // it names a loader
            return because("it is not linked statically");
        }
        if kind == 4 && part(data, start + 12, 4) == b"GNU\0" && number(data, start + 8, 4) == 1 {
            let first = [0, 4, 8].map(|n| number(data, start + 20 + n, 4));
            if first > [2, 6, 26] {
                return Some(format!("it is for Linux {}.{}.{} or newer", first[0], first[1], first[2]));
            }
        }
    }
    let mut facts = HashMap::new();
    for at in (0..many).map(|i| sections + 40 * i) {
        if number(data, at + 4, 4) == 0x7000_0003 {
            facts = processor(part(data, number(data, at + 16, 4), number(data, at + 20, 4)));
        }
    }
    let fact = |n: usize| facts.get(&n).copied().unwrap_or(0);
    if fact(6) > 5 {
        return because("it is for a newer processor than ARMv5");
    }
    if number(data, 36, 4) & 0x400 != 0 || fact(10) != 0 {
        return because("it uses hardware floating point");
    }
    None
}

/// What the compiler wrote about the processor ("aeabi" attributes): 6 the version of the ARM processor (4 and 5 are
/// ARMv5TE), 10 the hardware floating point.
fn processor(data: &[u8]) -> HashMap<usize, usize> {
    let (mut facts, mut at) = (HashMap::new(), 1);
    while at + 4 < data.len() {
        let size = number(data, at, 4);
        let block = if size >= 4 { part(data, at + 4, size - 4) } else { &[] };
        at += size.max(4);
        let end = block.iter().position(|b| *b == 0).unwrap_or(block.len());
        let rest = &block[(end + 1).min(block.len())..];
        if &block[..end] != b"aeabi" || rest.first() != Some(&1) {
            continue;
        }
        let mut place = 5;
        let value = |place: &mut usize| {
            let (mut total, mut shift) = (0usize, 0u32);
            while let Some(byte) = rest.get(*place) {
                *place += 1;
                total |= (*byte as usize & 127).checked_shl(shift).unwrap_or(0);
                shift += 7;
                if *byte < 128 {
                    break;
                }
            }
            total
        };
        while place < rest.len() {
            let tag = value(&mut place);
            if tag == 32 {
                value(&mut place);
            }
            if tag == 4 || tag == 5 || tag >= 32 && (tag % 2 == 1 || tag == 32) {
                // a text
                place = rest[place.min(rest.len())..].iter().position(|b| *b == 0).map_or(rest.len(), |i| place + i + 1);
            } else {
                let v = value(&mut place);
                facts.insert(tag, v);
            }
        }
    }
    facts
}

/// The width and height of a PNG or JPG picture, or None.
fn picture_size(data: &[u8]) -> Option<(usize, usize)> {
    let big = |at: usize, size: usize| part(data, at, size).iter().fold(0usize, |n, b| n << 8 | *b as usize);
    if data.starts_with(b"\x89PNG\r\n\x1a\n") && part(data, 12, 4) == b"IHDR" {
        return Some((big(16, 4), big(20, 4)));
    }
    let mut at = if data.starts_with(b"\xff\xd8") { 2 } else { data.len() };
    while at + 9 <= data.len() && data[at] == 0xff {
        let (mark, size) = (data[at + 1], big(at + 2, 2));
        if (0xc0..=0xcf).contains(&mark) && !matches!(mark, 0xc4 | 0xc8 | 0xcc) {
            return Some((big(at + 7, 2), big(at + 5, 2)));
        }
        at += if mark == 0xff { 1 } else { 2 + size };
    }
    None
}

/// Whether an M4A or MP4 file has its index ("moov") before the sound ("mdat").
fn is_index_first(data: &[u8]) -> bool {
    let big = |at: usize, size: usize| part(data, at, size).iter().fold(0usize, |n, b| n << 8 | *b as usize);
    let mut at = 0usize;
    while at.saturating_add(8) <= data.len() {
        let (mut size, kind) = (big(at, 4), part(data, at + 4, 4));
        if size == 1 {
            size = big(at + 8, 8); // the size is in the 8 bytes behind the name
        }
        if kind == b"moov" || kind == b"mdat" || size < 8 {
            return kind == b"moov";
        }
        at = at.saturating_add(size);
    }
    false
}

/// An app made from the example has none of the example's names left. The example itself keeps them all.
fn check_example(app: &str, inside: &BTreeMap<String, Vec<u8>>, ini: &Ini, report: &mut Report) {
    let name = ini.good.get("name").map(String::as_str);
    if app == EXAMPLE[0] {
        if name.is_some_and(|n| n != EXAMPLE[1]) {
            report.add("example", &[("place", "The app folder and its files"), ("text", app)]);
        }
        return;
    }
    if name == Some(EXAMPLE[1]) {
        report.add("example", &[("place", &format!("package.ini line {}", ini.seen["name"])), ("text", EXAMPLE[1])]);
    }
    for file in [format!("{app}Meta.lua"), format!("{app}Applet.lua"), "strings.txt".to_string()] {
        let data = inside.get(&file).map(Vec::as_slice).unwrap_or_default();
        let texts: Vec<(String, usize)> = if file.ends_with(".lua") {
            // the words of the file: comments are not among them
            let text = std::str::from_utf8(data.strip_prefix(b"\xef\xbb\xbf").unwrap_or(data));
            match text.ok().and_then(|t| Lua::read(t).ok()) {
                Some(lua) => lua.tokens.into_iter().map(|t| (t.value, t.line)).collect(),
                None => continue, // said by check_lua
            }
        } else {
            let text = String::from_utf8_lossy(data).replace("\r\n", "\n").replace('\r', "\n");
            text.split('\n').enumerate().filter(|(_, l)| l.starts_with('\t')).map(|(i, l)| (l.to_string(), i + 1)).collect()
        };
        for (_, line) in texts.iter().filter(|(t, _)| t.contains(EXAMPLE[1])) {
            report.add("example", &[("place", &format!("{app}/{file} line {line}")), ("text", EXAMPLE[1])]);
        }
    }
}

fn check_content(app: &str, inside: &BTreeMap<String, Vec<u8>>, report: &mut Report) {
    let names = inside.get("strings.txt").and_then(|data| check_strings(&format!("{app}/strings.txt"), data, report)).unwrap_or_default();
    for (name, data) in inside {
        let (full, lower) = (format!("{app}/{name}"), name.to_lowercase());
        let ends = |list: &[&str]| list.iter().any(|e| lower.ends_with(e));
        let begin = data.strip_prefix(b"\xef\xbb\xbf").filter(|d| !d.is_empty()).unwrap_or(data);
        let size = picture_size(data);
        let mac: [&[u8]; 5] = [b"\xfe\xed\xfa\xce", b"\xfe\xed\xfa\xcf", b"\xce\xfa\xed\xfe", b"\xcf\xfa\xed\xfe", b"\xca\xfe\xba\xbe"];
        if is_kernel(data) {
            report.add("file_kernel", &[("file", &full)]);
        } else if data.starts_with(b"\x7fELF") {
            if let Some(reason) = why_not_a_radio_program(data) {
                report.add("file_program", &[("file", &full), ("reason", &reason)]);
            }
        } else if data.starts_with(b"MZ") || mac.iter().any(|m| data.starts_with(m)) {
            report.add("file_program", &[("file", &full), ("reason", "it is for another system")]);
        } else if size.is_some() || ends(&[".png", ".jpg", ".jpeg"]) {
            if !size.is_some_and(|(w, h)| (1..=MAX_PIXELS).contains(&(w.saturating_mul(h)))) {
                report.add("file_picture", &[("file", &full)]);
            }
        } else if ends(&[".m4a", ".mp4"]) {
            if !is_index_first(data) {
                report.add("file_m4a", &[("file", &full)]);
            }
        } else if ends(&[".lua"]) {
            check_lua(app, name, data, &names, report);
        } else if begin.starts_with(b"#!") || ends(&[".sh"]) {
            check_script(&full, data, report);
        }
    }
}

fn check_script(full: &str, data: &[u8], report: &mut Report) {
    let text = data.strip_prefix(b"\xef\xbb\xbf");
    if text.is_some() {
        report.add("bom", &[("file", full)]);
    }
    let data = text.unwrap_or(data);
    if data.contains(&b'\r') {
        report.add("file_lines", &[("file", full)]);
    }
    let shell = data.strip_prefix(b"#!").map(|d| d.strip_prefix(b" ").unwrap_or(d)).and_then(|d| d.strip_prefix(b"/bin/sh"));
    if !shell.is_some_and(|rest| !rest.first().is_some_and(|b| b.is_ascii_alphanumeric() || *b == b'_')) {
        report.add("file_shell", &[("file", full)]);
    }
}

/// The text of a Lua file or of strings.txt; None when it is not plain UTF-8.
fn as_text(full: &str, data: &[u8], report: &mut Report) -> Option<String> {
    let bare = data.strip_prefix(b"\xef\xbb\xbf");
    if bare.is_some() {
        report.add("bom", &[("file", full)]);
    }
    let Some(text) = std::str::from_utf8(bare.unwrap_or(data)).ok().filter(|t| !t.contains('\0')) else {
        report.add("encoding", &[("file", full)]);
        return None;
    };
    let mut fences = false;
    for (at, _) in text.split('\n').enumerate().filter(|(_, l)| l.starts_with("```")) {
        fences = true;
        report.add("fence", &[("file", full), ("line", &(at + 1).to_string())]);
    }
    (!fences).then(|| text.to_string())
}

/// Checks strings.txt and gives the names in it.
fn check_strings(full: &str, data: &[u8], report: &mut Report) -> Option<HashSet<String>> {
    let text = as_text(full, data, report)?.replace("\r\n", "\n").replace('\r', "\n");
    let mut names: HashMap<String, usize> = HashMap::new();
    let (mut token, mut english) = (None::<(String, usize)>, true);
    let done = |token: &Option<(String, usize)>, english: bool, report: &mut Report| {
        if let Some((name, at)) = token.as_ref().filter(|_| !english) {
            report.add("strings_en", &[("file", full), ("line", &at.to_string()), ("name", name)]);
        }
    };
    for (at, line) in text.split('\n').enumerate() {
        let (at, line) = (at + 1, line.trim_end());
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with(|c: char| c.is_ascii_uppercase()) {
            done(&token, english, report);
            token = Some((line.to_string(), at));
            english = false;
            if *names.entry(line.to_string()).or_insert(at) != at {
                report.add("strings_twice", &[("file", full), ("line", &at.to_string()), ("name", line)]);
            }
            continue;
        }
        // TAB, language, TAB, text
        let rest = line.trim_start_matches('\t');
        let language: String = rest.chars().take_while(|c| !c.is_whitespace()).collect();
        let after = &rest[language.len()..];
        let good = rest.len() < line.len() && !language.is_empty() && after.starts_with('\t') && after.chars().count() > 1;
        if !good || token.is_none() {
            report.add("strings_form", &[("file", full), ("line", &at.to_string())]);
            english = true; // one message for one mistake
        } else if language == "EN" {
            english = true;
        }
    }
    done(&token, english, report);
    Some(names.into_keys().collect())
}

// ---- the Lua files -------------------------------------------------------------------------------------------------

fn fix_for(name: &str) -> Option<&'static str> {
    FIX.iter().find(|(n, _)| *n == name).map(|(_, fix)| *fix)
}

/// A name of strings.txt by its form: capital letters, digits and at least one "_".
fn is_string_name(text: &str) -> bool {
    let good = |p: &str| !p.is_empty() && p.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit());
    text.contains('_') && text.starts_with(|c: char| c.is_ascii_uppercase()) && text.split('_').all(good)
}

fn check_lua(app: &str, name: &str, data: &[u8], names: &HashSet<String>, report: &mut Report) {
    let full = format!("{app}/{name}");
    let file = ("file", full.as_str());
    if data.starts_with(b"\x1bLua") {
        return report.add("lua_compiled", &[file]);
    }
    let Some(text) = as_text(&full, data, report) else { return };
    let meta = name == format!("{app}Meta.lua");
    let main = meta || name == format!("{app}Applet.lua");
    let lua = match Lua::read(&text) {
        Ok(lua) => lua,
        Err(problem) => return report.add("lua_syntax", &[file, ("line", &problem.line.to_string()), ("error", &problem.text)]),
    };
    if main && lua.module_line.is_none() {
        report.add("lua_module", &[file]);
    } else if main && !lua.has_class {
        report.add("lua_class", &[file, ("name", if meta { "AppletMeta" } else { "Applet" })]);
    }
    if meta {
        let filled = |n: &str| lua.functions.get(n).is_some_and(|f| !f.1.is_empty());
        if !filled("jiveVersion") {
            report.add("lua_function", &[file, ("name", "jiveVersion")]);
        }
        if !lua.functions.contains_key("registerApplet") || !filled("registerApplet") && !filled("configureApplet") {
            report.add("lua_function", &[file, ("name", "registerApplet")]);
        }
        if let Some((line, words)) = lua.functions.get("jiveVersion").filter(|f| !f.1.is_empty()) {
            if words.iter().filter(|w| *w != ";").ne(["return", "1", ",", "1"].iter()) {
                report.add("lua_version", &[file, ("line", &line.to_string())]);
            }
        }
    }
    check_words(app, &full, meta, &lua, names, report);
    // what is read above module(...) and is not there: only the names that need require
    let mut said: HashSet<&str> = HashSet::new();
    for (word, line) in &lua.before {
        if PARTS.contains(&word.as_str()) && said.insert(word) {
            report.add("lua_name", &[file, ("line", &line.to_string()), ("name", word), ("fix", fix_for(word).unwrap())]);
        }
    }
    if lua.module_line.is_none() || lua.other_names {
        return;
    }
    for (word, line, inside_function) in &lua.read {
        let given = matches!(word.as_str(), "_M" | "_NAME" | "_PACKAGE") || main && INHERITED.contains(&word.as_str());
        if given || lua.written.contains(word) || said.contains(word.as_str()) || main && word == "log" && *inside_function {
            continue;
        }
        said.insert(word);
        let line = line.to_string();
        let log = format!("local log = require(\"jive.utils.log\").logger(\"applet.{app}\")");
        if word == "log" && main {
            report.add("lua_log", &[file, ("line", &line)]);
            continue;
        }
        let fix = if word == "log" { Some(log.as_str()) } else { fix_for(word) };
        match fix {
            Some(fix) => report.add("lua_name", &[file, ("line", &line), ("name", word), ("fix", fix)]),
            None => report.add("lua_unknown", &[file, ("line", &line), ("name", word)]),
        }
    }
}

/// The checks that look at a few words in a row.
fn check_words(app: &str, full: &str, meta: bool, lua: &Lua, names: &HashSet<String>, report: &mut Report) {
    let kind = |i: usize| lua.tokens.get(i).map_or("", |t| t.kind.as_str());
    let word = |i: usize| lua.tokens.get(i).map_or("", |t| t.value.as_str());
    let kinds = |i: usize, list: &[&str]| list.iter().enumerate().all(|(n, k)| kind(i + n) == *k);
    for (at, token) in lua.tokens.iter().enumerate().filter(|(_, t)| t.kind == "name") {
        let line = token.line.to_string();
        let place = [("file", full), ("line", line.as_str())];
        let mut say = |id: &'static str, more: &[(&str, &str)]| report.add(id, &[&place, more].concat());
        if token.value == "menuItem" && kinds(at + 1, &["(", "string"]) {
            if meta && !word(at + 2).starts_with(app) {
                say("lua_id", &[("name", word(at + 2)), ("app", app)]);
            }
            let text = if kinds(at + 3, &[",", "string", ",", "string"]) { word(at + 6) } else { "" };
            if is_string_name(text) && !names.contains(text) {
                say("strings_missing", &[("name", text)]);
            }
        } else if token.value == "string" && at > 0 && kind(at - 1) == ":" && kinds(at + 1, &["(", "string"]) {
            if matches!(kind(at + 3), ")" | ",") && !names.contains(word(at + 2)) {
                say("strings_missing", &[("name", word(at + 2))]);
            }
        } else if meta && matches!(token.value.as_str(), "os" | "io") && kinds(at + 1, &[".", "name"]) && matches!(word(at + 2), "execute" | "popen") {
            say("lua_meta", &[("name", &format!("{}.{}", token.value, word(at + 2)))]);
        }
    }
}

// ---- the check -----------------------------------------------------------------------------------------------------

/// Checks the package folder at `path`.
pub fn check(path: &Path) -> Checked {
    let mut report = Report::default();
    let mut out = Checked::default();
    let told = |report: Report| report.problems.into_iter().map(|p| p.1).collect();
    let Some(files) = read_folder(path, &mut report) else {
        out.problems = told(report);
        return out;
    };
    if !files.contains_key("package.ini") && path.parent().is_some_and(|p| p.join("package.ini").is_file()) {
        report.add("ini_above", &[]);
        out.problems = told(report);
        return out;
    }
    let (app, inside, data) = check_files(files, &mut report);
    let ini = data.map(|d| check_ini(&d, &mut report)).unwrap_or_default();
    if let Some(app) = &app {
        check_example(app, &inside, &ini, &mut report);
        check_content(app, &inside, &mut report);
    }
    out.name = ini.good.get("name").cloned();
    out.version = ini.good.get("version").cloned();
    if report.problems.is_empty() {
        let size: usize = inside.values().map(Vec::len).sum();
        let line = |key: &str| ini.good.get(key).cloned().unwrap_or_default();
        out.passed = Some(format!(
            "PASS: {} {} by {}. App folder {}: {} files, {} KB.",
            line("name"), line("version"), line("author"), app.unwrap_or_default(), inside.len(), size.div_ceil(1024)
        ));
    }
    out.problems = told(report);
    out
}
