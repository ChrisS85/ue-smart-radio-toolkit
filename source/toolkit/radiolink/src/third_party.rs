// third_party.rs - radiolink's part for the packages of other makers ("3rd party packages"): reads a package's zip by the rules of making-apps/MAKING_A_PACKAGE.md (sections 2 and 3 and the names, numbers and kernel of section 4; the other rules are in check_package.py alone, since a fault there does no harm on a radio), holds what a radio said of the apps it has, and judges whether a package can go on it. What is done on a radio is in third_party/radio.rs. Nothing of a package is run here.
use crate::firmware::{content, le, members, Member};
use crate::package::{newer, version_numbers};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

mod radio;
pub(crate) use radio::read_state;
pub use radio::{install, remove, Done};

/// The kind as a package writes it.
pub const KIND: &str = "3rd party";
/// The first Toolkit that reads these packages: what every package names in its line `toolkit`.
pub const FIRST_TOOLKIT: &str = "1.1.80";
/// The oldest Apps package these apps run with: the first released one with the function for sound,
/// and with Live Radio and On-Demand as folders of the menu.
pub const OLDEST_APPS: &str = "1.0.21";

/// Every line of package.ini and the first Toolkit that reads it. A line that a later Toolkit adds comes in here with that
/// Toolkit's number; a package must name the highest number of the lines it has.
const LINES: [(&str, &str); 5] = [("kind", FIRST_TOOLKIT), ("name", FIRST_TOOLKIT), ("version", FIRST_TOOLKIT), ("author", FIRST_TOOLKIT), ("toolkit", FIRST_TOOLKIT)];
/// The files and folders in the app folder, the bytes of everything in the package unpacked, and of the zip file.
const MAX_FILES: usize = 500;
const MAX_BYTES: u64 = 10 << 20;
const MAX_ZIP: usize = 12 << 20;
const MAX_FILE_NAME: usize = 60;
const MAX_PATH: usize = 90;
const MAX_NAME: usize = 24;
const MAX_AUTHOR: usize = 30;
/// What an update of the Apps package needs on the volume beside what is there, in KB, the apps of other makers not counted:
/// the package (10,440), the applets put together anew (14,810) and the files laid over the firmware (820). Counted
/// before the volume compresses them, to about 15,000; copies of files that changed find room in the difference.
const APPS_UPDATE_KB: i64 = 26_000;
/// The names of the Toolkit and of what it installs itself: not a name for somebody else's package. The names of the apps
/// come from the radio or from the Apps package in the folder.
const PRODUCTS: [&str; 5] = ["Standalone Radio Apps", "Custom Wi-Fi Package", "Kernels", "Community Firmware", "UE Smart Radio Toolkit"];

/// What the package's file alone says of it, before any radio is looked at.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    Good,
    /// It names a newer Toolkit than this one. Its other lines are not judged: they can have come with that Toolkit.
    NeedsToolkit(String),
    Kernel,
    NotValid,
}

/// One package of another maker found in the packages folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Package {
    pub path: PathBuf,
    /// The app folder: what identifies the app, without regard to capitals. Empty when the package is not valid.
    pub folder: String,
    /// As the package gives them; the zip's own name, and nothing for the others, where they are not in order.
    pub name: String,
    pub version: String,
    pub author: String,
    /// The room its files take on a radio.
    pub kb: u64,
    pub verdict: Verdict,
}

impl Package {
    /// "Example App 1.0.0".
    pub fn title(&self) -> String {
        format!("{} {}", self.name, self.version).trim_end().to_string()
    }
}

/// Whether two app folders are the same app's.
pub fn same_folder(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b)
}

// ---- reading a zip ------------------------------------------------------------------------------------------------

/// The faults found in a package. The texts are those of check_package.py; only the tests read them, to hold the two
/// readers to the same answers.
#[derive(Default)]
struct Faults {
    kernel: bool,
    others: usize,
    #[cfg(test)]
    said: Vec<String>,
}

impl Faults {
    fn add(&mut self, say: impl FnOnce() -> String) {
        self.others += 1;
        self.say(say);
    }

    #[cfg(test)]
    fn say(&mut self, say: impl FnOnce() -> String) {
        let text = say();
        if !self.said.contains(&text) {
            self.said.push(text);
        }
    }

    #[cfg(not(test))]
    fn say(&mut self, _say: impl FnOnce() -> String) {}
}

/// A package's files by their paths below its folder, with "/" between the parts; a folder ends with "/" and has none.
type Files = BTreeMap<String, Option<Vec<u8>>>;

/// What a system adds to a zip by itself: passed over everywhere.
fn is_junk(path: &str) -> bool {
    path.split('/').any(|p| {
        let p = p.to_lowercase();
        ["__macosx", ".ds_store", "thumbs.db", "desktop.ini"].contains(&p.as_str()) || p.starts_with("._")
    })
}

/// The zip's members, and the bytes from its first one on: something can stand before the zip.
fn zip_of(data: &[u8]) -> Option<(&[u8], Vec<Member>)> {
    if let Some(list) = members(data) {
        return Some((data, list));
    }
    let from = data.len().saturating_sub(65_557);
    let end = (from..data.len().saturating_sub(21)).rev().find(|&i| data[i..i + 4] == *b"PK\x05\x06")?;
    let before = end.checked_sub(le(data, end + 12, 4)?)?.checked_sub(le(data, end + 16, 4)?)?;
    let data = data.get(before..)?;
    Some((data, members(data)?))
}

/// Where a member gives its sizes in the 64-bit form.
fn zip64(m: &Member) -> Option<usize> {
    let mut at = 0;
    while let (Some(kind), Some(size)) = (le(&m.extra, at, 2), le(&m.extra, at + 2, 2)) {
        if kind == 1 {
            return Some(at + 4);
        }
        at += 4 + size;
    }
    None
}

/// A member's size: that of the 64-bit form where the list says so.
fn size_of(m: &Member) -> u64 {
    match zip64(m) {
        Some(at) if m.size == 0xFFFF_FFFF => le(&m.extra, at, 8).unwrap_or(m.size) as u64,
        _ => m.size as u64,
    }
}

/// The first bytes of a member, however large it says it is.
fn head(data: &[u8], m: &Member) -> Option<Vec<u8>> {
    use std::io::Read;
    const MOST: usize = 64 << 10;
    let begin = m.at + 30 + le(data, m.at + 26, 2)? + le(data, m.at + 28, 2)?;
    let rest = data.get(begin..).filter(|_| m.flags & 1 == 0)?;
    let mut out = Vec::new();
    match m.method {
        0 => out.extend_from_slice(&rest[..rest.len().min(MOST).min(m.size)]),
        8 => {
            let _ = flate2::read::DeflateDecoder::new(rest).take(MOST as u64).read_to_end(&mut out);
        }
        _ => return None,
    }
    Some(out)
}

/// The zip's files below its one top folder, each unpacked; none when a fault leaves nothing to go on with.
fn unpack(whole: &[u8], data: &[u8], list: &[Member], file: &str, faults: &mut Faults) -> Option<Files> {
    let broken = |faults: &mut Faults| faults.add(|| format!("{file}: not a zip file, or damaged. Make the zip again."));
    if !whole.starts_with(b"PK\x03\x04") || whole.len() != data.len() || list.iter().map(|m| m.at).min() != Some(0) {
        broken(faults);
        return None;
    }
    let mut files = Files::new();
    let (mut total, mut largest, mut stop) = (0u64, (0u64, String::new()), false);
    for m in list {
        let name = m.name.replace('\\', "/");
        let size = size_of(m);
        total = total.saturating_add(size);
        largest = largest.max((size, name.clone()));
        if is_junk(&name) {
            continue;
        }
        let parts: Vec<&str> = name.trim_end_matches('/').split('/').collect();
        if name.starts_with('/') || parts[0].contains(':') || parts.iter().any(|p| ["", ".", ".."].contains(p)) {
            faults.add(|| format!("{}: the path leads out of the package. Use only files inside the package folder.", shown(&name)));
            continue;
        }
        // the kind of file is in the high half: none given, a plain file, a folder; anything else is a link or a device
        if ![0, 0o100_000, 0o040_000].contains(&((m.attributes >> 16) & 0o170_000)) {
            faults.add(|| format!("{}: a link, not a file. Put the file itself there.", shown(&name)));
            continue;
        }
        if name.ends_with('/') {
            files.entry(name).or_insert(None);
            continue;
        }
        if files.contains_key(&name) {
            faults.add(|| format!("{}: in the zip twice. Make the zip again.", shown(&name)));
            continue;
        }
        let mut bytes = Vec::new();
        if m.flags & 1 != 0 {
            faults.add(|| format!("{file}: protected with a password. Make the zip without a password."));
            stop = true;
        } else if ![0, 8].contains(&m.method) || zip64(m).is_some() {
            faults.add(|| format!("{file}: this kind of zip is not supported. Make the zip again as in step 5 of MAKING_A_PACKAGE.md."));
            stop = true;
        } else if total <= MAX_BYTES {
            match content(data, m) {
                Some(b) => bytes = b,
                None => {
                    faults.add(|| format!("{}: damaged in the zip. Make the zip again.", shown(&name)));
                    stop = true;
                }
            }
        }
        files.insert(name, Some(bytes));
    }
    if total > MAX_BYTES {
        faults.add(|| format!("The package holds {:.1} MB, unpacked. The limit is 10 MB. The largest file is {}.", total as f64 / 1_048_576.0, shown(&largest.1)));
        return None;
    }
    if stop {
        return None;
    }
    // a zip of the folder's content has no top folder
    if files.keys().any(|n| !n.contains('/')) {
        return Some(files);
    }
    let mut tops: Vec<&str> = files.keys().filter_map(|n| n.split('/').next()).collect();
    tops.dedup();
    if tops.len() > 1 {
        faults.add(|| format!("The zip holds more than one folder: {}. Zip one package folder.", shown(&tops.join(", "))));
        return None;
    }
    Some(below(files))
}

/// The files without the first part of their paths.
fn below(files: Files) -> Files {
    files.into_iter().filter_map(|(n, d)| n.split_once('/').filter(|(_, r)| !r.is_empty()).map(|(_, r)| (r.to_string(), d))).collect()
}

// ---- package.ini ----------------------------------------------------------------------------------------------------

fn is_letter(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '\u{c0}'..='\u{d6}' | '\u{d8}'..='\u{f6}' | '\u{f8}'..='\u{17f}')
}

/// Letters, digits, single spaces and . - _ ' & +, beginning with a letter or digit.
fn is_text(value: &str, most: usize) -> bool {
    let mut space = true;
    value.chars().enumerate().all(|(i, c)| {
        let fits = is_letter(c) || i > 0 && (".-_'&+".contains(c) || c == ' ' && !space);
        space = c == ' ';
        fits
    }) && !space
        && value.chars().count() <= most
}

/// The rule of the line `name`: a dot only inside a word.
fn is_name(value: &str) -> bool {
    is_text(value, MAX_NAME) && !value.ends_with('.') && !value.contains(". ")
}

/// Three numbers of up to four digits, without zeros in front.
fn is_version(value: &str) -> bool {
    let parts: Vec<&str> = value.split('.').collect();
    parts.len() == 3 && parts.iter().all(|p| (1..=4).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_digit()) && (p.len() == 1 || !p.starts_with('0')))
}

/// A name with only its small letters and digits, for telling whether two are the same to the eye.
fn plain(name: &str) -> String {
    name.to_lowercase().chars().filter(|c| c.is_ascii_alphanumeric()).collect()
}

/// A character that is not visible, or that a line of package.ini cannot hold.
fn is_hidden(c: char) -> bool {
    matches!(c, '\0'..='\u{8}' | '\n'..='\u{1f}' | '\u{7f}'..='\u{9f}' | '\u{2028}' | '\u{2029}' | '\u{feff}')
}

/// A value as the checker prints it: what is not visible as its number, a long text cut.
fn shown(value: &str) -> String {
    let text: String = value.chars().map(|c| if is_hidden(c) || c != ' ' && c.is_whitespace() { format!("\\x{:02x}", c as u32) } else { c.to_string() }).collect();
    if text.chars().count() <= 120 {
        text
    } else {
        text.chars().take(117).collect::<String>() + "..."
    }
}

/// The lines of a package.ini in any state, for telling what the zip is and what to show of it: characters that are not
/// visible left out, the first value of each line.
fn loose_lines(data: &[u8]) -> BTreeMap<String, String> {
    let wide = |rest: &[u8], one: fn([u8; 2]) -> u16| String::from_utf16_lossy(&rest.chunks_exact(2).map(|p| one([p[0], p[1]])).collect::<Vec<_>>());
    let text = match data {
        [0xff, 0xfe, rest @ ..] => wide(rest, u16::from_le_bytes),
        [0xfe, 0xff, rest @ ..] => wide(rest, u16::from_be_bytes),
        _ => String::from_utf8_lossy(data).to_string(),
    };
    let mut out = BTreeMap::new();
    for line in text.split(['\r', '\n']) {
        let line: String = line.chars().filter(|c| !is_hidden(*c)).collect();
        if let Some((key, value)) = line.split_once('=') {
            out.entry(key.trim().to_lowercase()).or_insert_with(|| value.trim().to_string());
        }
    }
    out
}

/// Reads package.ini by the rules and adds what is wrong with it.
fn check_ini(data: &[u8], faults: &mut Faults) {
    // the values that are in order, and the line each known key stands in
    let (mut good, mut seen): (BTreeMap<&str, &str>, BTreeMap<&str, usize>) = Default::default();
    let data = data.strip_prefix(b"\xef\xbb\xbf").unwrap_or(data);
    let Some(text) = std::str::from_utf8(data).ok().filter(|t| !t.contains('\0')) else {
        return faults.add(|| "package.ini: not saved as UTF-8. Save it again with the encoding UTF-8.".to_string());
    };
    let blank = [' ', '\t'];
    let (mut section, mut other, mut said, mut hidden) = (false, false, false, false);
    for (at, line) in text.split('\n').enumerate() {
        let at = at + 1;
        let line = line.strip_suffix('\r').unwrap_or(line).trim_matches(blank);
        if let Some(c) = line.chars().find(|c| is_hidden(*c)) {
            faults.add(|| format!("package.ini line {at}: contains a character that is not visible ({:02x}). Type the line again.", c as u32));
            (said, hidden) = (true, true);
            continue;
        }
        if line.starts_with("```") {
            faults.add(|| format!("package.ini line {at}: delete this line. ``` does not belong to the file."));
            continue;
        }
        if line.is_empty() || line.starts_with([';', '#']) {
            continue;
        }
        let twice = |faults: &mut Faults, key: &str| faults.add(|| format!("package.ini line {at}: \"{key}\" is there twice. Delete one."));
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            if name.trim_matches(blank) != "package" {
                (section, other) = (false, true);
                faults.add(|| format!("package.ini line {at}: \"{}\" is not a known section. Delete it. Only [package] is allowed.", shown(line)));
            } else if section {
                twice(faults, "[package]");
            } else {
                (section, other) = (true, false);
            }
            continue;
        }
        if other {
            continue;
        }
        if !section {
            if !said {
                faults.add(|| format!("package.ini line {at}: the line [package] must stand above this line."));
            }
            said = true;
        }
        let Some((key, value)) = line.split_once('=').map(|(k, v)| (k.trim_matches(blank), v.trim_matches(blank))).filter(|(k, _)| !k.is_empty()) else {
            faults.add(|| format!("package.ini line {at}: \"{}\" is not in the form: name = value", shown(line)));
            continue;
        };
        if !LINES.iter().any(|(k, _)| *k == key) {
            faults.add(|| format!("package.ini line {at}: \"{}\" is not a known line. Known lines: {}.", shown(key), LINES.map(|(k, _)| k).join(", ")));
        } else if seen.contains_key(key) {
            twice(faults, key);
        } else {
            seen.insert(key, at);
            if check_value(key, value, at, faults) {
                good.insert(key, value);
            }
        }
    }
    for (key, _) in LINES.iter().filter(|(k, _)| !seen.contains_key(k) && !hidden) {
        faults.add(|| format!("package.ini: the line \"{key}\" is missing. Add it, for example: {key} = {}", example(key)));
    }
    if let Some(toolkit) = good.get("toolkit") {
        let first = LINES.iter().filter(|(k, _)| seen.contains_key(k)).map(|(_, first)| *first).max_by_key(|v| version_numbers(v)).unwrap_or(FIRST_TOOLKIT);
        if *toolkit != first {
            faults.add(|| format!("package.ini line {}: this package requires Toolkit {first}. Write: toolkit = {first}", seen["toolkit"]));
        }
    }
}

fn example(key: &str) -> &'static str {
    match key {
        "kind" => KIND,
        "name" => "Example App",
        "version" => "1.0.0",
        "author" => "Example Author",
        _ => FIRST_TOOLKIT,
    }
}

fn check_value(key: &str, value: &str, at: usize, faults: &mut Faults) -> bool {
    let most = if key == "name" { MAX_NAME } else { MAX_AUTHOR };
    match key {
        "kind" if value != KIND => faults.add(|| format!("package.ini line {at}: kind \"{}\" is not valid. Write: kind = {KIND}", shown(value))),
        "name" | "author" if !is_text(value, most) => faults.add(|| {
            format!("package.ini line {at}: {key} \"{}\" is not valid. Use 1 to {most} letters, digits, single spaces and . - _ ' & + and begin with a letter or digit.", shown(value))
        }),
        "name" if !is_name(value) => faults.add(|| format!("package.ini line {at}: name \"{}\" is not valid. A dot is allowed only inside a word.", shown(value))),
        "name" if PRODUCTS.iter().any(|p| plain(p) == plain(value)) => {
            faults.add(|| format!("package.ini line {at}: the name \"{}\" is used by the radio's software. Choose another name.", shown(value)))
        }
        "version" | "toolkit" if !is_version(value) => faults.add(|| format!("package.ini line {at}: {key} \"{}\" is not valid. Use three numbers with dots, for example 1.0.2.", shown(value))),
        _ => return true,
    }
    false
}

// ---- the files ------------------------------------------------------------------------------------------------------

/// Which files there are and what they are called: the app folder with what is in it, and package.ini.
fn check_files(files: Files, faults: &mut Faults) -> (Option<(String, Files)>, Option<Vec<u8>>) {
    let mut files: Files = files.into_iter().filter(|(n, _)| !n.starts_with('.')).collect();
    let mut ini = files.get("package.ini").cloned().flatten();
    if ini.is_none() {
        let last = |n: &str| n.rsplit('/').next().unwrap_or(n).to_lowercase();
        let near = files.iter().find(|(n, d)| d.is_some() && ["package.ini", "package.ini.txt"].contains(&last(n).as_str())).map(|(n, _)| n.clone());
        match near {
            Some(n) if n.contains('/') => {
                faults.add(|| format!("{}: package.ini is a folder too deep. Check and zip the folder that holds package.ini.", shown(&n)));
                return (None, None);
            }
            Some(n) => {
                faults.add(|| format!("{}: wrong name. Rename it to package.ini.", shown(&n)));
                ini = files.remove(&n).flatten();
            }
            None => faults.add(|| "package.ini is missing. Put it directly in the package folder.".to_string()),
        }
    }
    for name in files.keys().filter(|n| !n.contains('/') && *n != "package.ini") {
        let low = name.to_lowercase();
        let known = ["license", "copying", "notice", "readme"].contains(&low.as_str()) || [".txt", ".md"].iter().any(|e| low.len() > e.len() && low.ends_with(e));
        if !known {
            faults.add(|| format!("{}: not allowed beside package.ini. Files for the radio go into the app folder.", shown(name)));
        }
    }
    let mut folders: Vec<&str> = files.keys().filter_map(|n| n.split_once('/').map(|(f, _)| f)).collect();
    folders.dedup();
    let app = match folders.as_slice() {
        [] => {
            faults.add(|| "The app folder is missing. Put the folder with the app's files beside package.ini.".to_string());
            return (None, ini);
        }
        [one] => one.to_string(),
        more => {
            faults.add(|| format!("More than one folder beside package.ini: {}. A package has one app folder.", shown(&more.join(", "))));
            return (None, ini);
        }
    };
    if !is_folder(&app) {
        faults.add(|| format!("{}: not a valid name for the app folder. Use 3 to 30 letters and digits and begin with a capital letter, for example ExampleApp.", shown(&app)));
    }
    let inside = below(files);
    check_names(&app, &inside, faults);
    (Some((app, inside)), ini)
}

/// 3 to 30 letters and digits, the first a capital letter.
fn is_folder(name: &str) -> bool {
    (3..=30).contains(&name.len()) && name.bytes().all(|b| b.is_ascii_alphanumeric()) && name.starts_with(|c: char| c.is_ascii_uppercase())
}

/// Up to 60 letters, digits and . _ -, no dot at the beginning or the end, no - at the beginning.
fn is_file_name(name: &str) -> bool {
    let fits = |b: u8| b.is_ascii_alphanumeric() || b"._-".contains(&b);
    !name.is_empty() && name.len() <= MAX_FILE_NAME && name.bytes().all(fits) && !name.starts_with(['.', '-']) && !name.ends_with('.')
}

fn check_names(app: &str, inside: &Files, faults: &mut Faults) {
    let needed = [format!("{app}Meta.lua"), format!("{app}Applet.lua")];
    for right in needed.iter().filter(|r| !inside.contains_key(*r)) {
        let like = |want: String| inside.keys().filter(|n| n.to_lowercase() == want).next_back();
        match like(right.to_lowercase()).or_else(|| like(right.to_lowercase() + ".txt")) {
            Some(near) => faults.add(|| format!("{app}/{}: wrong name. Rename it to {right}.", shown(near))),
            None => faults.add(|| format!("{app}/{right}: missing. The name is the app folder's name with Meta.lua or Applet.lua, capital letters included.")),
        }
    }
    // every file and folder, by its path in small letters
    let mut paths: BTreeMap<String, (String, bool)> = BTreeMap::new();
    for name in inside.iter().filter(|(_, d)| d.is_some()).map(|(n, _)| n) {
        let full = format!("{app}/{name}");
        let parts: Vec<&str> = name.split('/').collect();
        let (last, low) = (parts[parts.len() - 1], name.to_lowercase());
        if parts.iter().any(|p| !is_file_name(p)) {
            faults.add(|| format!("{}: not a valid name. Use up to 60 letters, digits and . _ - without a dot at the beginning or the end.", shown(&full)));
        } else if full.len() > MAX_PATH {
            faults.add(|| format!("{}: the path is longer than 90 characters. Shorten it.", shown(&full)));
        } else if [".lua.txt", ".png.txt", ".txt.txt"].iter().any(|e| low.ends_with(e)) && !needed.iter().any(|n| n.to_lowercase() == low[..low.len() - 4]) {
            faults.add(|| format!("{}: wrong name. Rename it to {}.", shown(&full), &last[..last.len() - 4]));
        }
        for i in 1..=parts.len() {
            let now = (parts[..i].join("/"), i == parts.len());
            let first = paths.entry(now.0.to_lowercase()).or_insert_with(|| now.clone());
            if *first != now {
                faults.add(|| format!("{app}/{}: the same name as {app}/{} except for capital letters. Rename one.", shown(&now.0), shown(&first.0)));
            }
        }
        // a firmware update of the radio keeps the files of such folders and deletes the rest of the app
        for (i, _) in parts[..parts.len() - 1].iter().enumerate().filter(|(_, p)| ["etc", "root"].contains(p)) {
            faults.add(|| format!("{app}/{}: a folder in the app folder cannot be named etc or root. Rename it.", shown(&parts[..=i].join("/"))));
        }
        if low == "loadpriority.lua" {
            faults.add(|| format!("{}: loadPriority.lua is not allowed. An error in it stops every app on the radio. Delete it.", shown(&full)));
        } else if last.ends_with("settings.lua") || last.eq_ignore_ascii_case("settings.lua") {
            faults.add(|| format!("{}: a name that ends in settings.lua is not allowed. First values go into defaultSettings() in the Meta file.", shown(&full)));
        }
    }
    for name in inside.iter().filter(|(_, d)| d.is_none()).map(|(n, _)| n) {
        if !inside.keys().any(|n| n.starts_with(name.as_str()) && n != name) {
            faults.add(|| format!("{}: an empty folder. Delete it.", shown(&format!("{app}/{}", name.trim_end_matches('/')))));
        }
    }
    if paths.len() > MAX_FILES {
        faults.add(|| format!("{} files and folders in the app folder. The limit is 500.", paths.len()));
    }
}

/// A Linux kernel for ARM (as image, zImage or uImage) or a kernel module, also packed with gzip.
fn is_kernel(data: &[u8]) -> bool {
    use std::io::Read;
    let mut out = Vec::new();
    let data = if data.starts_with(b"\x1f\x8b") {
        let _ = flate2::read::GzDecoder::new(data).take(4 * MAX_BYTES).read_to_end(&mut out);
        &out
    } else {
        data
    };
    let module = data.starts_with(b"\x7fELF") && matches!(data.get(16..18), Some(b"\x01\x00" | b"\x00\x01")) && data.windows(8).any(|w| w == b".modinfo");
    module || data.starts_with(b"\xd3\xf0\x21\xe3") || data.starts_with(b"\x27\x05\x19\x56") || data.get(0x24..0x28) == Some(b"\x18\x28\x6f\x01")
}

// ---- a whole package ------------------------------------------------------------------------------------------------

/// One file for the radio: its path below the app folder.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct File {
    pub(crate) path: String,
    pub(crate) bytes: Vec<u8>,
}

/// Reads a zip. None when it is not a package of this kind: no zip, or no package.ini that says `kind = 3rd party`. A
/// package of this kind with a fault is given too, as not valid. With it, what goes on the radio: package.ini and the
/// files.
fn read(whole: &[u8], path: &Path, toolkit: &str, faults: &mut Faults) -> Option<(Package, Vec<u8>, Vec<File>)> {
    let (data, list) = zip_of(whole)?;
    let named = |n: &str| !is_junk(n) && n.rsplit('/').next().is_some_and(|l| l.eq_ignore_ascii_case("package.ini"));
    let (_, ini) = list.iter().map(|m| (m.name.replace('\\', "/"), m)).filter(|(n, _)| named(n)).min_by_key(|(n, _)| n.matches('/').count())?;
    let lines = loose_lines(&head(data, ini)?);
    let line = |k: &str| lines.get(k).cloned().unwrap_or_default();
    if !line("kind").eq_ignore_ascii_case(KIND) {
        return None;
    }
    let file = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let named = is_name(&line("name"));
    let mut p = Package {
        path: path.to_path_buf(),
        folder: String::new(),
        name: if named { line("name") } else { file.clone() },
        version: Some(line("version")).filter(|v| named && is_version(v)).unwrap_or_default(),
        author: Some(line("author")).filter(|a| is_text(a, MAX_AUTHOR)).unwrap_or_default(),
        kb: 0,
        verdict: Verdict::NotValid,
    };
    if line("kind") == KIND && is_version(&line("toolkit")) && newer(&line("toolkit"), toolkit) {
        p.verdict = Verdict::NeedsToolkit(line("toolkit"));
        return Some((p, Vec::new(), Vec::new()));
    }
    // a zip larger than any package is not unpacked
    let Some(files) = (whole.len() <= MAX_ZIP).then(|| unpack(whole, data, &list, &file, faults)).flatten() else {
        return Some((p, Vec::new(), Vec::new()));
    };
    let (app, ini) = check_files(files, faults);
    if let Some(ini) = &ini {
        check_ini(ini, faults);
    }
    let Some((app, inside)) = app else { return Some((p, Vec::new(), Vec::new())) };
    let files: Vec<File> = inside.into_iter().filter_map(|(path, d)| d.map(|bytes| File { path, bytes })).collect();
    for f in files.iter().filter(|f| is_kernel(&f.bytes)) {
        faults.kernel = true;
        faults.say(|| format!("{app}/{}: contains a kernel or a kernel module. It cannot be installed. Delete it.", shown(&f.path)));
    }
    if faults.others == 0 {
        p.verdict = if faults.kernel { Verdict::Kernel } else { Verdict::Good };
        p.folder = app;
        p.kb = files.iter().map(|f| f.bytes.len() as u64).sum::<u64>().div_ceil(1024) + files.len() as u64;
    }
    Some((p, ini.unwrap_or_default(), files))
}

/// The package in a zip of the folder; none when it is no package of this kind. `toolkit` is this program's version.
pub fn describe(data: &[u8], path: &Path, toolkit: &str) -> Option<Package> {
    read(data, path, toolkit, &mut Faults::default()).map(|(p, _, _)| p)
}

/// Puts the packages in order: by name, the versions of one app together, newest first.
pub fn sort(list: &mut [Package]) {
    let app = |p: &Package| if p.folder.is_empty() { plain(&p.name) } else { p.folder.to_lowercase() };
    // an app has the place of its newest package's name
    let mut place: BTreeMap<String, (Vec<u64>, String)> = BTreeMap::new();
    for p in list.iter() {
        let now = (version_numbers(&p.version), p.name.to_lowercase());
        let had = place.entry(app(p)).or_insert_with(|| now.clone());
        if now.0 > had.0 {
            *had = now;
        }
    }
    list.sort_by_key(|p| (place[&app(p)].1.clone(), app(p), std::cmp::Reverse(version_numbers(&p.version)), p.path.clone()));
}

/// The names of the app folders an Apps package has files in, from its VERSION.
pub fn apps_names(version_file: &str) -> Vec<String> {
    let mut names: Vec<String> = version_file.lines().filter_map(|l| l.strip_prefix("file /mnt/sbdata/applets/")?.split_once('/').map(|(n, _)| n.to_string())).collect();
    names.sort();
    names.dedup();
    names
}

/// A package opened for an install.
#[derive(Clone, Debug)]
pub struct Opened {
    pub package: Package,
    pub(crate) ini: Vec<u8>,
    pub(crate) files: Vec<File>,
}

/// Opens a package that was selected, and looks that it still is the one that was listed. The error is a whole plain
/// sentence.
pub fn open(listed: &Package, toolkit: &str) -> Result<Opened, String> {
    let data = std::fs::read(&listed.path).map_err(|_| "The file could not be read.".to_string())?;
    match read(&data, &listed.path, toolkit, &mut Faults::default()) {
        Some((package, ini, files)) if package == *listed && package.verdict == Verdict::Good => Ok(Opened { package, ini, files }),
        _ => Err("This file is damaged. Download it again.".to_string()),
    }
}

// ---- what a radio has, and whether a package can go on it -------------------------------------------------------------

/// An app of another maker on a radio, from its receipt.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Installed {
    pub folder: String,
    pub name: String,
    pub version: String,
    pub author: String,
    /// Its receipt is whole and every file on it is there with its size.
    pub whole: bool,
    pub kb: u64,
}

impl Installed {
    /// "Example App 1.0.0".
    pub fn title(&self) -> String {
        format!("{} {}", self.name, self.version).trim_end().to_string()
    }
}

/// What a cut-off left beside the apps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum What {
    /// The folder an install was copying to.
    New,
    /// The version an update was replacing.
    Old,
    /// The app a Remove had begun to delete. It is not loaded any more.
    Gone,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Left {
    pub what: What,
    /// Its version is empty when the copy had not got that far.
    pub app: Installed,
}

/// What a radio said about these packages when it was read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OnRadio {
    /// The radio answered.
    pub read: bool,
    /// The Apps package is on it and switched on; the first line of its version file.
    pub on: bool,
    pub apps: String,
    /// The folder of apps the radio uses now is the one of the next start.
    pub tree: bool,
    /// The firmware that folder was made for, and the radio's.
    pub made: String,
    pub firmware: String,
    /// The room on the volume of the apps; none when it could not be read.
    pub free_kb: Option<u64>,
    /// The app folders the Apps package has files in, and every other folder that is somebody's.
    pub apps_names: Vec<String>,
    pub names: Vec<String>,
    pub installed: Vec<Installed>,
    pub left: Vec<Left>,
    /// The app folders that were put in place since the radio started: the interface has not loaded them.
    pub waits: Vec<String>,
}

impl OnRadio {
    /// Reads the `third.` lines of the radio's answer (of the fixed command `state`, radio.sh).
    pub fn from_lines(text: &str) -> OnRadio {
        let mut r = OnRadio::default();
        // the lines of an app, or of what was left of one, follow the line that names it: "app", "left" or none
        let mut of = "";
        let words = |v: &str| v.split_whitespace().map(str::to_string).collect::<Vec<_>>();
        for (key, value) in text.lines().filter_map(|l| l.trim().strip_prefix("third.")?.split_once('=')).map(|(k, v)| (k.trim(), v.trim())) {
            match key {
                "on" => (r.read, r.on) = (true, value == "yes"),
                "apps" => r.apps = value.to_string(),
                "tree" => r.tree = value == "yes",
                "made" => r.made = value.to_string(),
                "firmware" => r.firmware = value.to_string(),
                "free" => r.free_kb = value.parse().ok(),
                "apps_names" => r.apps_names = words(value),
                "names" => r.names = words(value),
                "waits" => r.waits = words(value),
                "app" => {
                    of = "";
                    if let [folder, whole, kb] = words(value).as_slice() {
                        // the applets in use can be an older copy of the volume's: the first counts
                        if is_folder(folder) && !r.installed.iter().any(|a| a.folder == *folder) {
                            r.installed.push(Installed { folder: folder.clone(), name: folder.clone(), whole: whole == "yes", kb: kb.parse().unwrap_or(0), ..Default::default() });
                            of = "app";
                        }
                    }
                }
                "left" => {
                    of = "";
                    let what = [(".new", What::New), (".old", What::Old), (".gone", What::Gone)];
                    let found = what.into_iter().find_map(|(end, w)| Some((value.strip_prefix('.')?.strip_suffix(end)?, w)));
                    if let Some((folder, what)) = found.filter(|(f, _)| is_folder(f)) {
                        r.left.push(Left { what, app: Installed { folder: folder.to_string(), name: folder.to_string(), ..Default::default() } });
                        of = "left";
                    }
                }
                "of.name" | "of.version" | "of.author" => {
                    let app = if of == "app" { r.installed.last_mut() } else { r.left.last_mut().filter(|_| of == "left").map(|l| &mut l.app) };
                    let Some(app) = app else { continue };
                    match key {
                        "of.name" if is_name(value) => app.name = value.to_string(),
                        "of.version" if is_version(value) => app.version = value.to_string(),
                        "of.author" if is_text(value, MAX_AUTHOR) => app.author = value.to_string(),
                        _ => {}
                    }
                }
                _ => {}
            }
        }
        r.installed.sort_by_key(|a| a.name.to_lowercase());
        r
    }

    pub fn app(&self, folder: &str) -> Option<&Installed> {
        self.installed.iter().find(|a| same_folder(&a.folder, folder))
    }

    /// The app whose install was cut off, with the version that was being installed.
    pub fn interrupted(&self) -> Option<&Installed> {
        let new = self.left.iter().find(|l| l.what == What::New && !l.app.version.is_empty()).map(|l| &l.app);
        // the new version is in place, and the old one was not cleared away
        let old = || self.left.iter().filter(|l| l.what == What::Old).find_map(|l| self.app(&l.app.folder));
        new.or_else(old).or_else(|| self.installed.iter().find(|a| !a.whole)).filter(|a| !a.version.is_empty())
    }

    /// The first app that is in place and runs only after a restart.
    pub fn waiting(&self) -> Option<&Installed> {
        self.installed.iter().find(|a| self.waits.contains(&a.folder))
    }

    /// What Remove is offered for: the apps, and what an install or a Remove that was cut off left.
    pub fn removable(&self) -> Vec<Installed> {
        let mut out = self.installed.clone();
        for l in &self.left {
            if !l.app.version.is_empty() && !out.iter().any(|a| a.folder == l.app.folder) {
                out.push(l.app.clone());
            }
        }
        out.sort_by_key(|a| a.name.to_lowercase());
        out
    }
}

/// Why a package cannot be installed, in the words of its line in the list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    NeedsToolkit(String),
    NotValid,
    Kernel,
    ReplacesApps,
    NameInUse,
    RequiresApps,
    RequiresNewerApps,
    RestartFirst,
    NoRoom,
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Refusal::NeedsToolkit(v) => write!(f, "needs Toolkit {v} or newer"),
            Refusal::NotValid => write!(f, "not valid"),
            Refusal::Kernel => write!(f, "contains a kernel"),
            Refusal::ReplacesApps => write!(f, "replaces files of the Apps package"),
            Refusal::NameInUse => write!(f, "name already in use"),
            Refusal::RequiresApps => write!(f, "requires the Apps package"),
            Refusal::RequiresNewerApps => write!(f, "requires Apps {OLDEST_APPS} or newer"),
            Refusal::RestartFirst => write!(f, "restart the radio first"),
            Refusal::NoRoom => write!(f, "not enough space"),
        }
    }
}

/// Why the package cannot go on this radio, the room left out (`fits`); none when it can. `folder_apps`: the app folders of
/// the Apps package in the packages folder, for a radio that has none.
pub fn refusal(p: &Package, radio: &OnRadio, folder_apps: &[String]) -> Option<Refusal> {
    match &p.verdict {
        Verdict::NeedsToolkit(v) => return Some(Refusal::NeedsToolkit(v.clone())),
        Verdict::NotValid => return Some(Refusal::NotValid),
        Verdict::Kernel => return Some(Refusal::Kernel),
        Verdict::Good => {}
    }
    let ours = if radio.apps.is_empty() { folder_apps } else { &radio.apps_names };
    let has = |list: &[String]| list.iter().any(|n| same_folder(n, &p.folder));
    if has(ours) {
        return Some(Refusal::ReplacesApps);
    }
    // an app of another author, or one whose folder is written with other capitals: that one has to go first
    let other = radio.app(&p.folder).is_some_and(|a| a.folder != p.folder || a.author != p.author);
    if other || has(&radio.names) || ours.iter().chain(&radio.names).any(|n| plain(n) == plain(&p.name)) {
        return Some(Refusal::NameInUse);
    }
    if !radio.read {
        return None;
    }
    let version = crate::apps::short_version(&radio.apps);
    // apps made for another firmware are not in use, and a restart does not change that
    if !radio.on || version.is_empty() || !radio.made.is_empty() && radio.made != radio.firmware {
        return Some(Refusal::RequiresApps);
    }
    if newer(OLDEST_APPS, &version) {
        return Some(Refusal::RequiresNewerApps);
    }
    (!radio.tree).then_some(Refusal::RestartFirst)
}

/// Whether there is room for all of these packages, one after the other: each is copied beside the version it replaces, and
/// afterward there is still room for an update of the Apps package, which copies every app once more.
pub fn fits(picks: &[&Package], radio: &OnRadio) -> bool {
    let Some(free) = radio.free_kb else { return true };
    let mut free = free as i64;
    let mut after: i64 = radio.installed.iter().map(|a| a.kb as i64).sum();
    for p in picks {
        let (new, old) = (p.kb as i64, radio.app(&p.folder).map_or(0, |a| a.kb as i64));
        if new > free {
            return false;
        }
        free -= new - old;
        after += new - old;
    }
    picks.is_empty() || free >= after + APPS_UPDATE_KB
}

#[cfg(test)]
mod radio_tests;
#[cfg(test)]
mod stand_in;
#[cfg(test)]
mod tests;
