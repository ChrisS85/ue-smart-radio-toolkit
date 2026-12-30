// third_party/radio_tests.rs - the fixed commands (radio.sh) and what sends them (radio.rs), on stand-in radios: install, update and Remove, cut off before every single change on the radio's disk, a lost connection at each of them, several apps of which one fails, an app nobody's receipt speaks for, the start of a radio, the boot guard's quiet start, a radio that an app restarts again and again; and all of it over a real SSH connection. They run on Linux; on Windows with `-- --ignored`, in WSL. UESR_TEST_BB: under the radio's own BusyBox (stand_in.rs).
use super::radio::{call, install_on, remove_on};
use super::stand_in::{Event, StandIn, HARDWARE};
use super::tests::{app_zip, ini};
use super::*;
use crate::apps::{Failure, Radio};
use std::cell::RefCell;

fn on<T>(work: impl std::future::Future<Output = T>) -> T {
    tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(work)
}

/// A package as it is opened from its zip.
fn opened(folder: &str, name: &str, version: &str, author: &str, more: &[(&str, &[u8])]) -> Opened {
    let (package, ini, files) = read(&app_zip(folder, &ini(name, version, author), more), Path::new("a.zip"), FIRST_TOOLKIT, &mut Faults::default()).unwrap();
    assert_eq!(package.verdict, Verdict::Good);
    Opened { package, ini, files }
}

/// The two versions of the model: their Lua files differ, one more file is in one of them only.
fn versions() -> [Opened; 2] {
    let one = |version: &str, n: &str| {
        let mut o = opened("ExampleApp", "Example App", version, "Example Author", &[(&format!("only_in_{n}.png"), format!("x{n}").as_bytes()), (&format!("img/{n}.png"), format!("i{n}").as_bytes())]);
        for f in o.files.iter_mut().filter(|f| f.path.ends_with(".lua")) {
            f.bytes = format!("{} {n}", if f.path.contains("Meta") { "m" } else { "a" }).into_bytes();
        }
        o
    };
    [one("1.0.0", "1"), one("1.0.1", "2")]
}

fn install(r: &mut StandIn, apps: &[Opened]) -> Result<Done, Failure> {
    on(install_on(r, HARDWARE, apps, &|_, _| {}))
}

fn remove(r: &mut StandIn, folders: &[&str]) -> Result<(), Failure> {
    on(remove_on(r, HARDWARE, &folders.iter().map(|f| f.to_string()).collect::<Vec<_>>(), &|_, _| {}))
}

fn state(r: &mut StandIn) -> OnRadio {
    let (code, out) = on(call(r, "", &["state"], 45)).unwrap();
    assert_eq!(code, 0);
    OnRadio::from_lines(&out)
}

fn done(folders: &[&str]) -> Done {
    Done { installed: folders.iter().map(|f| f.to_string()).collect(), failed: Vec::new() }
}

/// What the radio would load of the example: none, version 1 or 2; anything else is a mixture.
fn loaded(files: &[String]) -> Option<&'static str> {
    let content = |n: usize| {
        let v = &versions()[n - 1];
        let mut all: Vec<String> = v.files.iter().map(|f| format!("ExampleApp/{}={}", f.path, String::from_utf8_lossy(&f.bytes))).collect();
        all.sort();
        all
    };
    if !files.iter().any(|f| f.starts_with("ExampleApp/ExampleAppMeta.lua=")) {
        return None;
    }
    let of_a_version = |f: &&String| (1..=2).any(|n| content(n).iter().any(|c| c.split('=').next() == f.split('=').next()));
    let there: Vec<String> = files.iter().filter(of_a_version).cloned().collect();
    [1, 2].into_iter().find(|n| content(*n) == there).map(|n| if n == 1 { "1" } else { "2" }).or(Some("a mixture"))
}

/// Nothing is left beside the app, and in it are its files, its receipt and what it wrote itself.
fn left_over(files: &[String]) -> Vec<String> {
    let of_us = |f: &str| f.starts_with("ExampleApp/.receipt/package.ini=") || f.starts_with("ExampleApp/.receipt/files=") || f.starts_with("ExampleApp/written by app.txt=") || f.starts_with("ExampleApp/own/.notes=");
    let known: Vec<String> = versions().iter().flat_map(|v| v.files.iter().map(|f| format!("ExampleApp/{}=", f.path)).collect::<Vec<_>>()).collect();
    files.iter().filter(|f| !of_us(f) && !known.iter().any(|k| f.starts_with(k.as_str()))).cloned().collect()
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Act {
    Install,
    Remove,
}

fn act(r: &mut StandIn, act: Act) -> Result<(), Failure> {
    match act {
        Act::Install => install(r, &versions()[1..]).map(|d| assert_eq!(d, done(&["ExampleApp"]))),
        Act::Remove => remove(r, &["ExampleApp"]),
    }
}

/// An app that was put in place without a restart is said to wait for one; after the start it does not.
#[test]
#[cfg_attr(not(target_os = "linux"), ignore)]
fn in_place_and_not_restarted() {
    let mut r = base(true, false);
    assert_eq!(state(&mut r).waiting(), None);
    assert_eq!(on(super::radio::copy(&mut r, HARDWARE, &versions()[1], &|_| {})).unwrap(), 0);
    assert_eq!(state(&mut r).waiting().map(|a| a.title()), Some("Example App 1.0.1".to_string()));
    r.host(&["start", "normal"]);
    let now = state(&mut r);
    assert_eq!((now.waiting(), now.installed.len()), (None, 1));
}

const OWN: &str = "echo own > \"$U/ExampleApp/written by app.txt\"; mkdir $U/ExampleApp/own; echo hidden > $U/ExampleApp/own/.notes";

/// The stand-in of one combination of the model, kept as "base": the app there or not, with files of its own or not.
fn base(before: bool, own: bool) -> StandIn {
    let mut r = StandIn::new();
    if before {
        assert_eq!(install(&mut r, &versions()[..1]).unwrap(), done(&["ExampleApp"]));
        if own {
            r.sh(OWN);
        }
    }
    r.restarts = 0;
    r.sent.clear();
    r.host(&["keep", "base"]);
    r
}

/// The receipt model's cases with the real commands: install, update and Remove, each cut off before every single change (each
/// file also half written), then the radio started, then the next install or the next Remove. The model has 170 runs in 16
/// combinations; here every combination is cut at more places than there.
#[test]
#[cfg_attr(not(target_os = "linux"), ignore)]
fn cut_off_at_every_step() {
    // the places to cut of the model
    let model = |before: bool, a: Act, own: bool| match (before, a) {
        (true, Act::Install) => 19 + own as usize,
        (true, Act::Remove) => 8,
        (false, Act::Install) => 11,
        (false, Act::Remove) => 0,
    };
    let total: usize = std::thread::scope(|s| {
        let mut all = Vec::new();
        for (before, own) in [(true, false), (true, true), (false, false), (false, true)] {
            for a in [Act::Install, Act::Remove] {
                for then in [Act::Install, Act::Remove] {
                    all.push(s.spawn(move || {
                        let mut r = base(before, own);
                        let (mut cut, mut gaps) = (1, 0);
                        loop {
                            r.host(&["fresh", "base"]);
                            r.host(&["arm", &cut.to_string()]);
                            r.away = false;
                            let whole = act(&mut r, a).is_ok();
                            if whole {
                                r.host(&["disarm"]);
                            } else {
                                // the power is back: the radio starts, before anybody asks it anything
                                assert!(r.away, "cut {cut}: ended without a cut");
                                r.host(&["start", "normal"]);
                                r.away = false;
                            }
                            let what = format!("app there {before}, own files {own}, {a:?} cut before change {cut}, then {then:?}");
                            let files = r.files();
                            let now = loaded(&files);
                            let allowed: &[Option<&str>] = match (a, before) {
                                (Act::Install, true) => &[Some("1"), Some("2"), None],
                                (Act::Install, false) => &[Some("2"), None],
                                (Act::Remove, true) => &[Some("1"), None],
                                (Act::Remove, false) => &[None],
                            };
                            assert!(allowed.contains(&now), "{what}: the radio loads {now:?}\n{files:#?}");
                            if a == Act::Install && before && now.is_none() {
                                gaps += 1;
                            }
                            // the reading tells it: an install is called interrupted as long as something of it is left
                            let seen = state(&mut r);
                            let rests = files.iter().any(|f| f.starts_with('.'));
                            if a == Act::Install && !whole && files.iter().any(|f| f.starts_with(".ExampleApp.new/.receipt/package.ini=[package] kind = 3rd party")) {
                                assert_eq!(seen.interrupted().map(|i| i.title()).as_deref(), Some("Example App 1.0.1"), "{what}");
                            }
                            assert_eq!(seen.left.is_empty(), !rests, "{what}: {seen:?}\n{files:#?}");
                            if whole {
                                assert!(!rests, "{what}");
                            }
                            act(&mut r, then).unwrap_or_else(|e| panic!("{what}: {e}"));
                            let files = r.files();
                            assert_eq!(loaded(&files), if then == Act::Install { Some("2") } else { None }, "{what}");
                            assert_eq!(left_over(&files), Vec::<String>::new(), "{what}");
                            let kept = files.iter().filter(|f| *f == "ExampleApp/written by app.txt=own" || *f == "ExampleApp/own/.notes=hidden").count();
                            assert_eq!(kept, if before && own { 2 } else { 0 }, "{what}\n{files:#?}");
                            assert_eq!(files.iter().filter(|f| f.contains("/.receipt/")).count(), if then == Act::Install { 2 } else { 0 }, "{what}");
                            if whole {
                                break;
                            }
                            cut += 1;
                        }
                        println!("app there before: {before:<5} own files: {own:<5} cut in {a:?} then {then:?}: {} places to cut, {gaps} where the old app is off until the next action", cut - 1);
                        assert!(cut > model(before, a, own), "fewer places than the model has");
                        // between the two renames, and only there
                        assert_eq!(gaps, (a == Act::Install && before) as usize);
                        cut
                    }));
                }
            }
        }
        all.into_iter().map(|t| t.join().unwrap()).sum()
    });
    println!("{total} runs");
    assert!(total > 170);
}

/// The connection is lost before each change, and the Toolkit goes on by itself: the radio meanwhile stays on or has started
/// again. The app is whole at the end, with one restart.
#[test]
#[cfg_attr(not(target_os = "linux"), ignore)]
fn a_lost_connection_at_every_step() {
    std::thread::scope(|s| {
        for (a, back) in [(Act::Install, ""), (Act::Install, "normal"), (Act::Remove, ""), (Act::Remove, "normal")] {
            s.spawn(move || {
                let mut r = base(true, true);
                let mut cut = 1;
                loop {
                    r.host(&["fresh", "base"]);
                    r.host(&["arm", &cut.to_string()]);
                    (r.restarts, r.comes_back) = (0, Some(back));
                    act(&mut r, a).unwrap_or_else(|e| panic!("{a:?} lost before change {cut}: {e}"));
                    let files = r.files();
                    assert_eq!((loaded(&files), left_over(&files)), (if a == Act::Install { Some("2") } else { None }, Vec::new()), "{a:?}, lost before change {cut}");
                    assert_eq!(files.iter().filter(|f| f.contains("written by app") || f.contains("/.notes")).count(), 2);
                    // a radio that has started since the rename needs no other start
                    assert!(r.restarts == 1 || a == Act::Remove && back == "normal", "{a:?}, lost before change {cut}: {} restarts", r.restarts);
                    if r.host(&["disarm"]).parse::<usize>().unwrap_or(0) < cut {
                        break;
                    }
                    cut += 1;
                }
                println!("{a:?}, the radio {}: {} places", if back.is_empty() { "stays on" } else { "starts again" }, cut - 1);
                assert!(cut > 8);
            });
        }
    });
}

/// The same, and the radio comes back in the boot guard's quiet start, where nothing can be copied: an app that is in place by
/// then counts as installed and the radio restarts, one that is not is as it was before.
#[test]
#[cfg_attr(not(target_os = "linux"), ignore)]
fn a_lost_connection_and_the_quiet_start() {
    let mut r = base(true, true);
    let (mut cut, mut seen) = (1, [0, 0]);
    loop {
        r.host(&["fresh", "base"]);
        r.host(&["arm", &cut.to_string()]);
        (r.restarts, r.comes_back) = (0, Some("quiet"));
        let d = install(&mut r, &versions()[1..]).unwrap();
        let ended = r.host(&["disarm"]).parse::<usize>().unwrap_or(0) < cut;
        let installed = d == done(&["ExampleApp"]);
        assert!(installed || d.failed == [("ExampleApp".to_string(), "restart the radio first".to_string())], "cut before change {cut}: {d:?}");
        assert_eq!(r.restarts, installed as usize, "cut before change {cut}");
        r.host(&["start", "normal"]);
        let files = r.files();
        assert_eq!((loaded(&files), left_over(&files)), (Some(if installed { "2" } else { "1" }), Vec::new()), "cut before change {cut}");
        seen[installed as usize] += 1;
        if ended {
            break;
        }
        cut += 1;
    }
    assert!(seen[0] > 10 && seen[1] > 10, "{seen:?}");
}

/// Three apps, the second damaged on the way: the others are installed, it is as it was before, and the radio starts once.
#[test]
#[cfg_attr(not(target_os = "linux"), ignore)]
fn several_in_one_go_and_the_second_fails() {
    let app = |folder: &str, name: &str, version: &str| opened(folder, name, version, "Example Author", &[("run.sh", b"#!/bin/sh\necho hello\n"), ("prog", b"\x7fELF and more"), ("a.png", &[1; 5000])]);
    let apps = [app("DlnaRenderer", "DLNA Renderer", "1.0.2"), app("NightLight", "Night Light", "1.1.0"), app("SleepSounds", "Sleep Sounds", "2.0.0")];
    let mut r = StandIn::new();
    // the second one is there in an older version
    install(&mut r, &[app("NightLight", "Night Light", "1.0.0")]).unwrap();
    let before = r.files();
    (r.restarts, r.spoil) = (0, Some("NightLight".to_string()));
    let told = RefCell::new(Vec::new());
    let d = on(install_on(&mut r, HARDWARE, &apps, &|t, part| told.borrow_mut().push((t.to_string(), part)))).unwrap();
    assert_eq!(d, Done { installed: vec!["DlnaRenderer".into(), "SleepSounds".into()], failed: vec![("NightLight".into(), "the copy on the radio differs from the package".into())] });
    assert_eq!(r.restarts, 1);
    let s = state(&mut r);
    assert_eq!(s.installed.iter().map(|a| (a.title(), a.author.as_str(), a.whole, a.kb)).collect::<Vec<_>>(), [("DLNA Renderer 1.0.2".to_string(), "Example Author", true, 10), ("Night Light 1.0.0".to_string(), "Example Author", true, 10), ("Sleep Sounds 2.0.0".to_string(), "Example Author", true, 10)]);
    assert!(s.left.is_empty() && s.interrupted().is_none());
    let files = r.files();
    assert!(before.iter().all(|f| files.contains(f)) && !files.iter().any(|f| f.starts_with('.')));
    // each app is said with its place, and the bar never goes back
    let told = told.into_inner();
    let mut said: Vec<&str> = told.iter().map(|(t, _)| t.as_str()).collect();
    said.dedup();
    assert_eq!(said, ["Installing DLNA Renderer 1.0.2 (1 of 3).", "Installing Night Light 1.1.0 (2 of 3).", "Installing Sleep Sounds 2.0.0 (3 of 3)."]);
    assert!(told.windows(2).all(|w| w[0].1 <= w[1].1), "{told:?}");
    // a program and a script can be started, the rest cannot
    assert_eq!(r.sh("cd $U/DlnaRenderer; ls -l | awk 'NR > 1 { print substr($1, 1, 10), $NF }'"), "-rw-r--r-- DlnaRendererApplet.lua\n-rw-r--r-- DlnaRendererMeta.lua\n-rw-r--r-- a.png\n-rwxr-xr-x prog\n-rwxr-xr-x run.sh");
    assert_eq!(r.sh("sed -n '$p' $U/DlnaRenderer/.receipt/files; grep -c . $U/DlnaRenderer/.receipt/files; grep ' prog$' $U/DlnaRenderer/.receipt/files | cut -d' ' -f2,3"), "end\n6\n13 755");
    // again, without the damage: an update, and two of the same version
    (r.restarts, r.spoil) = (0, None);
    assert_eq!(install(&mut r, &apps).unwrap(), done(&["DlnaRenderer", "NightLight", "SleepSounds"]));
    assert_eq!((r.restarts, state(&mut r).installed.iter().map(|a| a.title()).collect::<Vec<_>>()), (1, vec!["DLNA Renderer 1.0.2".to_string(), "Night Light 1.1.0".into(), "Sleep Sounds 2.0.0".into()]));
    // two of them go, with one restart
    r.restarts = 0;
    remove(&mut r, &["DlnaRenderer", "SleepSounds"]).unwrap();
    assert_eq!((r.restarts, state(&mut r).installed.iter().map(|a| a.title()).collect::<Vec<_>>()), (1, vec!["Night Light 1.1.0".to_string()]));
    assert!(r.files().iter().all(|f| f.starts_with("NightLight/")));
}

/// What cannot be installed is found out before the first copy; where nothing goes on, the radio is not restarted.
#[test]
#[cfg_attr(not(target_os = "linux"), ignore)]
fn refused_before_anything_is_copied() {
    let app = |folder: &str, kb: usize| opened(folder, &format!("{folder} x"), "1.0.0", "Example Author", &[("a.bin", &vec![1; kb * 1024])]);
    let mut r = StandIn::new();
    let tried = |r: &mut StandIn, apps: &[Opened]| {
        let before = r.files();
        (r.restarts, r.sent) = (0, Vec::new());
        let d = install(r, apps).unwrap();
        assert!(d.installed.is_empty() && r.restarts == 0 && r.files() == before);
        assert!(!r.sent.iter().any(|c| c.contains(" take ")), "copied all the same");
        d.failed.into_iter().map(|(_, why)| why).collect::<Vec<_>>()
    };
    // the room for all of them, counted before the first: each alone would go
    r.sh("echo 27500 > $W/free");
    assert_eq!(tried(&mut r, &[app("Aaa", 400), app("Bbb", 400)]), ["not enough space", "not enough space"]);
    r.sh("echo 40000 > $W/free");
    // the Apps package switched off, too old, gone
    r.sh("mv $R/etc/standaloneradioapps/on $W/on");
    assert_eq!(tried(&mut r, &[app("Aaa", 1)]), ["requires the Apps package"]);
    r.sh("mv $W/on $R/etc/standaloneradioapps/on; sed -i s/1.0.21/1.0.17/ $R/etc/standaloneradioapps/VERSION");
    assert_eq!(tried(&mut r, &[app("Aaa", 1)]), ["requires Apps 1.0.21 or newer"]);
    r.sh("sed -i s/1.0.17/1.0.21/ $R/etc/standaloneradioapps/VERSION");
    // the Apps package was installed and the radio not restarted since: the applets in use are another folder
    r.sh("cp -r $V/applets $V/old; use $V/old");
    assert_eq!(tried(&mut r, &[app("Aaa", 1)]), ["restart the radio first"]);
    // another firmware: the volume is not mounted at this start, and after the reading it is not either
    r.sh("use $V/applets");
    r.host(&["start", "quiet"]);
    r.sh("echo 9.0.2 r17170 > $R/etc/squeezeos.version; : > $W/calls");
    assert_eq!(tried(&mut r, &[app("Aaa", 1)]), ["requires the Apps package"]);
    assert_eq!(r.sh("cut -d' ' -f1,5 $W/calls | uniq; grep -c sbdata $R/proc/mounts"), "mount rw\numount\nmount ro\numount\n0");
    r.sh("echo 9.0.2 r17164 > $R/etc/squeezeos.version");
    r.host(&["start", "normal"]);
    // names in use
    assert_eq!(tried(&mut r, &[app("Clock", 1), app("Squeezebox", 1), app("AirPlay", 1), app("ToolkitAgent", 1)]), ["name already in use", "name already in use", "replaces files of the Apps package", "name already in use"]);
    // one that cannot go holds up no other
    let d = install(&mut r, &[app("Clock", 1), app("Aaa", 1)]).unwrap();
    assert_eq!((d.installed, d.failed.len(), r.restarts), (vec!["Aaa".to_string()], 1, 1));
}

/// An app folder that is there without a receipt is somebody's: it is not replaced and not removed. One without a Meta file is
/// what a Remove or a firmware update left: its files stay, in the app that takes the name.
#[test]
#[cfg_attr(not(target_os = "linux"), ignore)]
fn an_app_folder_without_a_receipt() {
    let by_hand = "mkdir $U/ExampleApp; echo hand > $U/ExampleApp/ExampleAppMeta.lua";
    let mut r = StandIn::new();
    r.sh(by_hand);
    let before = r.files();
    let s = state(&mut r);
    assert!(s.installed.is_empty() && s.removable().is_empty() && s.names.contains(&"ExampleApp".to_string()));
    assert_eq!(install(&mut r, &versions()[..1]).unwrap().failed, [("ExampleApp".to_string(), "name already in use".to_string())]);
    remove(&mut r, &["ExampleApp"]).unwrap();
    assert_eq!(r.files(), before);
    // a receipt without its last line is none
    r.sh("mkdir $U/ExampleApp/.receipt; echo '00 5 644 ExampleAppMeta.lua' > $U/ExampleApp/.receipt/files");
    assert!(state(&mut r).installed.is_empty());
    remove(&mut r, &["ExampleApp"]).unwrap();
    assert_eq!(r.files().len(), 2);
    // it came between the reading and the last step: seen there too
    r.sh("rm -r $U/ExampleApp");
    r.before = Some((" place ".to_string(), by_hand.to_string()));
    r.restarts = 0;
    assert_eq!(install(&mut r, &versions()[..1]).unwrap().failed, [("ExampleApp".to_string(), "name already in use".to_string())]);
    assert_eq!((r.files(), r.restarts), (before, 0));
    // a folder of the firmware that has no Meta file
    let app = opened("Squeezebox", "Some App", "1.0.0", "Example Author", &[]);
    assert_eq!(on(radio::copy(&mut r, HARDWARE, &app, &|_| {})).unwrap(), 6);
    on(call(&mut r, HARDWARE, &["finish"], 60)).unwrap();
    assert_eq!(r.sh("cat $U/Squeezebox/SqueezeboxApplet.lua; ls -A $U | grep -c '^\\.S'"), "of the radio\n0");
    // no Meta file: nobody's
    r.sh("rm $U/ExampleApp/ExampleAppMeta.lua; echo own > \"$U/ExampleApp/written by app.txt\"");
    assert!(!state(&mut r).names.contains(&"ExampleApp".to_string()));
    assert_eq!(install(&mut r, &versions()[..1]).unwrap(), done(&["ExampleApp"]));
    let files = r.files();
    assert_eq!((loaded(&files), left_over(&files).len()), (Some("1"), 0));
    assert!(files.contains(&"ExampleApp/written by app.txt=own".to_string()));
}

/// Installed is what has a whole receipt and every file with its size.
#[test]
#[cfg_attr(not(target_os = "linux"), ignore)]
fn a_file_that_is_missing_or_cut() {
    for damage in ["rm $U/ExampleApp/img/1.png", ": > $U/ExampleApp/ExampleAppApplet.lua"] {
        let mut r = base(true, false);
        assert_eq!(state(&mut r).interrupted(), None);
        r.sh(damage);
        let s = state(&mut r);
        assert_eq!(s.interrupted().map(|a| a.title()).as_deref(), Some("Example App 1.0.0"), "{damage}");
        assert_eq!(install(&mut r, &versions()[..1]).unwrap(), done(&["ExampleApp"]));
        assert_eq!((loaded(&r.files()), state(&mut r).interrupted()), (Some("1"), None));
    }
}

/// What an app wrote into its own folder, under any name, stays through an update; what the new version brings wins.
#[test]
#[cfg_attr(not(target_os = "linux"), ignore)]
fn files_the_app_wrote_itself() {
    let mut r = base(true, false);
    // a folder that is none of ours, whatever it is called
    r.sh("mkdir $U/.my-things.old; echo x > $U/.my-things.old/x");
    r.sh("cd $U/ExampleApp; echo a > \"it's a file\"; mkdir -p 'my data/deep' empty; echo b > 'my data/deep/x y'; echo c > only_in_2.png; echo d > img/mine.png; ln -s /nowhere link; echo e > -rf; printf f > 'two\nlines'");
    install(&mut r, &versions()[1..]).unwrap();
    let files = r.files();
    assert_eq!(loaded(&files), Some("2"));
    for f in ["ExampleApp/it's a file=a", "ExampleApp/my data/deep/x y=b", "ExampleApp/img/mine.png=d", "ExampleApp/-rf=e"] {
        assert!(files.contains(&f.to_string()), "{f}\n{files:#?}");
    }
    assert_eq!(r.sh("cd $U/ExampleApp; readlink link; cat 'two\nlines'; ls -d empty 2>/dev/null; ls -A $U | grep -c '^\\.E'; cat $U/.my-things.old/x"), "/nowhere\nf0\nx");
    // and through a Remove, in a folder that is not loaded
    remove(&mut r, &["ExampleApp"]).unwrap();
    let files = r.files();
    assert_eq!((loaded(&files), files.iter().filter(|f| f.contains("/only_in_") || f.contains("receipt") || f.ends_with(".lua")).count()), (None, 0));
    assert!(files.contains(&"ExampleApp/my data/deep/x y=b".to_string()));
}

/// An installer of another package, another radio at the address, a command of an earlier connection that never ends.
#[test]
#[cfg_attr(not(target_os = "linux"), ignore)]
fn others_at_work() {
    let mut r = base(true, false);
    let before = r.files();
    r.sh("mkdir -p $R/tmp/uesr_toolkit; setsid sleep 300 > /dev/null 2>&1 < /dev/null & echo $! > $R/tmp/uesr_toolkit/pid");
    assert!(install(&mut r, &versions()[1..]).unwrap_err().to_string().starts_with("An installer from before is still running"));
    assert!(remove(&mut r, &["ExampleApp"]).unwrap_err().to_string().starts_with("An installer from before is still running"));
    r.sh("kill `cat $R/tmp/uesr_toolkit/pid`; rm -r $R/tmp/uesr_toolkit; echo 00:04:20:11:22:33 > $R/sys/class/net/eth1/address");
    assert!(install(&mut r, &versions()[1..]).unwrap_err().to_string().contains("another radio answers"));
    assert!(remove(&mut r, &["ExampleApp"]).unwrap_err().to_string().contains("another radio answers"));
    assert_eq!((r.files(), r.restarts), (before, 0));
    r.sh("echo 00:04:20:aa:bb:cc > $R/sys/class/net/eth1/address");

    // a copy whose connection is gone waits for the rest of it: the next command ends it
    let script = radio::script(&r.root(), HARDWARE);
    on(r.exec("cat > $W/r/tmp/s.sh", Some(script.as_bytes()), 5, &|_| false)).unwrap();
    r.sh("mkfifo $W/never; setsid sleep 300 > $W/never 2> /dev/null & echo $! > $W/holds; setsid sh $W.sh run $W \"$BBX\" \"sh $R/tmp/s.sh uesr-3rd take ExampleApp\" < $W/never > /dev/null 2>&1 & for i in 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 19 20 21 22 23 24 25 26 27 28 29; do [ -d $V/applets/.ExampleApp.new ] && [ -s $R/tmp/uesr_3rd.pid ] && break; sleep 1; done; cut -d' ' -f1 $R/tmp/uesr_3rd.pid > $W/first");
    let begin = std::time::Instant::now();
    assert_eq!(r.sh("ls -d $V/applets/.ExampleApp.new | wc -l; kill -0 `cat $W/first` && echo runs"), "1\nruns");
    install(&mut r, &versions()[1..]).unwrap();
    assert_eq!((loaded(&r.files()), r.sh("kill -0 `cat $W/first` 2>/dev/null || echo ended")), (Some("2"), "ended".to_string()));
    r.sh("kill `cat $W/holds`");
    assert!(begin.elapsed().as_secs() < 250, "it waited for the other one");
}

/// Two commands that come at the same moment, from two Toolkits: they never work at once.
#[test]
#[cfg_attr(not(target_os = "linux"), ignore)]
fn two_commands_at_the_same_moment() {
    let mut r = StandIn::new();
    let hold = "hold() {\n\talone\n\to=`cat $R/in 2>/dev/null`\n\t[ -z \"$o\" ] || ! kill -0 $o 2>/dev/null || echo both >> $R/both\n\techo $$ > $R/in\n\tsleep 0.2\n\t[ \"`cat $R/in`\" = $$ ] || echo both >> $R/both\n\texit 0\n}\n\nshift\n";
    let script = radio::script(&r.root(), HARDWARE).replace("\nshift\n", &format!("\n{hold}"));
    on(r.exec("cat > $W/r/tmp/h.sh", Some(script.as_bytes()), 5, &|_| false)).unwrap();
    r.sh("i=0; while [ $i -lt 15 ]; do i=$((i + 1)); for n in 1 2; do sh $W.sh run $W \"$BBX\" \"sh $R/tmp/h.sh uesr-3rd hold\" > /dev/null 2>&1 & done; wait; done");
    assert_eq!(r.sh("[ -s $R/in ] && echo ran; cat $R/both 2>/dev/null"), "ran");
}

/// Remove in the first seconds of a start: the volume is not mounted yet, the interface has not begun. The rename waits for the
/// volume and for nothing else; the files go once the radio is up long enough.
#[test]
#[cfg_attr(not(target_os = "linux"), ignore)]
fn remove_in_the_first_seconds_of_a_start() {
    let mut r = base(true, false);
    r.sent.clear();
    r.host(&["start", "early", "32"]);
    r.host(&["later", "2"]);
    r.events.extend([Event::Up(93), Event::Up(94), Event::Up(95)]);
    r.before = Some((" since".to_string(), "ls -A $V/applets > $W/seen".to_string()));
    remove(&mut r, &["ExampleApp"]).unwrap();
    // before anything else was asked, the app had lost its name
    let seen = r.sh("cat $W/seen");
    assert!(seen.contains(".ExampleApp.gone") && !seen.lines().any(|l| l == "ExampleApp"), "{seen}");
    assert_eq!(r.sent.iter().map(|c| c.rsplit(' ').next().unwrap()).collect::<Vec<_>>(), ["ExampleApp", "since", "since", "since", "restart", "since"]);
    assert_eq!((r.files().len(), r.restarts), (0, 1));
}

/// A reading in those seconds waits until the radio has mounted the volume itself: mounted by the Toolkit, it would stay read
/// only for the whole start.
#[test]
#[cfg_attr(not(target_os = "linux"), ignore)]
fn a_reading_in_the_first_seconds_mounts_nothing() {
    let mut r = base(true, false);
    r.host(&["start", "early", "32"]);
    r.sh(": > $W/calls");
    // the start takes longer than a reading waits: this one says nothing of the apps, the next one does
    let s = state(&mut r);
    assert_eq!((s.installed.len(), r.sh("cat $W/calls")), (0, String::new()));
    r.host(&["arrive"]);
    let s = state(&mut r);
    assert_eq!((s.installed.len(), s.tree, r.sh("cat $W/calls")), (1, true, String::new()));
}

/// A radio that the app restarts again and again. The Remove comes during the hang: the radio still ends that start, and the
/// next one is without the app. No further restart is needed.
#[test]
#[cfg_attr(not(target_os = "linux"), ignore)]
fn remove_while_an_app_blocks_the_radio() {
    let mut r = base(true, true);
    r.host(&["start", "normal", "56"]);
    r.events.extend([Event::Up(60), Event::Restarts("normal", 40), Event::Up(94), Event::Up(95)]);
    remove(&mut r, &["ExampleApp"]).unwrap();
    let files = r.files();
    assert_eq!((loaded(&files), left_over(&files), files.len(), r.restarts), (None, Vec::new(), 2, 0));
}

/// The start the boot guard makes with the firmware's own applets: the volume is not mounted. The reading still finds the app
/// and leaves the volume as it was; the Remove mounts it for its two steps.
#[test]
#[cfg_attr(not(target_os = "linux"), ignore)]
fn remove_in_the_quiet_start() {
    let mut r = base(true, false);
    r.host(&["start", "quiet"]);
    assert!(!r.files().iter().any(|f| f.contains("ExampleApp")), "the interface does not see it");
    r.sh(": > $W/calls");
    let s = state(&mut r);
    assert_eq!((s.installed.iter().map(|a| (a.title(), a.whole)).collect::<Vec<_>>(), s.tree), (vec![("Example App 1.0.0".to_string(), true)], false));
    assert_eq!(refusal(&versions()[1].package, &s, &[]), Some(Refusal::RestartFirst));
    assert_eq!(r.sh("cat $W/calls; grep -c sbdata $R/proc/mounts"), format!("mount -t ubifs -o ro ubi0:sbdata {0}\numount {0}\n0", r.sh("echo $V")));
    r.sh(": > $W/calls");
    remove(&mut r, &["ExampleApp"]).unwrap();
    assert_eq!(r.sh("cut -d' ' -f1-5 $W/calls"), "mount -t ubifs -o rw\numount\nmount -t ubifs -o rw\numount".replace("\numount", &format!("\numount {}", r.sh("echo $V"))));
    assert_eq!((r.files().len(), r.restarts), (0, 1));
    // a volume that cannot be mounted: nothing is said of the apps, and no Remove is pretended
    let mut r = base(true, false);
    r.host(&["start", "quiet"]);
    r.sh(": > $W/no_mount");
    assert!(state(&mut r).installed.is_empty());
}

/// The answer to the last step is lost: the app is found in place, and not copied again.
#[test]
#[cfg_attr(not(target_os = "linux"), ignore)]
fn an_answer_that_is_lost() {
    let mut r = base(true, true);
    r.unheard = Some(" place ".to_string());
    install(&mut r, &versions()[1..]).unwrap();
    assert_eq!((loaded(&r.files()), r.restarts, r.sent.iter().filter(|c| c.contains(" take ")).count()), (Some("2"), 1, 1));
    // of a Remove: asked again, there is nothing left to rename
    let mut r = base(true, false);
    r.unheard = Some(" gone ".to_string());
    remove(&mut r, &["ExampleApp"]).unwrap();
    assert_eq!((r.files().len(), r.restarts), (0, 1));
    // a radio that does not come back ends it with the words of the other cards
    let mut r = base(true, false);
    (r.unheard, r.before) = (Some(" take ".to_string()), Some((" take ".to_string(), "rm -r $R/var".to_string())));
    r.host(&["arm", "1"]);
    assert!(install(&mut r, &versions()[1..]).unwrap_err().to_string().starts_with("Lost the connection to the radio ("));
}

/// The whole of it over a real SSH connection on this PC, as the window asks for it: the reading of the radio with its apps,
/// two packages with one restart, one Remove; then a Remove for a radio that is not on the network yet.
#[test]
#[cfg_attr(not(target_os = "linux"), ignore)]
fn over_a_real_connection() {
    let r = StandIn::new();
    let address = r.play(1, 0, std::time::Duration::ZERO);
    let id = crate::identify(address, "x").unwrap();
    assert!(id.third_party.read && id.third_party.tree && id.third_party.installed.is_empty());
    let large = [3u8; 700_000];
    let apps = [opened("ExampleApp", "Example App", "1.0.0", "Example Author", &[("a.bin", &large)]), opened("NightLight", "Night Light", "1.1.0", "Another Author", &[])];
    let told = RefCell::new(Vec::new());
    let (d, now) = super::install(address, "x", &id, &apps, &|t, part| told.borrow_mut().push((t.to_string(), part))).unwrap();
    assert_eq!(d, done(&["ExampleApp", "NightLight"]));
    let now = now.unwrap();
    assert_eq!(now.third_party.installed.iter().map(|a| (a.title(), a.whole)).collect::<Vec<_>>(), [("Example App 1.0.0".to_string(), true), ("Night Light 1.1.0".to_string(), true)]);
    assert_ne!(now.boot_id, id.boot_id);
    // the bar moves while the bytes go out
    let told = told.into_inner();
    assert!(told.iter().filter(|(t, _)| t == "Installing Example App 1.0.0 (1 of 2).").count() > 10 && told.windows(2).all(|w| w[0].1 <= w[1].1), "{told:?}");
    assert_eq!(told.last().unwrap().0, "The radio is restarting. Waiting for it to come back.");

    let after = super::remove(address, "x", &now, &now.third_party.installed[..1], &|_, _| {}).unwrap().unwrap();
    assert_eq!(after.third_party.installed.iter().map(|a| a.title()).collect::<Vec<_>>(), ["Night Light 1.1.0"]);

    // the same radio, on the network only in three seconds
    let later = r.play(2, 0, std::time::Duration::from_secs(3));
    let after = super::remove(later, "x", &after, &after.third_party.installed, &|_, _| {}).unwrap().unwrap();
    assert!(after.third_party.read && after.third_party.installed.is_empty() && r.files().is_empty());
}

/// An app hangs the radio and its Remove comes in the third such start: the next one is the boot guard's quiet start, without
/// any of the apps, and needs one more.
#[test]
#[cfg_attr(not(target_os = "linux"), ignore)]
fn remove_in_the_third_hanging_start() {
    let mut r = base(true, true);
    r.host(&["start", "normal", "56"]);
    r.events.extend([Event::Up(60), Event::Restarts("quiet", 40), Event::Up(94), Event::Up(95)]);
    remove(&mut r, &["ExampleApp"]).unwrap();
    assert_eq!((loaded(&r.files()), r.restarts, state(&mut r).tree), (None, 1, true));
}

/// In the quiet start the volume can be mounted read only already.
#[test]
#[cfg_attr(not(target_os = "linux"), ignore)]
fn remove_on_a_volume_mounted_read_only() {
    // by hand
    let mut r = base(true, false);
    r.host(&["start", "quiet"]);
    r.sh("sh $W.sh mounted $W \"$BBX\" -t ubifs -o ro ubi0:sbdata $V");
    remove(&mut r, &["ExampleApp"]).unwrap();
    assert_eq!((r.files().len(), r.restarts), (0, 1));
}

/// A reading in the quiet start whose connection ends after its first line takes the volume off all the same.
#[test]
#[cfg_attr(not(target_os = "linux"), ignore)]
fn a_reading_that_is_cut_off() {
    let mut r = base(true, false);
    r.host(&["start", "quiet"]);
    let script = radio::script(&r.root(), "");
    on(r.exec("cat > $W/r/tmp/s.sh", Some(script.as_bytes()), 5, &|_| false)).unwrap();
    on(r.exec("sh $W/r/tmp/s.sh uesr-3rd state | head -n 1", None, 5, &|_| false)).unwrap();
    assert_eq!(r.sh("grep -c sbdata $R/proc/mounts"), "0");
}

/// The volume cannot be made writable, or the rename does not work: the radio says so, and the Toolkit asks again.
#[test]
#[cfg_attr(not(target_os = "linux"), ignore)]
fn a_rename_that_fails() {
    let mut r = base(true, false);
    r.host(&["start", "quiet"]);
    r.sh("sh $W.sh mounted $W \"$BBX\" -t ubifs -o ro ubi0:sbdata $V; : > $W/no_mount");
    assert_eq!(on(call(&mut r, HARDWARE, &["gone", "ExampleApp"], 60)).unwrap().0, 7);
    let mut r = base(true, false);
    r.sh("echo mv ExampleApp > $W/fail");
    assert_eq!(on(call(&mut r, HARDWARE, &["gone", "ExampleApp"], 60)).unwrap().0, 7);
    r.sh("echo mv ExampleApp > $W/fail");
    remove(&mut r, &["ExampleApp"]).unwrap();
    assert_eq!((r.files().len(), r.restarts), (0, 1));
}

/// The start the Toolkit ends itself is no failed start, for the boot guard and for the picture library. Starts that ended by
/// themselves before it still count.
#[test]
#[cfg_attr(not(target_os = "linux"), ignore)]
fn the_counts_of_short_starts() {
    let set = |r: &mut StandIn, up: u32, guard: u32, pictures: u32| {
        r.host(&["start", "normal", &up.to_string()]);
        r.sh(&format!("mkdir -p $R/etc/standalonebase $V/sdl_image; echo {guard} > $R/etc/standalonebase/boot-unfinished; echo {pictures} > $V/sdl_image/.starts"));
    };
    let counts = |r: &StandIn| r.sh("cat $R/etc/standalonebase/boot-unfinished 2>/dev/null || echo none; cat $V/sdl_image/.starts 2>/dev/null || echo none").replace('\n', " ");
    let mut r = base(true, false);
    // the usual case: the start before was a good one
    set(&mut r, 100, 1, 1);
    install(&mut r, &versions()[1..]).unwrap();
    assert_eq!((counts(&r), r.restarts), ("none none".to_string(), 1));
    // two starts had ended by themselves before this one. Taken back once, although the restart is asked for again
    set(&mut r, 100, 3, 2);
    r.restarts_lost = 2;
    install(&mut r, &versions()[1..]).unwrap();
    assert_eq!(counts(&r), "2 1");
    // only the answer to the last step before the restart is lost
    set(&mut r, 100, 3, 2);
    r.unheard = Some(" finish restart".to_string());
    install(&mut r, &versions()[1..]).unwrap();
    assert_eq!(counts(&r), "2 1");
    // nothing is installed: this start goes on, and the radio judges it
    set(&mut r, 100, 3, 2);
    assert_eq!(install(&mut r, &[opened("Clock", "Clock", "1.0.0", "Example Author", &[])]).unwrap().failed.len(), 1);
    assert_eq!(counts(&r), "3 2");
    // a Remove does the same
    set(&mut r, 100, 3, 2);
    remove(&mut r, &["ExampleApp"]).unwrap();
    assert_eq!((counts(&r), r.restarts), ("2 1".to_string(), 4));
    // the radio started again by itself after the rename: this start goes on, and only the library's count is taken back
    let mut r = base(true, false);
    set(&mut r, 60, 3, 2);
    r.events.extend([Event::Up(60), Event::Restarts("normal", 95)]);
    remove(&mut r, &["ExampleApp"]).unwrap();
    assert_eq!((counts(&r), r.restarts), ("3 1".to_string(), 0));
}

/// While the Toolkit counts down after a start of the radio, it says something now and then: a connection that is silent for
/// too long is given up.
#[test]
#[cfg_attr(not(target_os = "linux"), ignore)]
fn a_wait_longer_than_the_silence() {
    let r = StandIn::new();
    let address = r.play(3, 0, std::time::Duration::ZERO);
    let expected = crate::identify(address, "x").unwrap();
    r.sh("echo 78.10 1.00 > $R/proc/uptime");
    let mut radio = crate::apps::SshRadio { address, password: "x".to_string(), expected, session: None, quiet: 14 };
    let begin = std::time::Instant::now();
    std::thread::scope(|s| {
        s.spawn(|| {
            std::thread::sleep(std::time::Duration::from_secs(5));
            r.sh("echo 95.10 1.00 > $R/proc/uptime");
        });
        on(async {
            radio.reconnect().await.unwrap();
            crate::apps::wait_settled(&mut radio, 0.0, &|_, _| {}).await
        })
        .unwrap();
    });
    assert!(begin.elapsed().as_secs() >= 16, "it did not wait");
}

fn two_apps() -> [Opened; 2] {
    [opened("AppOne", "App One", "1.0.0", "Example Author", &[]), opened("AppTwo", "App Two", "1.0.0", "Example Author", &[])]
}

/// The connection is lost for good at a later app: those in place come into use all the same.
#[test]
#[cfg_attr(not(target_os = "linux"), ignore)]
fn the_apps_before_a_lost_connection() {
    let apps = two_apps();
    let titles = |r: &mut StandIn| state(r).installed.iter().map(|a| a.title()).collect::<Vec<_>>();
    let mut r = StandIn::new();
    r.lost = Some((" take AppTwo".to_string(), 3));
    assert!(install(&mut r, &apps).unwrap_err().to_string().starts_with("Lost the connection to the radio ("));
    assert_eq!((r.restarts, titles(&mut r)), (1, vec!["App One 1.0.0".to_string()]));
    // no app in place: no restart
    let mut r = StandIn::new();
    r.lost = Some((" take AppOne".to_string(), 3));
    assert!(install(&mut r, &apps).is_err());
    assert_eq!((r.restarts, titles(&mut r).len()), (0, 0));
}

/// The restart is asked for again where it did not get through, and not a second time where it did.
#[test]
#[cfg_attr(not(target_os = "linux"), ignore)]
fn a_restart_that_is_lost() {
    let apps = two_apps();
    for lost in 1..=3 {
        let mut r = StandIn::new();
        r.restarts_lost = lost;
        let end = install(&mut r, &apps[..1]);
        assert_eq!((end.is_ok(), r.restarts), if lost < 3 { (true, 1) } else { (false, 0) }, "{lost}");
    }
    let mut r = StandIn::new();
    r.restart_unheard = true;
    assert_eq!((install(&mut r, &apps[..1]).unwrap(), r.restarts), (done(&["AppOne"]), 1));
    let mut r = base(true, false);
    r.restart_unheard = true;
    remove(&mut r, &["ExampleApp"]).unwrap();
    assert_eq!((r.files().len(), r.restarts), (0, 1));
}

/// The last rename of an update does not work: the version before is in place, as the Toolkit says.
#[test]
#[cfg_attr(not(target_os = "linux"), ignore)]
fn an_update_whose_last_rename_fails() {
    let mut r = base(true, false);
    r.sh("echo mv .ExampleApp.new ExampleApp > $W/fail");
    assert_eq!(install(&mut r, &versions()[1..]).unwrap().failed, [("ExampleApp".to_string(), "the copy broke off on the radio".to_string())]);
    assert_eq!((loaded(&r.files()), left_over(&r.files()).len(), r.restarts), (Some("1"), 0, 0));
}

/// A file that cannot be deleted at the first try: the receipt stays with it, and the next Remove or install ends it.
#[test]
#[cfg_attr(not(target_os = "linux"), ignore)]
fn a_deletion_that_fails() {
    // of a Remove
    let mut r = base(true, true);
    r.sh("echo rm ExampleAppMeta.lua > $W/fail");
    remove(&mut r, &["ExampleApp"]).unwrap();
    let s = state(&mut r);
    assert_eq!((loaded(&r.files()), s.installed.len(), s.removable().iter().map(|a| a.title()).collect::<Vec<_>>()), (None, 0, vec!["Example App 1.0.0".to_string()]));
    remove(&mut r, &["ExampleApp"]).unwrap();
    let files = r.files();
    assert_eq!((loaded(&files), left_over(&files), files.len()), (None, Vec::new(), 2));
    // of an update, at each try of that install
    let mut r = base(true, true);
    r.sh("echo rm only_in_1.png > $W/fails");
    assert_eq!(install(&mut r, &versions()[1..]).unwrap(), done(&["ExampleApp"]));
    assert_eq!(state(&mut r).interrupted().map(|a| a.title()).as_deref(), Some("Example App 1.0.1"));
    r.sh("rm $W/fails");
    install(&mut r, &versions()[1..]).unwrap();
    let files = r.files();
    assert_eq!((loaded(&files), left_over(&files), files.iter().filter(|f| f.contains("written by app") || f.contains("/.notes")).count()), (Some("2"), Vec::new(), 2));
    assert!(state(&mut r).left.is_empty());
    // a file of the receipt that is a folder now holds nothing up
    let mut r = base(true, false);
    r.sh("rm $U/ExampleApp/only_in_1.png; mkdir $U/ExampleApp/only_in_1.png; echo own > $U/ExampleApp/only_in_1.png/x");
    remove(&mut r, &["ExampleApp"]).unwrap();
    assert_eq!((r.files(), state(&mut r).left.len()), (vec!["ExampleApp/only_in_1.png/x=own".to_string()], 0));
}

/// The app's own files where the flash is full or faulty: never deleted for it. A folder of them goes in one piece.
#[test]
#[cfg_attr(not(target_os = "linux"), ignore)]
fn own_files_that_cannot_be_moved() {
    let own = |r: &StandIn| r.files().iter().filter(|f| f.starts_with("ExampleApp/mydata/")).count();
    let mut r = base(true, false);
    r.sh("mkdir $U/ExampleApp/mydata; i=0; while [ $i -lt 100 ]; do echo x > $U/ExampleApp/mydata/$i; i=$((i + 1)); done; echo mkdir mydata > $W/fails");
    r.before = Some((" place ".to_string(), ": > $W/count".to_string()));
    install(&mut r, &versions()[1..]).unwrap();
    assert_eq!((own(&r), loaded(&r.files())), (100, Some("2")));
    let programs: usize = r.sh("grep -c 'mv\\|mkdir' $W/count; rm $W/count $W/fails").parse().unwrap();
    assert!(programs < 20, "{programs} programs for 100 files");
    r.sh("echo mv mydata > $W/fails");
    install(&mut r, &versions()[..1]).unwrap();
    assert_eq!((own(&r), loaded(&r.files())), (0, Some("1")));
    r.sh("rm $W/fails");
    install(&mut r, &versions()[..1]).unwrap();
    assert_eq!((own(&r), loaded(&r.files()), state(&mut r).left.len()), (100, Some("1"), 0));
}

/// The same version again, to mend an app that lost a file; the connection is lost before the copy, or at the last step.
#[test]
#[cfg_attr(not(target_os = "linux"), ignore)]
fn mending_with_a_lost_connection() {
    let ends = [" take ", " place "].map(|step| {
        let mut r = base(true, false);
        r.sh("rm $U/ExampleApp/img/1.png");
        r.lost = Some((step.to_string(), 1));
        assert_eq!(install(&mut r, &versions()[..1]).unwrap(), done(&["ExampleApp"]));
        (loaded(&r.files()), state(&mut r).interrupted().is_none(), r.restarts)
    });
    assert_eq!(ends, [(Some("1"), true, 1); 2]);
}

/// Folders that differ in capitals only are the same app for the radio, unless there is no app in one of them.
#[test]
#[cfg_attr(not(target_os = "linux"), ignore)]
fn capitals() {
    let app = |folder: &str| opened(folder, &format!("The {folder}"), "1.0.0", "Example Author", &[]);
    let mut r = StandIn::new();
    let d = install(&mut r, &[app("NightLight"), app("Nightlight")]).unwrap();
    assert_eq!((d.installed, d.failed), (vec!["NightLight".to_string()], vec![("Nightlight".to_string(), "name already in use".to_string())]));
    // sent past the look the PC takes first
    assert_eq!(on(radio::copy(&mut r, HARDWARE, &app("Airplay"), &|_| {})).unwrap(), 6);
    on(call(&mut r, HARDWARE, &["finish"], 60)).unwrap();
    // what a Remove left of an app's own files
    let mut r = StandIn::new();
    r.sh("mkdir $U/Nightlight; echo own > $U/Nightlight/own.txt");
    assert_eq!(install(&mut r, &[app("NightLight")]).unwrap(), done(&["NightLight"]));
}

/// Another Toolkit's copy is no leftover, and the other cards wait for it, but not for ever.
#[test]
#[cfg_attr(not(target_os = "linux"), ignore)]
fn while_another_toolkit_copies() {
    let mut r = base(true, false);
    let script = radio::script(&r.root(), HARDWARE);
    on(r.exec("cat > $W/r/tmp/s.sh", Some(script.as_bytes()), 5, &|_| false)).unwrap();
    // the first of its files is there, the rest is on the way
    r.sh("mkdir -p $W/t/.receipt; printf 'name = Night Light\\nversion = 1.0.0\\n' > $W/t/.receipt/package.ini; head -c 30000 /dev/zero > $W/t/a.bin; tar -c -f $W/p.tar -C $W/t .receipt a.bin; mkfifo $W/never; setsid sleep 300 > $W/never 2> /dev/null & echo $! > $W/holds; ( head -c 15000 $W/p.tar; exec cat $W/never ) | setsid sh $W.sh run $W \"$BBX\" \"sh $R/tmp/s.sh uesr-3rd take NightLight\" > /dev/null 2>&1 & for i in 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15; do [ -s $V/applets/.NightLight.new/.receipt/package.ini ] && break; sleep 1; done");
    let s = state(&mut r);
    assert_eq!((s.left.len(), s.installed.len(), s.interrupted()), (0, 1, None));
    let busy = |r: &mut StandIn| on(crate::apps::still_running(r)).unwrap();
    assert!(busy(&mut r));
    let job = crate::engine::Job { opened: None, command: "sh install.sh".to_string(), kept: None, restart_after: false };
    assert!(on(crate::engine::run_on(&mut r, &job, Path::new("/tmp"), &|_, _| {})).unwrap_err().to_string().starts_with("An installer from before is still running"));
    // its computer went away long ago
    r.sh("echo 1500.10 1.00 > $R/proc/uptime");
    assert!(!busy(&mut r));
    assert_eq!(state(&mut r).interrupted().map(|a| a.title()).as_deref(), Some("Night Light 1.0.0"));
    r.sh("kill `cat $W/holds`");
}

/// Not a test: a radio for trying the finished program on it, at 127.77.1.21, for UESR_PLAY_SECONDS. It has two apps when
/// UESR_PLAY_APPS is set. The program looks for it on port 22. At the end it prints what the radio was left with.
#[test]
#[ignore]
fn play_a_radio_with_apps() {
    let mut r = StandIn::new();
    if std::env::var_os("UESR_PLAY_APPS").is_some() {
        install(&mut r, &[opened("DLNARenderer", "DLNA Renderer", "1.0.1", "Example Author", &[]), opened("KitchenTimer", "Kitchen Timer", "1.0.0", "Another Author", &[])]).unwrap();
    }
    println!("{}: {}", r.play(21, 22, std::time::Duration::ZERO), r.w);
    std::thread::sleep(std::time::Duration::from_secs(std::env::var("UESR_PLAY_SECONDS").ok().and_then(|s| s.parse().ok()).unwrap_or(30)));
    println!("{:?}\nstarts: {}\n{:#?}", state(&mut r).installed, r.sh("cat $R/proc/sys/kernel/random/boot_id"), r.files());
}

/// A package of the largest size: 500 files and folders, 10 MB.
#[test]
#[cfg_attr(not(target_os = "linux"), ignore)]
fn a_package_of_the_largest_size() {
    let names: Vec<String> = (0..497).map(|i| format!("a_folder_with_a_name_of_some_length/a_file_with_a_long_name_{i:04}.png")).collect();
    let content: Vec<Vec<u8>> = (0..497).map(|i| vec![i as u8; 21_000]).collect();
    let app = opened("ExampleApp", "Example App", "1.0.0", "Example Author", &names.iter().zip(&content).map(|(n, c)| (n.as_str(), c.as_slice())).collect::<Vec<_>>());
    let mut r = StandIn::new();
    r.sh("echo 60000 > $W/free");
    assert_eq!(install(&mut r, std::slice::from_ref(&app)).unwrap(), done(&["ExampleApp"]));
    let s = state(&mut r);
    assert_eq!(s.installed.iter().map(|a| (a.whole, a.kb)).collect::<Vec<_>>(), [(true, app.package.kb)]);
    install(&mut r, &[app]).unwrap();
    assert_eq!((r.files().len(), state(&mut r).left.len()), (501, 0));
    remove(&mut r, &["ExampleApp"]).unwrap();
    assert!(r.files().is_empty());
}

/// The commands as they are sent have no Windows line end, whatever the checkout made of the file, and name no path of a radio
/// outside the ones they are for.
#[test]
fn the_commands_as_they_are_sent() {
    let s = radio::script("", "00:04:20:AA:BB:CC");
    assert!(s.starts_with("R=\nHW=00:04:20:aa:bb:cc\n") && !s.contains('\r') && s.trim_end().ends_with("shift\n\"$@\""));
    assert!(radio::script("/x y", "").starts_with("R='/x y'\nHW=\n"));
}
