// third_party/tests.rs - tests of the reader of 3rd party packages: a folder of wrong and right packages with the answers of check_package.py, the rules those do not touch, what a radio's answer is read as, each reason why a package cannot be installed, and the room
use super::*;
use std::path::Path;

/// A zip of these files, each stored as it is; a name that ends with "/" is a folder.
pub(super) fn zip(files: &[(&str, &[u8])]) -> Vec<u8> {
    let (mut out, mut list) = (Vec::new(), Vec::new());
    for (name, data) in files {
        let at = out.len() as u32;
        let mut sizes = crc32fast::hash(data).to_le_bytes().to_vec();
        sizes.extend((data.len() as u32).to_le_bytes());
        sizes.extend((data.len() as u32).to_le_bytes());
        sizes.extend((name.len() as u16).to_le_bytes());
        out.extend(b"PK\x03\x04\x14\0\0\x08\0\0\0\0\0\0");
        out.extend(&sizes);
        out.extend(b"\0\0");
        out.extend(name.as_bytes());
        out.extend(*data);
        list.extend(b"PK\x01\x02\x14\0\x14\0\0\x08\0\0\0\0\0\0");
        list.extend(&sizes);
        list.extend([0; 12]);
        list.extend(at.to_le_bytes());
        list.extend(name.as_bytes());
    }
    let (at, size, n) = (out.len() as u32, list.len() as u32, files.len() as u16);
    out.extend(list);
    out.extend(b"PK\x05\x06\0\0\0\0");
    out.extend(n.to_le_bytes());
    out.extend(n.to_le_bytes());
    out.extend(size.to_le_bytes());
    out.extend(at.to_le_bytes());
    out.extend(b"\0\0");
    out
}

pub(super) fn ini(name: &str, version: &str, author: &str) -> String {
    format!("[package]\nkind = 3rd party\nname = {name}\nversion = {version}\nauthor = {author}\ntoolkit = 1.1.80\n")
}

/// The zip of an app with its two Lua files and `more`.
pub(super) fn app_zip(folder: &str, ini: &str, more: &[(&str, &[u8])]) -> Vec<u8> {
    let (meta, applet) = (format!("p/{folder}/{folder}Meta.lua"), format!("p/{folder}/{folder}Applet.lua"));
    let more: Vec<(String, &[u8])> = more.iter().map(|(n, d)| (format!("p/{folder}/{n}"), *d)).collect();
    let mut files: Vec<(&str, &[u8])> = vec![("p/package.ini", ini.as_bytes()), (&meta, b"-- meta\n"), (&applet, b"-- applet\n")];
    files.extend(more.iter().map(|(n, d)| (n.as_str(), *d)));
    zip(&files)
}

/// What the reader says of a zip: the package, and the faults in the checker's words.
fn judge(data: &[u8]) -> (Option<Package>, Vec<String>) {
    let mut faults = Faults::default();
    let p = read(data, Path::new("a.zip"), FIRST_TOOLKIT, &mut faults).map(|(p, _, _)| p);
    (p, faults.said)
}

fn verdict(data: &[u8]) -> Verdict {
    judge(data).0.expect("listed").verdict
}

/// A radio with Community Firmware and the Apps package, as it answers; the names as they are on a real one.
fn good_radio() -> OnRadio {
    OnRadio::from_lines(
        "third.on=yes\nthird.apps=Standalone Radio Apps 1.0.21 for 9.0.2 r17160: Base 0.1.38\nthird.tree=yes\nthird.firmware=9.0.2 r17164\nthird.made=9.0.2 r17164\nthird.free=40000\n\
         third.apps_names=AirPlay AlarmSnooze Bandcamp StandaloneBase StandaloneRadio\nthird.names=AboutJive AlarmSnooze Clock NowPlaying Playback Squeezebox ToolkitAgent\n",
    )
}

fn package(folder: &str, name: &str, version: &str, author: &str, kb: u64) -> Package {
    Package { path: PathBuf::from(format!("{folder}-{version}.zip")), folder: folder.into(), name: name.into(), version: version.into(), author: author.into(), kb, verdict: Verdict::Good }
}

/// What only check_package.py looks at (SCHEMA_NOTES.md, section 2): programs, scripts, pictures, Windows' names, the names of
/// the example, and what is inside the Lua files and strings.txt.
fn the_checkers_alone(message: &str) -> bool {
    let place = message.split([' ', ':']).next().unwrap_or("");
    [
        "this program does not run on the radio",
        "the only shell on the radio is /bin/sh",
        "a script with Windows line ends",
        "saved as UTF-8 with BOM",
        "not a PNG or JPG picture",
        "Windows does not allow this name",
        "is a name of the example",
        "plays an M4A file only",
    ]
    .iter()
    .any(|w| message.contains(w))
        || place.ends_with(".lua") && ["line ", "the line oo.class(", "the function "].iter().any(|w| message[place.len()..].trim_start_matches([':', ' ']).starts_with(w))
        || place.ends_with("/strings.txt")
}

/// The common test: every package of a folder of samples gets the answer check_package.py gave, in its very words, for
/// every rule the Toolkit has; and what the Toolkit lets through although the checker does not is only what is left to
/// the checker. The folder is not part of this source: without it there is nothing to compare.
#[test]
fn the_93_packages_get_the_checkers_answers() {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let folder = here.join("../../../docs/packages_for_others/attack_packages");
    if !folder.is_dir() {
        assert!(!here.ends_with("tools/toolkit/radiolink"), "the project's own packages are gone: {}", folder.display());
        return;
    }
    let answers = std::fs::read_to_string(folder.join("results_3.txt")).unwrap();
    let radio = good_radio();
    let (mut n, mut passed, mut refused, mut lenient) = (0, 0, 0, Vec::new());
    for line in answers.lines() {
        let (zip, answer) = line.split_once(" | ").unwrap();
        n += 1;
        let path = folder.join("zips_2").join(format!("{zip}.zip"));
        let data = std::fs::read(&path).unwrap();
        let mut faults = Faults::default();
        let found = read(&data, &path, FIRST_TOOLKIT, &mut faults).map(|(p, _, _)| p);
        let expected: Vec<&str> = if answer.starts_with("PASS: ") { Vec::new() } else { answer.split(" // ").collect() };
        let ours: Vec<&str> = expected.iter().copied().filter(|m| !the_checkers_alone(m)).collect();

        // the end of the zip is missing: there is no list of files, so nothing says that it is a package at all
        if zip == "z02_cut_off" {
            assert_eq!((found, ours.len()), (None, 1), "{zip}");
            refused += 1;
            continue;
        }
        let p = found.unwrap_or_else(|| panic!("{zip}: not listed"));
        let why = refusal(&p, &radio, &[]);
        // a newer Toolkit is asked for before anything else is looked at
        if zip == "i16_toolkit_that_never_exists" {
            assert_eq!(why, Some(Refusal::NeedsToolkit("9999.0.0".into())), "{zip}");
            refused += 1;
            continue;
        }
        // the names in use: the checker has them in a list, the Toolkit from the radio
        let (taken, ours): (Vec<&str>, Vec<&str>) = ours.into_iter().partition(|m| m.contains("is used by the radio's software") && !faults.said.iter().any(|s| s == m));
        assert_eq!(faults.said, ours, "{zip}");
        let taken = !taken.is_empty();
        if taken {
            assert!(matches!(why, Some(Refusal::ReplacesApps | Refusal::NameInUse)), "{zip}: {why:?}");
        }
        assert_eq!(why.is_some(), taken || !ours.is_empty(), "{zip}: {why:?}");
        // packed with a kernel, and nothing else wrong: that is said
        assert_eq!(why == Some(Refusal::Kernel), !ours.is_empty() && ours.iter().all(|m| m.contains("contains a kernel")), "{zip}: {why:?}");
        match (&why, expected.is_empty()) {
            (None, true) => {
                passed += 1;
                assert_eq!(answer, format!("PASS: {} by {}. App folder {}: {} files, 1 KB.", p.title(), p.author, p.folder, p.kb - 1));
            }
            (None, false) => lenient.push(zip),
            _ => refused += 1,
        }
    }
    println!("{n} packages: {passed} good in both, {refused} refused in both, {} refused by the checker alone: {}", lenient.len(), lenient.join(" "));
    assert_eq!((n, passed, refused, lenient.len()), (93, 11, 49, 33));
}

#[test]
fn a_package_that_is_in_order() {
    let more: [(&str, &[u8]); 2] = [("icon.png", &[7; 3000]), ("lib/deep/data.txt", b"x")];
    let (p, said) = judge(&app_zip("NightLight", &ini("Night Light", "1.1.0", "Another Author"), &more));
    assert_eq!(said, Vec::<String>::new());
    let p = p.unwrap();
    assert_eq!((p.folder.as_str(), p.title().as_str(), p.author.as_str(), p.kb, p.verdict), ("NightLight", "Night Light 1.1.0", "Another Author", 7, Verdict::Good));
    // the content without its top folder, the names with "\", a byte order mark, Windows line ends, a comment, what macOS adds
    let text = format!("\u{feff}{}; a comment\n", ini("Caf\u{e9} Radio & Co", "0.0.1", "A. B.")).replace('\n', "\r\n");
    let files: Vec<(&str, &[u8])> = vec![("package.ini", text.as_bytes()), ("README.md", b"r"), (".DS_Store", b"j"), ("CafeRadio\\CafeRadioMeta.lua", b"m"), ("CafeRadio\\CafeRadioApplet.lua", b"a"), ("__MACOSX/CafeRadio/._x", b"j")];
    let (p, said) = judge(&zip(&files));
    assert_eq!(said, Vec::<String>::new());
    assert_eq!(p.unwrap().title(), "Caf\u{e9} Radio & Co 0.0.1");
}

/// A package that says what it is and has a fault is in the list all the same.
#[test]
fn a_faulty_package_is_listed_and_not_passed_over() {
    let good = ini("Example App", "1.0.0", "Example Author");
    for (what, text, title) in [
        ("no version", good.replace("version = 1.0.0\n", ""), "Example App"),
        ("no name", good.replace("name = Example App\n", ""), "a.zip"),
        ("a name that reads as a message", good.replace("Example App", "Removed. Update available."), "a.zip"),
        ("a line it does not know", format!("{good}icon = a.png\n"), "Example App 1.0.0"),
        ("another section", format!("{good}[install]\nrun = x\n"), "Example App 1.0.0"),
        ("the kind with other capitals", good.replace("3rd party", "3rd Party"), "Example App 1.0.0"),
        ("a character that is not visible", good.replace("3rd party", "3rd\u{7} party"), "Example App 1.0.0"),
        ("an older Toolkit", good.replace("1.1.80", "1.1.72"), "Example App 1.0.0"),
        ("a dot at the end of the name", good.replace("Example App", "Example App."), "a.zip"),
        ("two spaces", good.replace("Example App", "Example  App"), "a.zip"),
        ("only CR at the line ends", good.replace('\n', "\r"), "Example App 1.0.0"),
    ] {
        let p = judge(&app_zip("ExampleApp", &text, &[])).0.unwrap_or_else(|| panic!("{what}: not listed"));
        assert_eq!((p.verdict, format!("{} {}", p.name, p.version).trim()), (Verdict::NotValid, title), "{what}");
    }
    // saved as "Unicode" by Notepad
    let wide: Vec<u8> = [0xff, 0xfe].into_iter().chain(good.encode_utf16().flat_map(|c| c.to_le_bytes())).collect();
    let files: [(&str, &[u8]); 3] = [("p/package.ini", &wide), ("p/ExampleApp/ExampleAppMeta.lua", b"m"), ("p/ExampleApp/ExampleAppApplet.lua", b"a")];
    assert_eq!(verdict(&zip(&files)), Verdict::NotValid);
    // a file larger than any package: its kind is read, nothing is unpacked
    let large = vec![0u8; MAX_ZIP + 1];
    assert_eq!(verdict(&app_zip("ExampleApp", &good, &[("a.bin", &large)])), Verdict::NotValid);
    // and what is no package of this kind is none
    for text in [good.replace("3rd party", "Apps"), "hello".to_string()] {
        assert_eq!(judge(&app_zip("ExampleApp", &text, &[])).0, None);
    }
    assert_eq!(judge(b"no zip").0, None);
    assert_eq!(judge(&zip(&[("p/readme.txt", b"x")])).0, None);
}

#[test]
fn a_package_for_a_newer_toolkit_is_not_judged_further() {
    let text = ini("Weather Clock", "1.0.0", "Another Author").replace("1.1.80", "1.1.90") + "sound = yes\n[later]\nx = 1\n";
    let p = judge(&app_zip("bad name", &text, &[])).0.unwrap();
    assert_eq!((p.verdict.clone(), p.title()), (Verdict::NeedsToolkit("1.1.90".into()), "Weather Clock 1.0.0".to_string()));
    assert_eq!(refusal(&p, &OnRadio::default(), &[]).unwrap().to_string(), "needs Toolkit 1.1.90 or newer");
    // the Toolkit that is asked for has come, and does not know the lines: not valid there
    let mut faults = Faults::default();
    let p = read(&app_zip("bad name", &text, &[]), Path::new("a.zip"), "1.1.90", &mut faults).unwrap().0;
    assert_eq!(p.verdict, Verdict::NotValid);
}

/// The rules the 93 packages do not touch, each with the package beside it that keeps the rule.
#[test]
fn rules_the_93_do_not_touch() {
    let good = ini("Example App", "1.0.0", "Example Author");
    let with = |more: &[(&str, &[u8])]| verdict(&app_zip("ExampleApp", &good, more));
    let long = |n: usize| format!("{}/{}", "d".repeat(40), "f".repeat(n));
    // the path counts from the app folder on: "ExampleApp/" is 11, "d...d/" 41
    assert_eq!((with(&[(&long(38), b"x")]), with(&[(&long(39), b"x")])), (Verdict::Good, Verdict::NotValid));
    assert_eq!((with(&[(&"f".repeat(60), b"x")]), with(&[(&"f".repeat(61), b"x")])), (Verdict::Good, Verdict::NotValid));
    for (name, fits) in [("a..b", true), ("a-", true), ("_a", true), ("-a", false), ("a.", false), (".a", false), ("a b", false), ("loadPriority.lua", false), ("lib/loadPriority.lua", true), ("Settings.lua", false), ("mySettings.lua", true), ("a.lua.txt", false), ("Etc/x", true), ("etc/x", false)] {
        assert_eq!(with(&[(name, b"x")]) == Verdict::Good, fits, "{name}");
    }
    let many = |n: usize| {
        let names: Vec<String> = (0..n).map(|i| format!("f{i}")).collect();
        with(&names.iter().map(|n| (n.as_str(), b"x" as &[u8])).collect::<Vec<_>>())
    };
    assert_eq!((many(498), many(499)), (Verdict::Good, Verdict::NotValid));
    // 10 MB with everything in the zip counted
    let rest = 10 * 1024 * 1024 - good.len() - "-- meta\n".len() - "-- applet\n".len();
    assert_eq!((with(&[("a", &vec![1; rest])]), with(&[("a", &vec![1; rest + 1])])), (Verdict::Good, Verdict::NotValid));
    for (folder, fits) in [("Abc", true), ("Ab", false), ("abc", false), ("A1b", true), ("A_b", false)] {
        assert_eq!(verdict(&app_zip(folder, &good, &[])) == Verdict::Good, fits, "{folder}");
    }
    // a password, and a kernel beside another fault
    let mut locked = app_zip("ExampleApp", &good, &[("a", b"secret")]);
    let at = locked.windows(4).rposition(|w| w == b"PK\x01\x02").unwrap();
    locked[at + 8] |= 1;
    assert_eq!(verdict(&locked), Verdict::NotValid);
    assert_eq!(with(&[("k", b"\x27\x05\x19\x56 a kernel")]), Verdict::Kernel);
    assert_eq!(with(&[("k", b"\x27\x05\x19\x56 a kernel"), ("a b", b"x")]), Verdict::NotValid);
}

#[test]
fn a_folder_is_listed_and_a_package_opened() {
    let folder = std::env::temp_dir().join(format!("uesr_3rd_list_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    let put = |file: &str, data: &[u8]| std::fs::write(folder.join(file), data).unwrap();
    put("a.zip", &app_zip("DlnaRenderer", &ini("DLNA Renderer", "1.0.1", "Example Author"), &[]));
    put("b.zip", &app_zip("DlnaRenderer", &ini("DLNA Renderer", "1.0.10", "Example Author"), &[]));
    put("c.zip", &app_zip("KitchenTimer", &ini("Another Name", "1.0.0", "Third Author"), &[]));
    put("d.zip", b"no zip");
    put("e.txt", &app_zip("Other", &ini("Other", "1.0.0", "Third Author"), &[]));
    let apps = "[package]\nkind = Apps\nname = Standalone Radio Apps\nversion = 1.0.21\ntoolkit = 1.1.0\nstate = state.sh\nsums = MD5SUMS\n[send first]\nfiles = install.sh\n[install]\nrun = sh install.sh\n";
    let version = "Standalone Radio Apps 1.0.21 for 9.0.2 r17160: x\nfile /etc/watchdog.conf 00 -\nfile /mnt/sbdata/applets/AirPlay/AirPlayMeta.lua 00 -\nfile /mnt/sbdata/applets/AirPlay/a.png 00 -\nfile /mnt/sbdata/applets/Weather/WeatherMeta.lua 00 -\n";
    put("f.zip", &zip(&[("q/package.ini", apps.as_bytes()), ("q/state.sh", b"echo fits=yes\n"), ("q/VERSION", version.as_bytes())]));
    let (ours, others) = crate::package::list_all(&folder, FIRST_TOOLKIT);
    assert_eq!(ours.len(), 1);
    assert_eq!(others.packages.iter().map(|p| p.title()).collect::<Vec<_>>(), ["Another Name 1.0.0", "DLNA Renderer 1.0.10", "DLNA Renderer 1.0.1"]);
    assert_eq!(others.apps_names, ["AirPlay", "Weather"]);
    // the packages of the other cards are the same with and without these beside them
    assert_eq!(crate::package::list_folder(&folder, FIRST_TOOLKIT).iter().map(|l| l.path.clone()).collect::<Vec<_>>(), ours.iter().map(|l| l.path.clone()).collect::<Vec<_>>());

    let one = &others.packages[1];
    let opened = open(one, FIRST_TOOLKIT).unwrap();
    assert_eq!(opened.files.iter().map(|f| f.path.as_str()).collect::<Vec<_>>(), ["DlnaRendererApplet.lua", "DlnaRendererMeta.lua"]);
    // another package under the same file name since it was listed
    put("b.zip", &app_zip("DlnaRenderer", &ini("DLNA Renderer", "1.0.11", "Example Author"), &[]));
    assert_eq!(open(one, FIRST_TOOLKIT).unwrap_err(), "This file is damaged. Download it again.");
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn a_radios_answer_is_read() {
    let r = OnRadio::from_lines(
        "third.on=yes\nthird.apps=Standalone Radio Apps 1.0.21 for x\nthird.tree=yes\nthird.free=41234\nthird.apps_names=AirPlay Bandcamp \nthird.names=Clock Playback\n\
         third.app=WeatherClock yes 12\nthird.of.name = Weather Clock\nthird.of.version=0.9.1\r\nthird.of.author=Another Author\n\
         third.app=DlnaRenderer no 800\nthird.of.name=DLNA Renderer\nthird.of.version=1.0.2\nthird.of.author=Example Author\n\
         third.app=DlnaRenderer yes 700\nthird.of.name=The Older Copy\n\
         third.app=../etc yes 1\nthird.of.name=Wrong\n\
         third.left=.NightLight.new\nthird.of.name=Night Light\nthird.of.version=1.1.0\nthird.of.author=Another Author\n\
         third.left=.SleepSounds.gone\nthird.left=.x.new\nthird.left=NoDot.new\n",
    );
    assert_eq!((r.read, r.on, r.tree, r.free_kb), (true, true, true, Some(41234)));
    assert_eq!(r.apps_names, ["AirPlay", "Bandcamp"]);
    let app = |folder: &str, name: &str, version: &str, author: &str, whole, kb| Installed { folder: folder.into(), name: name.into(), version: version.into(), author: author.into(), whole, kb };
    assert_eq!(r.installed, [app("DlnaRenderer", "DLNA Renderer", "1.0.2", "Example Author", false, 800), app("WeatherClock", "Weather Clock", "0.9.1", "Another Author", true, 12)]);
    assert_eq!(r.left.iter().map(|l| (l.what, l.app.title())).collect::<Vec<_>>(), [(What::New, "Night Light 1.1.0".to_string()), (What::Gone, "SleepSounds".to_string())]);
    // no answer at all is no answer
    assert_eq!(OnRadio::from_lines("model=x\n"), OnRadio::default());
}

#[test]
fn what_a_cut_off_left_is_named() {
    let of = |text: &str| OnRadio::from_lines(&format!("third.on=yes\n{text}"));
    let title = |r: &OnRadio| r.interrupted().map(|a| a.title());
    let removable = |r: &OnRadio| r.removable().iter().map(|a| a.title()).collect::<Vec<_>>();
    let app = "third.app=ExampleApp yes 5\nthird.of.name=Example App\nthird.of.version=1.0.0\nthird.of.author=Example Author\n";
    let left = |end: &str, version: &str| format!("third.left=.ExampleApp.{end}\nthird.of.name=Example App\nthird.of.version={version}\nthird.of.author=Example Author\n");
    assert_eq!(title(&of(app)), None);
    // the first install, and an update, cut off while it was copied
    let r = of(&left("new", "1.0.1"));
    assert_eq!((title(&r), removable(&r)), (Some("Example App 1.0.1".into()), vec!["Example App 1.0.1".to_string()]));
    let r = of(&format!("{app}{}", left("new", "1.0.1")));
    assert_eq!((title(&r), removable(&r)), (Some("Example App 1.0.1".into()), vec!["Example App 1.0.0".to_string()]));
    // between the two renames, and after them: the new version is in place
    assert_eq!(title(&of(&format!("{}{}", left("new", "1.0.1"), left("old", "1.0.0")))), Some("Example App 1.0.1".into()));
    assert_eq!(title(&of(&format!("{app}{}", left("old", "0.9.0")))), Some("Example App 1.0.0".into()));
    // the copy had not begun: there is nothing to name
    assert_eq!(title(&of("third.left=.ExampleApp.new\n")), None);
    // a file is gone or has another size
    assert_eq!(title(&of(&app.replace("yes 5", "no 5"))), Some("Example App 1.0.0".into()));
    // a Remove that was cut off: nothing is installed, and Remove is offered again
    let r = of(&left("gone", "1.0.0"));
    assert_eq!((title(&r), removable(&r), r.installed.len()), (None, vec!["Example App 1.0.0".to_string()], 0));
}

/// Each reason in its words, and which one is said when there are several.
#[test]
fn why_a_package_cannot_be_installed() {
    let p = package("DlnaRenderer", "DLNA Renderer", "1.0.2", "Example Author", 800);
    let why = |p: &Package, r: &OnRadio| refusal(p, r, &["AirPlay".to_string(), "Weather".to_string()]).map(|w| w.to_string()).unwrap_or_default();
    let radio = good_radio();
    assert_eq!(why(&p, &radio), "");
    let mut bad = p.clone();
    bad.verdict = Verdict::NotValid;
    assert_eq!(why(&bad, &radio), "not valid");
    bad.verdict = Verdict::Kernel;
    assert_eq!(why(&bad, &radio), "contains a kernel");

    // the app folder's name, whatever its capitals, and the name itself
    let folder = |f: &str| package(f, "Some App", "1.0.0", "Example Author", 5);
    assert_eq!(why(&folder("AirPlay"), &radio), "replaces files of the Apps package");
    assert_eq!(why(&folder("AIRPLAY"), &radio), "replaces files of the Apps package");
    assert_eq!(why(&folder("Clock"), &radio), "name already in use");
    assert_eq!(why(&folder("Squeezebox"), &radio), "name already in use");
    assert_eq!(why(&package("Mine", "Air Play", "1.0.0", "Example Author", 5), &radio), "name already in use");
    // on a radio without the Apps package the names come from the one in the folder
    let bare = OnRadio::from_lines("third.on=no\nthird.names=Clock\n");
    assert_eq!(why(&folder("Weather"), &radio), "");
    assert_eq!(why(&folder("Weather"), &bare), "replaces files of the Apps package");
    assert_eq!(why(&folder("Clock"), &bare), "name already in use");

    // the app is there: an update and an older version are allowed, another author and other capitals are not
    let mut with = radio.clone();
    with.installed = vec![Installed { folder: "DlnaRenderer".into(), name: "DLNA Renderer".into(), version: "1.0.1".into(), author: "Example Author".into(), whole: true, kb: 800 }];
    assert_eq!(why(&p, &with), "");
    assert_eq!(why(&Package { author: "Another Author".into(), ..p.clone() }, &with), "name already in use");
    assert_eq!(why(&Package { folder: "DLNARenderer".into(), ..p.clone() }, &with), "name already in use");

    // the Apps package: absent, switched off, for the firmware before, too old, not in use before a restart
    assert_eq!(why(&p, &bare), "requires the Apps package");
    let change = |f: &dyn Fn(&mut OnRadio)| {
        let mut r = radio.clone();
        f(&mut r);
        r
    };
    assert_eq!(why(&p, &change(&|r| r.on = false)), "requires the Apps package");
    assert_eq!(why(&p, &change(&|r| (r.made, r.tree) = ("9.0.2 r17160".into(), false))), "requires the Apps package");
    assert_eq!(why(&p, &change(&|r| r.apps = "Standalone Radio Apps 1.0.17 for x".into())), "requires Apps 1.0.21 or newer");
    assert_eq!(why(&p, &change(&|r| r.apps = "Standalone Radio Apps 1.1.0 for x".into())), "");
    assert_eq!(why(&p, &change(&|r| r.tree = false)), "restart the radio first");
    // a radio that did not answer refuses nothing; the install asks it again
    assert_eq!(why(&p, &OnRadio::default()), "");
    assert_eq!(Refusal::NoRoom.to_string(), "not enough space");
}

#[test]
fn the_room_for_all_of_them() {
    let (a, b) = (package("Aaa", "A", "1.0.0", "X", 4000), package("Bbb", "B", "1.0.0", "X", 3000));
    let radio = |free: u64, installed: &[(&str, u64)]| OnRadio {
        free_kb: Some(free),
        installed: installed.iter().map(|(f, kb)| Installed { folder: f.to_string(), kb: *kb, ..Default::default() }).collect(),
        ..Default::default()
    };
    // the copy, and for an update of the Apps package 26,000 KB and the app once more
    assert_eq!((fits(&[&a], &radio(34_000, &[])), fits(&[&a], &radio(33_999, &[]))), (true, false));
    // two of them: each alone would go
    assert!(fits(&[&a], &radio(39_999, &[])) && fits(&[&b], &radio(39_999, &[])));
    assert_eq!((fits(&[&a, &b], &radio(40_000, &[])), fits(&[&a, &b], &radio(39_999, &[]))), (true, false));
    // the other apps are copied in that update too
    assert_eq!((fits(&[&a], &radio(35_000, &[("Ccc", 1000)])), fits(&[&a], &radio(34_999, &[("Ccc", 1000)]))), (true, false));
    // an update: the old version leaves its room
    assert_eq!((fits(&[&a], &radio(30_000, &[("Aaa", 4000)])), fits(&[&a], &radio(29_999, &[("Aaa", 4000)]))), (true, false));
    // but only after the new one was copied beside it
    let large = package("Aaa", "A", "1.0.0", "X", 40_000);
    assert_eq!((fits(&[&large], &radio(39_999, &[("Aaa", 60_000)])), fits(&[&large], &radio(46_000, &[("Aaa", 60_000)]))), (false, true));
    // a radio with the Apps package alone, nothing on its volume compressed: 8,618 KB for these apps
    let all = |kb: u64| fits(&[&package("Aaa", "A", "1.0.0", "X", kb)], &radio(43_237, &[]));
    assert_eq!((all(8618), all(8619)), (true, false));
    assert!(fits(&[], &radio(0, &[("Aaa", 1)])) && fits(&[&a], &OnRadio::default()));
}
