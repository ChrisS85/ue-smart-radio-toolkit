// third_party/radio.rs - installs, updates and removes the apps of other makers on a radio with the Toolkit's own fixed commands (radio.sh, sent to the radio's shell): several apps one after the other and one restart at the end; a Remove whose first step, one rename, is sent as soon as the radio answers. Every step on the radio can be the last one: what a cut-off left is ended first.
use super::{fits, refusal, Installed, OnRadio, Opened, Refusal};
use crate::apps::{block, md5_of, q, tar_of, wait_settled, Failure, PackageFile, Radio, SshRadio, SETTLED};
use crate::{close, exec, read_identity, Identity, LinkError, Session};
use std::cell::Cell;
use std::net::Ipv4Addr;
use std::time::{Duration, Instant};

const SCRIPT: &str = include_str!("radio.sh");
/// How long the radio may be silent: it writes up to 10 MB to its flash before it answers.
const QUIET: u64 = 60;
/// How long a Remove tries to reach the radio, and a cut-off install to go on: longer than one start of a radio that an app
/// restarts again and again (about 105 seconds, the first 35 of them without an answer).
const REACH: u64 = 300;

/// What the radio's exits mean (radio.sh).
const BROKE_OFF: u32 = 4;
const DIFFERS: u32 = 5;
const SOMEBODY_ELSES: u32 = 6;
const NOT_IN_USE: u32 = 7;
const INSTALLER: u32 = 8;
const ANOTHER_RADIO: u32 = 9;

/// What an install of several packages did, by their app folders.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Done {
    pub installed: Vec<String>,
    /// Those that were not installed, each with the reason (for the file of failures).
    pub failed: Vec<(String, String)>,
}

/// The fixed commands with the two lines they need before them. A checkout can have given the file Windows line ends.
pub(super) fn script(root: &str, hardware: &str) -> String {
    format!("R={}\nHW={}\n{}", if root.is_empty() { String::new() } else { q(root) }, hardware.to_lowercase(), SCRIPT.replace('\r', ""))
}

/// Runs one of the fixed commands: its exit and what it printed.
pub(super) async fn call<R: Radio>(radio: &mut R, hardware: &str, words: &[&str], seconds: u64) -> Result<(u32, String), LinkError> {
    let script = script(&radio.root(), hardware);
    let (code, out) = radio.exec(&format!("sh -s uesr-3rd {}", words.join(" ")), Some(script.as_bytes()), seconds, &|_| false).await?;
    let code = code.ok_or_else(|| LinkError::Other("the connection ended".to_string()))?;
    Ok((code, String::from_utf8_lossy(&out).to_string()))
}

/// Why nothing can go on, for the exits that concern the radio and not one app.
fn stop(code: u32) -> Option<Failure> {
    match code {
        INSTALLER => Some(Failure::Other("An installer from before is still running on this radio. Wait a minute and try again.".to_string())),
        ANOTHER_RADIO => Some(LinkError::Other("another radio answers at this address now. Nothing was changed".to_string()).into()),
        _ => None,
    }
}

/// What a radio has of these apps, read only. A radio that does not answer this is read as one that has not been asked.
pub(crate) async fn read_state(session: &Session) -> OnRadio {
    match exec(session, "sh -s uesr-3rd state", Some(script("", "").as_bytes()), 45, &|_| false).await {
        Ok((_, out)) => OnRadio::from_lines(&String::from_utf8_lossy(&out)),
        Err(_) => OnRadio::default(),
    }
}

/// The list of an app's files as its receipt holds it: md5, size, mode and path of each, "end" as the last line. A program
/// and a script can be started, everything else cannot.
fn receipt(app: &Opened) -> String {
    let mode = |b: &[u8]| if b.starts_with(b"\x7fELF") || b.starts_with(b"#!") { 755 } else { 644 };
    let lines = app.files.iter().map(|f| format!("{} {} {} {}\n", md5_of(&f.bytes), f.bytes.len(), mode(&f.bytes), f.path));
    lines.collect::<String>() + "end\n"
}

/// What goes to the radio in one piece. package.ini comes first, so that a copy that broke off can be named; the list comes
/// last and gets its real name on the radio, once everything was compared.
fn archive(app: &Opened, list: &str) -> Result<Vec<u8>, String> {
    let file = |path: String, bytes: &[u8]| PackageFile { path, md5: String::new(), bytes: bytes.to_vec() };
    let mut all = vec![file(".receipt/package.ini".to_string(), &app.ini)];
    all.extend(app.files.iter().map(|f| file(f.path.clone(), &f.bytes)));
    all.push(file(".receipt/files.new".to_string(), list.as_bytes()));
    tar_of(&all.iter().collect::<Vec<_>>())
}

/// Copies one app and puts it in place; the radio's exit. `sent`: how much of the copy has gone out, 0 to 1.
pub(super) async fn copy<R: Radio>(radio: &mut R, hardware: &str, app: &Opened, sent: &dyn Fn(f32)) -> Result<u32, LinkError> {
    let list = receipt(app);
    let archive = archive(app, &list).map_err(LinkError::Other)?;
    let folder = app.package.folder.as_str();
    // the copy takes the command's standard input, so the commands go into a file first
    let t = format!("{}/tmp", radio.root());
    radio.exec(&format!("mkdir -p {t} && cat > {t}/uesr_3rd.sh"), Some(script(&radio.root(), hardware).as_bytes()), 30, &|_| false).await?;
    let gone = Cell::new(0);
    let count = |n: usize| {
        gone.set(gone.get() + n);
        sent(gone.get() as f32 / archive.len() as f32);
    };
    let (code, _) = radio.send(&format!("sh {t}/uesr_3rd.sh uesr-3rd take {folder}"), &archive, 900, &count).await?;
    match code {
        Some(0) => Ok(call(radio, hardware, &["place", folder, &md5_of(list.as_bytes())], 300).await?.0),
        Some(code) => Ok(code),
        None => Err(LinkError::Other("the connection ended".to_string())),
    }
}

/// Whether the app stands in its place on the radio with these very files. A damaged app of the same version does not.
async fn is_there<R: Radio>(radio: &mut R, hardware: &str, app: &Opened) -> Result<bool, LinkError> {
    Ok(call(radio, hardware, &["there", &app.package.folder, &md5_of(receipt(app).as_bytes())], 120).await?.0 == 0)
}

/// Installs one app: none when it is in place, else why it is not. `again`: the connection was lost before, and the last step
/// can have ended although its answer did not arrive.
async fn one<R: Radio>(radio: &mut R, hardware: &str, app: &Opened, again: bool, sent: &dyn Fn(f32)) -> Result<Result<Option<String>, Failure>, LinkError> {
    if again {
        // cut between the two renames, the new version is in place after this
        if let Some(why) = stop(call(radio, hardware, &["finish"], 300).await?.0) {
            return Ok(Err(why));
        }
        if is_there(radio, hardware, app).await? {
            return Ok(Ok(None));
        }
    }
    let code = copy(radio, hardware, app, sent).await?;
    if code == 0 {
        return Ok(Ok(None));
    }
    if let Some(why) = stop(code) {
        return Ok(Err(why));
    }
    // what was copied goes; what was there before is as it was
    call(radio, hardware, &["finish"], 300).await?;
    Ok(Ok(Some(match code {
        BROKE_OFF => "the copy broke off on the radio".to_string(),
        DIFFERS => "the copy on the radio differs from the package".to_string(),
        SOMEBODY_ELSES => Refusal::NameInUse.to_string(),
        NOT_IN_USE => Refusal::RestartFirst.to_string(),
        code => format!("the radio answered {code}"),
    })))
}

/// The radio before the first copy: what an earlier cut-off left is ended, then it is read.
async fn prepare<R: Radio>(radio: &mut R, hardware: &str) -> Result<Result<OnRadio, Failure>, LinkError> {
    // where the apps volume is not in use, the state says so
    let (code, _) = call(radio, hardware, &["finish"], 300).await?;
    if let Some(why) = stop(code) {
        return Ok(Err(why));
    }
    let state = OnRadio::from_lines(&call(radio, hardware, &["state"], 45).await?.1);
    if state.read { Ok(Ok(state)) } else { Err(LinkError::Other("the radio's answer was incomplete".to_string())) }
}

/// Connects again after a lost connection. The radio can have started meanwhile.
async fn again<R: Radio>(radio: &mut R, part: f32, step: &dyn Fn(&str, f32)) -> Result<(), Failure> {
    step(crate::backup::RECONNECTING, part);
    radio.soon(REACH).await?;
    wait_settled(radio, part, step).await
}

/// How often a step begins when its connection is lost.
const TRIES: usize = 3;

/// Whether the radio has started again since the start `boot`.
async fn started_since<R: Radio>(radio: &mut R, hardware: &str, boot: &str) -> Result<bool, LinkError> {
    let now = value(&call(radio, hardware, &["since"], 30).await?.1, "boot");
    Ok(!now.is_empty() && !boot.is_empty() && now != boot)
}

/// The end of an install or a Remove: the restart. Where the connection is lost it is asked for again, up to TRIES times,
/// unless the radio has started since. `boot`: the start in which `finish restart` was done already, else empty.
async fn restart_on<R: Radio>(radio: &mut R, hardware: &str, boot: &str, step: &dyn Fn(&str, f32)) -> Result<(), Failure> {
    let mut boot = boot.to_string();
    let mut n = 1;
    loop {
        let begin = Instant::now();
        let why = match restart_once(radio, hardware, &mut boot, step).await {
            Ok(end) => return end,
            Err(e) => e,
        };
        // a radio that was waited for already is not waited for that long again
        if radio.soon(REACH.saturating_sub(begin.elapsed().as_secs())).await.is_err() {
            return Err(why.into());
        }
        if n == TRIES {
            return if started_since(radio, hardware, &boot).await.unwrap_or(false) { Ok(()) } else { Err(why.into()) };
        }
        n += 1;
    }
}

async fn restart_once<R: Radio>(radio: &mut R, hardware: &str, boot: &mut String, step: &dyn Fn(&str, f32)) -> Result<Result<(), Failure>, LinkError> {
    if boot.is_empty() {
        let now = value(&call(radio, hardware, &["since"], 30).await?.1, "boot");
        if let Some(why) = stop(call(radio, hardware, &["finish", "restart"], 300).await?.0) {
            return Ok(Err(why));
        }
        *boot = now;
    } else if started_since(radio, hardware, boot).await? {
        return Ok(Ok(()));
    }
    radio.restart(step).await.map(Ok)
}

/// Installs the apps on `radio`, each whole before the next begins, and restarts it when one of them went on, also when the
/// others could not be reached any more. An app that cannot be installed holds up no other.
pub(super) async fn install_on<R: Radio>(radio: &mut R, hardware: &str, apps: &[Opened], step: &dyn Fn(&str, f32)) -> Result<Done, Failure> {
    wait_settled(radio, 0.03, step).await?;
    let mut n = 1;
    let state = loop {
        match prepare(radio, hardware).await {
            Ok(state) => break state?,
            Err(e) if n == TRIES => return Err(e.into()),
            Err(_) => again(radio, 0.03, step).await?,
        }
        n += 1;
    };
    let mut done = Done::default();
    let mut go: Vec<(usize, &Opened)> = Vec::new();
    for (i, app) in apps.iter().enumerate() {
        match refusal(&app.package, &state, &[]) {
            Some(why) => done.failed.push((app.package.folder.clone(), why.to_string())),
            None => go.push((i, app)),
        }
    }
    // the room for all of them, before the first
    if !fits(&go.iter().map(|(_, a)| &a.package).collect::<Vec<_>>(), &state) {
        done.failed.extend(go.drain(..).map(|(_, a)| (a.package.folder.clone(), Refusal::NoRoom.to_string())));
    }
    let all: u64 = go.iter().map(|(_, a)| a.package.kb).sum::<u64>().max(1);
    let mut before = 0;
    for (i, app) in &go {
        let title = app.package.title();
        let say = if apps.len() == 1 { format!("Installing {title}.") } else { format!("Installing {title} ({} of {}).", i + 1, apps.len()) };
        let at = |kb: u64| 0.06 + 0.76 * kb as f32 / all as f32;
        let (from, to) = (at(before), at(before + app.package.kb));
        let mut n = 1;
        let why = loop {
            step(&say, from);
            let lost: Failure = match one(radio, hardware, app, n > 1, &|part| step(&say, from + (to - from) * 0.85 * part)).await {
                Ok(Ok(why)) => break Ok(why),
                // an installer at work or another radio: not one to restart
                Ok(Err(why)) => return Err(why),
                Err(e) if n == TRIES => e.into(),
                Err(_) => match again(radio, from, step).await {
                    Ok(()) => {
                        n += 1;
                        continue;
                    }
                    Err(why) => why,
                },
            };
            break Err(lost);
        };
        match why {
            Ok(None) => done.installed.push(app.package.folder.clone()),
            Ok(Some(why)) => done.failed.push((app.package.folder.clone(), why)),
            Err(why) => {
                // the apps before this one are in place, and are loaded only at the next start
                if !done.installed.is_empty() && radio.soon(60).await.is_ok() {
                    let _ = restart_on(radio, hardware, "", step).await;
                }
                return Err(why);
            }
        }
        before += app.package.kb;
    }
    if !done.installed.is_empty() {
        restart_on(radio, hardware, "", step).await?;
    }
    Ok(done)
}

/// One value of `since`.
fn value(out: &str, key: &str) -> String {
    out.lines().find_map(|l| l.strip_prefix(key)?.strip_prefix('=')).unwrap_or("").trim().to_string()
}

/// Removes the apps of these folders from `radio`. The rename that keeps them from being loaded goes out as soon as the radio
/// answers, before anything is read; the files are deleted once the radio has been up long enough, in this start or, on
/// a radio that such an app restarts again and again, in the next.
pub(super) async fn remove_on<R: Radio>(radio: &mut R, hardware: &str, folders: &[String], step: &dyn Fn(&str, f32)) -> Result<(), Failure> {
    let begin = Instant::now();
    let left = || REACH.saturating_sub(begin.elapsed().as_secs());
    let words: Vec<&str> = std::iter::once("gone").chain(folders.iter().map(|f| f.as_str())).collect();
    let boot = loop {
        radio.soon(left()).await?;
        let answer = call(radio, hardware, &words, 60).await;
        match answer {
            Ok((0, out)) => break value(&out, "boot"),
            Ok((code, _)) => {
                if let Some(why) = stop(code) {
                    return Err(why);
                }
                // the start has not got as far as the apps volume
                if left() == 0 {
                    return Err(Failure::Other("The radio is not ready for this.".to_string()));
                }
            }
            Err(e) if left() == 0 => return Err(e.into()),
            Err(_) => {}
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    };
    step("Working. Leave the radio switched on.", 0.30);
    let mut tries = 0;
    let (now, restarts) = loop {
        radio.soon(REACH).await?;
        let why = match call(radio, hardware, &["since"], 30).await {
            Ok((_, out)) => {
                let up = value(&out, "up").parse().unwrap_or(SETTLED);
                if up < SETTLED && begin.elapsed() < Duration::from_secs(4 * REACH) {
                    step(&format!("The radio just started. Waiting {} seconds.", SETTLED - up), 0.30);
                    tokio::time::sleep(Duration::from_secs(1)).await;
                    continue;
                }
                // a radio that has started again since the rename runs without these apps already; the boot guard's start with
                // the firmware's own applets runs without all the others too, and needs one more
                let now = value(&out, "boot");
                let restarts = now == boot || value(&out, "tree") == "no";
                match call(radio, hardware, &["finish", if restarts { "restart" } else { "stays" }], 300).await {
                    Ok((0, _)) => break (now, restarts),
                    Ok((code, _)) => match stop(code) {
                        Some(why) => return Err(why),
                        None => LinkError::Other(format!("the radio answered {code}")),
                    },
                    Err(e) => e,
                }
            }
            Err(e) => e,
        };
        tries += 1;
        if tries > 5 {
            return Err(why.into());
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    };
    if restarts { restart_on(radio, hardware, &now, step).await } else { Ok(()) }
}

// ---- over SSH ---------------------------------------------------------------------------------------------------------

fn over_ssh(address: Ipv4Addr, password: &str, expected: &Identity) -> SshRadio {
    SshRadio { address, password: password.to_string(), expected: expected.clone(), session: None, quiet: QUIET }
}

/// The radio as it is afterward.
async fn afterward(radio: &mut SshRadio) -> Option<Identity> {
    radio.soon(REACH).await.ok()?;
    let session = radio.session.take()?;
    let now = read_identity(&session).await.ok();
    close(session).await;
    now
}

/// Installs the packages on the radio at `address` (the radio read before: `expected`), with one restart at the end. Also
/// returns the radio read afterward. Blocks for several minutes; call it from a worker thread.
pub fn install(address: Ipv4Addr, password: &str, expected: &Identity, apps: &[Opened], step: &dyn Fn(&str, f32)) -> Result<(Done, Option<Identity>), Failure> {
    block(async {
        let mut radio = over_ssh(address, password, expected);
        radio.reconnect().await?;
        let done = install_on(&mut radio, &expected.hardware_address, apps, step).await?;
        Ok((done, afterward(&mut radio).await))
    })
}

/// Removes the apps from the radio at `address`, with one restart at the end, and returns the radio read afterward.
pub fn remove(address: Ipv4Addr, password: &str, expected: &Identity, apps: &[Installed], step: &dyn Fn(&str, f32)) -> Result<Option<Identity>, Failure> {
    let folders: Vec<String> = apps.iter().map(|a| a.folder.clone()).collect();
    block(async {
        let mut radio = over_ssh(address, password, expected);
        remove_on(&mut radio, &expected.hardware_address, &folders, step).await?;
        Ok(afterward(&mut radio).await)
    })
}
