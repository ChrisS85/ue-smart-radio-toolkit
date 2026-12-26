// online.rs - the Toolkit's check for online updates: what the newest release on GitHub holds, which of its files are new for this PC, their download with GitHub's own checksum, and the exe's change for a new one; nothing here runs unless the button is pressed
//
// GitHub gives each file's name, size,
// SHA-256 and address without a login. The packages carry their version in their names; the Toolkit's stands in the
// release's small file `versions.txt` ("UESmartRadioToolkit.exe 1.1.69"), and a release without that file offers no Toolkit.
use crate::package::{self, Kind};
use sha2::{Digest, Sha256};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

const NEWEST: &str = "https://api.github.com/repos/HieronymusFox/ue-smart-radio-toolkit/releases/latest";
const FILES: &str = "https://github.com/HieronymusFox/ue-smart-radio-toolkit/releases/download/";
/// The page a Linux user is told of.
#[cfg_attr(windows, allow(dead_code))]
pub const PAGE: &str = "github.com/HieronymusFox/ue-smart-radio-toolkit";
const PROGRAM: &str = "UESmartRadioToolkit.exe";
const VERSIONS: &str = "versions.txt";
/// No file of a release is near this size; a longer answer is not read to its end.
const MOST: u64 = 200 * 1024 * 1024;

/// Why something did not come from the site.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Miss {
    /// No connection, or the site does not have it (a page that is gone answers 404).
    Gone,
    /// It began and did not come whole, or is not the file the release names.
    Broken,
    /// It could not be written on this PC.
    NotSaved,
    Stopped,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum What {
    Toolkit,
    Package(Kind),
}

/// One file of the release that the Toolkit can use.
#[derive(Clone, PartialEq, Debug)]
pub struct Offer {
    pub what: What,
    pub name: String,
    pub version: String,
    pub size: u64,
    pub sha256: String,
    pub url: String,
    /// This PC does not have it, nor a newer one.
    pub new: bool,
}

/// Where the check asks, and what every file's address has to begin with. UESR_UPDATE_SITE names another place for tests.
fn site() -> (String, String) {
    match std::env::var("UESR_UPDATE_SITE") {
        Ok(s) if !s.is_empty() => (format!("{s}/latest"), format!("{s}/")),
        _ => (NEWEST.to_string(), FILES.to_string()),
    }
}

/// A version as the files have them: "1.0.16", "2.2.1.384_hf".
fn is_version(v: &str) -> bool {
    !v.is_empty() && v.len() < 40 && v.starts_with(|c: char| c.is_ascii_digit()) && v.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_')
}

/// What a file of the release is, by its name.
fn known(name: &str) -> Option<(Kind, &str)> {
    let stem = name.strip_suffix(".zip")?;
    let (kind, version) = [("wifi-", Kind::Wifi), ("kernel-", Kind::Kernel), ("standaloneradioapps-", Kind::Apps)].into_iter().find_map(|(p, k)| stem.strip_prefix(p).map(|v| (k, v)))?;
    is_version(version).then_some((kind, version))
}

struct Asset {
    name: String,
    size: u64,
    sha256: String,
    url: String,
}

/// The files of GitHub's answer that name a size, a SHA-256 and an address below `files`; every other one is left out.
fn assets(answer: &str, files: &str) -> Option<Vec<Asset>> {
    let v: serde_json::Value = serde_json::from_str(answer).ok()?;
    let list = v.get("assets")?.as_array()?;
    let one = |a: &serde_json::Value| {
        let text = |k: &str| a.get(k).and_then(|x| x.as_str()).map(str::to_string);
        let sha256 = text("digest")?.strip_prefix("sha256:")?.to_ascii_lowercase();
        let url = text("browser_download_url")?;
        let good = sha256.len() == 64 && sha256.chars().all(|c| c.is_ascii_hexdigit()) && url.starts_with(files);
        good.then_some(())?;
        Some(Asset { name: text("name")?, size: a.get("size")?.as_u64().filter(|s| (1..MOST).contains(s))?, sha256, url })
    };
    Some(list.iter().filter_map(one).collect())
}

/// The Toolkit's version in `versions.txt`.
fn program_version(text: &str) -> Option<String> {
    let line = text.lines().find_map(|l| l.trim().strip_prefix(PROGRAM))?;
    let v = line.trim();
    is_version(v).then(|| v.to_string())
}

/// The release's files in the order of the window: the Toolkit, Wi-Fi update, Kernel, Apps; of two of a kind the newer.
/// `have` is what the packages folder holds, `running` this Toolkit's version.
fn offers(list: &[Asset], toolkit: Option<String>, have: &[(Kind, String)], running: &str) -> Vec<Offer> {
    let offer = |a: &Asset, what: What, version: &str, new: bool| Offer { what, name: a.name.clone(), version: version.to_string(), size: a.size, sha256: a.sha256.clone(), url: a.url.clone(), new };
    let mut out = Vec::new();
    if let (Some(v), Some(a)) = (toolkit, list.iter().find(|a| a.name == PROGRAM)) {
        out.push(offer(a, What::Toolkit, &v, package::newer(&v, running)));
    }
    for kind in [Kind::Wifi, Kind::Kernel, Kind::Apps] {
        let mut best: Option<(&Asset, &str)> = None;
        for a in list {
            if let Some((_, v)) = known(&a.name).filter(|(k, _)| *k == kind) {
                if best.is_none_or(|(_, b)| package::newer(v, b)) {
                    best = Some((a, v));
                }
            }
        }
        if let Some((a, v)) = best {
            let old = have.iter().filter(|(k, _)| *k == kind).all(|(_, h)| package::newer(v, h));
            out.push(offer(a, What::Package(kind), v, old));
        }
    }
    out
}

/// Asks the site once. Blocks for up to about a minute; call it from a worker thread.
pub fn check(have: &[(Kind, String)], running: &str) -> Result<Vec<Offer>, Miss> {
    let (newest, files) = site();
    let go = AtomicBool::new(false);
    let answer = String::from_utf8(small(&newest, &go)?).map_err(|_| Miss::Gone)?;
    let list = assets(&answer, &files).ok_or(Miss::Gone)?;
    // the Toolkit's version; without it the release offers its packages only
    let toolkit = list.iter().find(|a| a.name == VERSIONS && a.size < 10_000).and_then(|a| {
        let bytes = small(&a.url, &go).ok()?;
        (hex(&Sha256::digest(&bytes)) == a.sha256).then_some(())?;
        program_version(&String::from_utf8_lossy(&bytes))
    });
    Ok(offers(&list, toolkit, have, running))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// A short answer, whole in memory.
fn small(url: &str, stop: &AtomicBool) -> Result<Vec<u8>, Miss> {
    let mut out = Vec::new();
    get(url, stop, &mut |b| {
        out.extend_from_slice(b);
        out.len() < 4_000_000
    })?;
    Ok(out)
}

/// Downloads one file into `folder` under a name of its own (`<name>.part`), checks its size and its SHA-256 and gives
/// it its name only then; what is not whole is taken away. `said` is told how much of it is there (0 to 1).
pub fn fetch(o: &Offer, folder: &Path, stop: &AtomicBool, said: &mut dyn FnMut(f32)) -> Result<PathBuf, Miss> {
    let part = part_of(o, folder);
    let result = fetch_part(o, &part, stop, said).and_then(|_| {
        let to = folder.join(&o.name);
        std::fs::rename(&part, &to).map(|_| to).map_err(|_| Miss::NotSaved)
    });
    if result.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    result
}

fn part_of(o: &Offer, folder: &Path) -> PathBuf {
    folder.join(format!("{}.part", o.name))
}

fn fetch_part(o: &Offer, part: &Path, stop: &AtomicBool, said: &mut dyn FnMut(f32)) -> Result<(), Miss> {
    let mut file = std::fs::File::create(part).map_err(|_| Miss::NotSaved)?;
    let (mut sum, mut have, mut written) = (Sha256::new(), 0u64, true);
    get(&o.url, stop, &mut |b| {
        have += b.len() as u64;
        sum.update(b);
        written = file.write_all(b).is_ok();
        said(have as f32 / o.size as f32);
        written && have <= o.size
    })
    .map_err(|why| if !written { Miss::NotSaved } else if have > 0 && why == Miss::Gone { Miss::Broken } else { why })?;
    file.sync_all().map_err(|_| Miss::NotSaved)?;
    if have != o.size || hex(&sum.finalize()) != o.sha256 {
        return Err(Miss::Broken);
    }
    Ok(())
}

/// The new Toolkit takes the place of the running one (Windows refuses
/// to overwrite a running program and allows to rename it). `running` is the running exe and `version` its version. The
/// file is downloaded beside it and checked; then the old one gets its version in its name and the new one takes its
/// name, so a shortcut goes on working. The old one stays as the way back. Returns the new one's path.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn renew(o: &Offer, running: &Path, version: &str, stop: &AtomicBool, said: &mut dyn FnMut(f32)) -> Result<PathBuf, Miss> {
    let folder = running.parent().ok_or(Miss::NotSaved)?;
    let part = part_of(o, folder);
    let result = fetch_part(o, &part, stop, said).and_then(|_| put_in_place(&part, running, version).map_err(|_| Miss::NotSaved));
    if result.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    result
}

fn put_in_place(part: &Path, running: &Path, version: &str) -> std::io::Result<PathBuf> {
    let folder = running.parent().unwrap_or(Path::new("."));
    let stem = running.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    // an old one started again ("..._1.1.68.exe") is renewed under the plain name
    let base = stem.strip_suffix(&format!("_{version}")).unwrap_or(&stem).to_string();
    let to = folder.join(format!("{base}.exe"));
    if !to.exists() {
        std::fs::rename(part, &to)?;
        return Ok(to);
    }
    let label = if to == running { version } else { "previous" };
    let old = (1..).map(|n| folder.join(if n == 1 { format!("{base}_{label}.exe") } else { format!("{base}_{label} ({n}).exe") })).find(|p| !p.exists()).expect("a free name");
    std::fs::rename(&to, &old)?;
    if let Err(why) = std::fs::rename(part, &to) {
        // the old one back under its name: the shortcut goes on working
        let _ = std::fs::rename(&old, &to);
        return Err(why);
    }
    Ok(to)
}

// ---- the connection ----------------------------------------------------------------------------------------------
// Windows' own WinHTTP and, on Linux, the curl or wget of the system: they check the site's certificate with the
// system's list and use the system's proxy, and the Toolkit carries no code of its own for that.

#[cfg(windows)]
fn get(url: &str, stop: &AtomicBool, each: &mut dyn FnMut(&[u8]) -> bool) -> Result<(), Miss> {
    use std::ffi::c_void;
    use std::ptr::{null, null_mut};
    type H = *mut c_void;
    #[link(name = "winhttp", kind = "raw-dylib")]
    extern "system" {
        fn WinHttpOpen(agent: *const u16, access: u32, proxy: *const u16, bypass: *const u16, flags: u32) -> H;
        fn WinHttpSetTimeouts(h: H, resolve: i32, connect: i32, send: i32, receive: i32) -> i32;
        fn WinHttpConnect(session: H, server: *const u16, port: u16, reserved: u32) -> H;
        fn WinHttpOpenRequest(connect: H, verb: *const u16, object: *const u16, version: *const u16, referrer: *const u16, accept: *const *const u16, flags: u32) -> H;
        fn WinHttpSendRequest(request: H, headers: *const u16, headers_len: u32, optional: *const c_void, optional_len: u32, total: u32, context: usize) -> i32;
        fn WinHttpReceiveResponse(request: H, reserved: *mut c_void) -> i32;
        fn WinHttpQueryHeaders(request: H, info: u32, name: *const u16, buffer: *mut c_void, len: *mut u32, index: *mut u32) -> i32;
        fn WinHttpReadData(request: H, buffer: *mut c_void, len: u32, read: *mut u32) -> i32;
        fn WinHttpCloseHandle(h: H) -> i32;
    }
    struct Handle(H);
    impl Drop for Handle {
        fn drop(&mut self) {
            unsafe { WinHttpCloseHandle(self.0) };
        }
    }
    let held = |h: H| if h.is_null() { Err(Miss::Gone) } else { Ok(Handle(h)) };
    let wide = |s: &str| s.encode_utf16().chain(Some(0)).collect::<Vec<u16>>();
    let (secure, rest) = match (url.strip_prefix("https://"), url.strip_prefix("http://")) {
        (Some(r), _) => (true, r),
        (_, Some(r)) => (false, r),
        _ => return Err(Miss::Gone),
    };
    let (server, path) = rest.split_once('/').map(|(s, p)| (s, format!("/{p}"))).unwrap_or((rest, "/".to_string()));
    let (server, port) = match server.split_once(':') {
        Some((s, p)) => (s, p.parse::<u16>().map_err(|_| Miss::Gone)?),
        None => (server, if secure { 443 } else { 80 }),
    };
    const AUTOMATIC_PROXY: u32 = 4;
    const SECURE: u32 = 0x0080_0000;
    const STATUS_AS_NUMBER: u32 = 19 | 0x2000_0000;
    unsafe {
        let session = held(WinHttpOpen(wide(&agent()).as_ptr(), AUTOMATIC_PROXY, null(), null(), 0))?;
        WinHttpSetTimeouts(session.0, 15_000, 15_000, 15_000, 30_000);
        let connect = held(WinHttpConnect(session.0, wide(server).as_ptr(), port, 0))?;
        let request = held(WinHttpOpenRequest(connect.0, wide("GET").as_ptr(), wide(&path).as_ptr(), null(), null(), null(), if secure { SECURE } else { 0 }))?;
        if WinHttpSendRequest(request.0, null(), 0, null(), 0, 0, 0) == 0 || WinHttpReceiveResponse(request.0, null_mut()) == 0 {
            return Err(Miss::Gone);
        }
        let (mut status, mut len) = (0u32, 4u32);
        if WinHttpQueryHeaders(request.0, STATUS_AS_NUMBER, null(), &mut status as *mut u32 as *mut c_void, &mut len, null_mut()) == 0 || status != 200 {
            return Err(Miss::Gone);
        }
        let mut buffer = vec![0u8; 64 * 1024];
        loop {
            if stop.load(Ordering::SeqCst) {
                return Err(Miss::Stopped);
            }
            let mut read = 0u32;
            if WinHttpReadData(request.0, buffer.as_mut_ptr() as *mut c_void, buffer.len() as u32, &mut read) == 0 {
                return Err(Miss::Broken);
            }
            if read == 0 {
                return Ok(());
            }
            if !each(&buffer[..read as usize]) {
                return Err(Miss::Broken);
            }
        }
    }
}

#[cfg(not(windows))]
fn get(url: &str, stop: &AtomicBool, each: &mut dyn FnMut(&[u8]) -> bool) -> Result<(), Miss> {
    use std::io::Read;
    use std::process::{Command, Stdio};
    let schemes = if url.starts_with("https://") { "=https" } else { "=http" };
    let curl = Command::new("curl").args(["-sSL", "--fail", "--proto", schemes, "--connect-timeout", "15", "--speed-limit", "1", "--speed-time", "30", "-A", &agent(), "--", url]).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn();
    let mut child = match curl {
        Ok(c) => c,
        Err(_) => Command::new("wget").args(["-q", "-O", "-", "--timeout=30", "--tries=1", "-U", &agent(), "--", url]).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(|_| Miss::Gone)?,
    };
    let mut from = child.stdout.take().ok_or(Miss::Gone)?;
    let mut buffer = vec![0u8; 64 * 1024];
    let result = loop {
        if stop.load(Ordering::SeqCst) {
            break Err(Miss::Stopped);
        }
        match from.read(&mut buffer) {
            Ok(0) => break Ok(()),
            Ok(n) if each(&buffer[..n]) => {}
            _ => break Err(Miss::Broken),
        }
    };
    if result.is_err() {
        let _ = child.kill();
    }
    let ended = child.wait().map(|s| s.success()).unwrap_or(false);
    result.and(if ended { Ok(()) } else { Err(Miss::Gone) })
}

/// The name GitHub asks every program for: the Toolkit's own, nothing about the user.
fn agent() -> String {
    format!("UESmartRadioToolkit/{}", crate::VERSION)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    const BASE: &str = "https://github.com/HieronymusFox/ue-smart-radio-toolkit/releases/download/";

    fn answer(files: &[(&str, &str)]) -> String {
        let one = |(name, sha): &(&str, &str)| format!(r#"{{"name":"{name}","size":7,"digest":"sha256:{sha}","browser_download_url":"{BASE}v1.1.2/{name}"}}"#);
        format!(r#"{{"tag_name":"v1.1.2","assets":[{}]}}"#, files.iter().map(one).collect::<Vec<_>>().join(","))
    }

    fn sha() -> String {
        "a".repeat(64)
    }

    #[test]
    fn what_the_release_offers_and_what_of_it_is_new() {
        let s = sha();
        let text = answer(&[("kernel-1.0.9.zip", &s), ("SHA256SUMS", &s), ("standaloneradioapps-1.0.16.zip", &s), ("standaloneradioapps-1.0.9.zip", &s), (PROGRAM, &s), ("versions.txt", &s), ("wifi-2.2.1.384_hf.zip", &s)]);
        let list = assets(&text, BASE).unwrap();
        assert_eq!(list.len(), 7);
        let have = [(Kind::Wifi, "2.2.1.383_hf".to_string()), (Kind::Kernel, "1.0.8".to_string()), (Kind::Kernel, "1.0.9".to_string())];
        let o = offers(&list, Some("1.1.70".to_string()), &have, "1.1.69");
        let seen: Vec<(What, &str, bool)> = o.iter().map(|o| (o.what, o.version.as_str(), o.new)).collect();
        // Wi-Fi is newer than the folder's, the kernel is there already, there are no apps in the folder; of the two apps the newer
        assert_eq!(seen, [(What::Toolkit, "1.1.70", true), (What::Package(Kind::Wifi), "2.2.1.384_hf", true), (What::Package(Kind::Kernel), "1.0.9", false), (What::Package(Kind::Apps), "1.0.16", true)]);
        // the running Toolkit is the release's, or newer; a release that does not name the Toolkit's version offers none
        assert!(!offers(&list, Some("1.1.69".to_string()), &have, "1.1.69")[0].new && !offers(&list, Some("1.1.68".to_string()), &have, "1.1.69")[0].new);
        assert!(offers(&list, None, &have, "1.1.69").iter().all(|o| o.what != What::Toolkit));
    }

    #[test]
    fn what_is_not_a_file_of_the_release_is_left_out() {
        let s = sha();
        let count = |text: &str| assets(text, BASE).map(|l| l.len());
        assert_eq!(count(&answer(&[("kernel-1.0.9.zip", &s)])), Some(1));
        // known-wrong: no checksum, one that is none, an address elsewhere, no size, a size past all sense
        assert_eq!(count(&answer(&[("kernel-1.0.9.zip", "abc")])), Some(0));
        assert_eq!(count(&answer(&[("kernel-1.0.9.zip", &s)]).replace("\"digest\"", "\"other\"")), Some(0));
        assert_eq!(count(&answer(&[("kernel-1.0.9.zip", &s)]).replace("https://github.com/HieronymusFox/", "https://github.com/someone/")), Some(0));
        assert_eq!(count(&answer(&[("kernel-1.0.9.zip", &s)]).replace("\"size\":7", "\"size\":0")), Some(0));
        assert_eq!(count(&answer(&[("kernel-1.0.9.zip", &s)]).replace("\"size\":7", "\"size\":999999999999")), Some(0));
        // not GitHub's answer at all
        assert_eq!((count("<html>"), count("{}")), (None, None));
        // a name that is no package's, and one that would leave the folder
        assert_eq!([known("kernel-1.0.9.zip").is_some(), known("kernel-.zip").is_some(), known("notes.zip").is_some(), known("kernel-../../x.zip").is_some(), known(r"kernel-1\..\x.zip").is_some()], [true, false, false, false, false]);
        assert_eq!([program_version("UESmartRadioToolkit.exe 1.1.69\r\n"), program_version("kernel 1.0.9\n"), program_version("UESmartRadioToolkit.exe ../x\n")], [Some("1.1.69".to_string()), None, None]);
    }

    /// A small site on this PC: "/latest" gives `answer`, "/<name>" the file; "/cut" stops partway, everything else is 404.
    fn serve(files: Vec<(String, Vec<u8>)>) -> String {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut s) = stream else { return };
                let mut ask = Vec::new();
                let mut b = [0u8; 1024];
                while !ask.windows(4).any(|w| w == b"\r\n\r\n") {
                    match s.read(&mut b) {
                        Ok(n) if n > 0 => ask.extend_from_slice(&b[..n]),
                        _ => break,
                    }
                }
                let ask = String::from_utf8_lossy(&ask).to_string();
                let path = ask.split(' ').nth(1).unwrap_or("").trim_start_matches('/').to_string();
                let _ = match files.iter().find(|(n, _)| *n == path) {
                    Some((n, body)) => {
                        let said = if n == "cut" { body.len() * 2 } else { body.len() };
                        s.write_all(format!("HTTP/1.1 200 OK\r\nContent-Length: {said}\r\nConnection: close\r\n\r\n").as_bytes()).and_then(|_| s.write_all(body))
                    }
                    None => s.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"),
                };
            }
        });
        base
    }

    fn folder(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("uesr_online_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn names(d: &Path) -> Vec<String> {
        let mut n: Vec<String> = std::fs::read_dir(d).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().to_string()).collect();
        n.sort();
        n
    }

    #[test]
    fn a_download_is_used_only_when_it_is_whole() {
        let body: Vec<u8> = (0..300_000u32).map(|n| (n % 251) as u8).collect();
        let base = serve(vec![("kernel-1.0.9.zip".to_string(), body.clone()), ("cut".to_string(), body[..1000].to_vec())]);
        let o = |url: &str, sha256: String, size: usize| Offer { what: What::Package(Kind::Kernel), name: "kernel-1.0.9.zip".to_string(), version: "1.0.9".to_string(), size: size as u64, sha256, url: format!("{base}/{url}"), new: true };
        let good = hex(&Sha256::digest(&body));
        let (d, go) = (folder("fetch"), AtomicBool::new(false));
        let mut last = 0.0;
        let to = fetch(&o("kernel-1.0.9.zip", good.clone(), body.len()), &d, &go, &mut |p| last = p).unwrap();
        assert_eq!((std::fs::read(&to).unwrap() == body, last, names(&d)), (true, 1.0, vec!["kernel-1.0.9.zip".to_string()]));
        std::fs::remove_file(&to).unwrap();
        // known-wrong, each leaving nothing behind: another checksum, another size, cut off, not there, stopped
        assert_eq!(fetch(&o("kernel-1.0.9.zip", sha(), body.len()), &d, &go, &mut |_| ()), Err(Miss::Broken));
        assert_eq!(fetch(&o("kernel-1.0.9.zip", good.clone(), body.len() + 1), &d, &go, &mut |_| ()), Err(Miss::Broken));
        assert_eq!(fetch(&o("kernel-1.0.9.zip", good.clone(), 10), &d, &go, &mut |_| ()), Err(Miss::Broken));
        assert_eq!(fetch(&o("cut", good.clone(), 2000), &d, &go, &mut |_| ()), Err(Miss::Broken));
        assert_eq!(fetch(&o("nothing", good.clone(), body.len()), &d, &go, &mut |_| ()), Err(Miss::Gone));
        assert_eq!(fetch(&o("kernel-1.0.9.zip", good.clone(), body.len()), &d, &AtomicBool::new(true), &mut |_| ()), Err(Miss::Stopped));
        assert_eq!(names(&d), Vec::<String>::new());
        assert_eq!(fetch(&o("kernel-1.0.9.zip", good, body.len()), &d.join("not there"), &go, &mut |_| ()), Err(Miss::NotSaved));
        std::fs::remove_dir_all(&d).unwrap();
        // nobody answers at that address
        assert_eq!(small("http://127.0.0.1:9/latest", &go), Err(Miss::Gone));
    }

    /// The site as it is today; asked only by hand: cargo test -- --ignored the_real_site
    #[test]
    #[ignore = "asks GitHub"]
    fn the_real_site() {
        let list = check(&[], "0.0.1").unwrap();
        for o in &list {
            println!("{:?} {} {} bytes {}", o.what, o.version, o.size, o.url);
        }
        assert!(list.iter().filter(|o| matches!(o.what, What::Package(_)) && o.new).count() == 3);
        // the smallest of its files, whole and checked
        let d = folder("real");
        let o = list.iter().filter(|o| o.what != What::Toolkit).min_by_key(|o| o.size).unwrap();
        assert!(fetch(o, &d, &AtomicBool::new(false), &mut |_| ()).is_ok());
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn the_new_program_takes_the_old_ones_place() {
        let d = folder("swap");
        let put = |n: &str, what: &str| std::fs::write(d.join(n), what).unwrap();
        let read = |n: &str| std::fs::read_to_string(d.join(n)).unwrap();
        let exe = d.join("UESmartRadioToolkit.exe");
        put("UESmartRadioToolkit.exe", "68");
        put("x.part", "69");
        assert_eq!(put_in_place(&d.join("x.part"), &exe, "1.1.68").unwrap(), exe);
        assert_eq!((names(&d), read("UESmartRadioToolkit.exe"), read("UESmartRadioToolkit_1.1.68.exe")), (vec!["UESmartRadioToolkit.exe".to_string(), "UESmartRadioToolkit_1.1.68.exe".to_string()], "69".to_string(), "68".to_string()));
        // the kept old one started again: the plain name gets the new one, and nothing is written over
        put("x.part", "70");
        assert_eq!(put_in_place(&d.join("x.part"), &d.join("UESmartRadioToolkit_1.1.68.exe"), "1.1.68").unwrap(), exe);
        assert_eq!((read("UESmartRadioToolkit.exe"), read("UESmartRadioToolkit_previous.exe"), read("UESmartRadioToolkit_1.1.68.exe")), ("70".to_string(), "69".to_string(), "68".to_string()));
        // an old one of that version is there already: a second name
        put("x.part", "71");
        put_in_place(&d.join("x.part"), &exe, "1.1.68").unwrap();
        assert_eq!((read("UESmartRadioToolkit.exe"), read("UESmartRadioToolkit_1.1.68 (2).exe"), read("UESmartRadioToolkit_1.1.68.exe")), ("71".to_string(), "70".to_string(), "68".to_string()));
        // known-wrong: the new file is not there; the old one keeps its name
        let before = names(&d);
        assert!(put_in_place(&d.join("x.part"), &exe, "1.1.68").is_err());
        assert_eq!((names(&d), read("UESmartRadioToolkit.exe")), (before, "71".to_string()));
        std::fs::remove_dir_all(&d).unwrap();
    }
}
