// others/tests.rs - tests of the card "3rd party packages": each state of the card and of its lists, in their words
use super::*;
use radiolink::third_party::Verdict;

fn pack(folder: &str, name: &str, version: &str, author: &str) -> Package {
    Package { path: PathBuf::from(format!("{folder}-{version}.zip")), folder: folder.into(), name: name.into(), version: version.into(), author: author.into(), kb: 100, verdict: Verdict::Good }
}

fn dlna(version: &str) -> Package {
    pack("DlnaRenderer", "DLNA Renderer", version, "Example Author")
}

fn found(mut packages: Vec<Package>) -> package::Others {
    radiolink::third_party::sort(&mut packages);
    package::Others { packages, apps_names: vec!["AirPlay".to_string()] }
}

/// A radio as it answers, with these apps ("folder|name|version|author") and what cut-offs left.
fn radio(apps: &[&str], more: &str) -> OnRadio {
    let mut text = "third.on=yes\nthird.apps=Standalone Radio Apps 1.0.21 for x\nthird.tree=yes\nthird.free=40000\nthird.apps_names=AirPlay\nthird.names=Clock\n".to_string();
    for a in apps {
        let [folder, name, version, author] = a.split('|').collect::<Vec<_>>()[..] else { panic!("{a}") };
        text.push_str(&format!("third.app={folder} yes 100\nthird.of.name={name}\nthird.of.version={version}\nthird.of.author={author}\n"));
    }
    OnRadio::from_lines(&(text + more))
}

const DLNA_102: &str = "DlnaRenderer|DLNA Renderer|1.0.2|Example Author";
const DLNA_101: &str = "DlnaRenderer|DLNA Renderer|1.0.1|Example Author";
const CLOCK: &str = "WeatherClock|Weather Clock|0.9.1|Another Author";
const TIMER: &str = "KitchenTimer|Kitchen Timer|1.0.0|Another Author";

fn paths(list: &[&Package]) -> Vec<PathBuf> {
    list.iter().map(|p| p.path.clone()).collect()
}

/// The lines as the picture has them: "x" marked, "-" grey, the name, the author, the note.
fn drawn(lines: &[MarkLine]) -> Vec<String> {
    lines.iter().map(|l| format!("{} {} {}|{}|{}", if l.marked { "x" } else if l.selectable { "o" } else { "-" }, l.name, l.version, l.author, l.note)).collect()
}

#[test]
fn what_the_card_says_of_the_radio() {
    let none = found(vec![]);
    // picture A 1, the main picture, A 2 and A 3
    assert_eq!(card_text(&radio(&[], ""), &none), "Not installed.");
    assert_eq!(card_text(&radio(&[DLNA_102], ""), &none), "DLNA Renderer 1.0.2 is installed.");
    assert_eq!(card_text(&radio(&[DLNA_101, CLOCK], ""), &found(vec![dlna("1.0.2")])), "DLNA Renderer, Weather Clock. Update available.");
    let four = [DLNA_101, CLOCK, "SleepSounds|Sleep Sounds|2.0.0|Third Author", "NightLight|Night Light|1.1.0|Another Author"];
    assert_eq!(card_text(&radio(&four, ""), &found(vec![dlna("1.0.2")])), "DLNA Renderer, Night Light, Sleep Sounds, Weather Clock. Update available.");
    assert_eq!(card_text(&radio(&[DLNA_101], ""), &found(vec![dlna("1.0.2")])), "DLNA Renderer 1.0.1 is installed. Update available.");
    // no update: the same version, another author's, one that cannot go on this radio
    assert_eq!(card_text(&radio(&[DLNA_102], ""), &found(vec![dlna("1.0.2"), dlna("1.0.1")])), "DLNA Renderer 1.0.2 is installed.");
    let mut other = dlna("2.0.0");
    other.author = "Another Author".into();
    let mut newer_toolkit = dlna("3.0.0");
    newer_toolkit.verdict = Verdict::NeedsToolkit("1.1.90".into());
    assert_eq!(card_text(&radio(&[DLNA_102], ""), &found(vec![other, newer_toolkit])), "DLNA Renderer 1.0.2 is installed.");
    // WORDS.md: after an install that was cut off
    let left = "third.left=.ExampleApp.new\nthird.of.name=Example App\nthird.of.version=1.0.0\nthird.of.author=Example Author\n";
    assert_eq!(card_text(&radio(&[DLNA_102], left), &none), "The install of Example App 1.0.0 was interrupted. Install it again.");
    // a radio that did not answer the question
    assert_eq!(card_text(&OnRadio::default(), &none), "The packages on this radio could not be read. Search again.");
    // in place, and the radio has not restarted since; a folder that is no longer there says nothing
    let waits = "third.waits=DlnaRenderer DlnaRenderer\n";
    assert_eq!(card_text(&radio(&[DLNA_102], waits), &none), "DLNA Renderer 1.0.2 is installed but not running. Restart the radio.");
    assert_eq!(card_text(&radio(&[CLOCK, DLNA_101], waits), &found(vec![dlna("1.0.2")])), "DLNA Renderer 1.0.1 is installed but not running. Restart the radio. Update available.");
    assert_eq!(card_text(&radio(&[CLOCK], waits), &none), "Weather Clock 0.9.1 is installed.");
}

#[test]
fn the_list_of_packages() {
    // picture B 1: check marks, a version of one app only once, what is installed is said
    let others = found(vec![dlna("1.0.1"), dlna("1.0.2"), pack("KitchenTimer", "Kitchen Timer", "1.0.0", "Another Author"), pack("NightLight", "Night Light", "1.1.0", "Another Author"), pack("SleepSounds", "Sleep Sounds", "2.0.0", "Third Author")]);
    let r = radio(&[TIMER], "");
    let mut marked = Vec::new();
    for i in [1, 3, 4, 0] {
        marked = mark(&others, &marked, i);
    }
    assert_eq!(drawn(&select_lines(&r, &others, &marked)), ["x DLNA Renderer 1.0.2|Example Author|newest", "o DLNA Renderer 1.0.1|Example Author|", "o Kitchen Timer 1.0.0|Another Author|installed", "x Night Light 1.1.0|Another Author|newest", "x Sleep Sounds 2.0.0|Third Author|newest"]);
    // a second click takes a mark away
    assert_eq!(mark(&others, &marked, 3).len(), 2);
    assert_eq!(picks(&others, &marked).iter().map(|p| p.title()).collect::<Vec<_>>(), ["DLNA Renderer 1.0.2", "Night Light 1.1.0", "Sleep Sounds 2.0.0"]);

    // picture A 5: a newer package for a newer Toolkit does not take "newest" from the one below it
    let mut late = pack("WeatherClock", "Weather Clock", "1.0.0", "Another Author");
    late.verdict = Verdict::NeedsToolkit("1.1.80".into());
    let others = found(vec![dlna("1.0.2"), dlna("1.0.1"), late, pack("WeatherClock", "Weather Clock", "0.9.1", "Another Author")]);
    assert_eq!(drawn(&select_lines(&radio(&[], ""), &others, &paths(&[&dlna("1.0.2")]))), ["x DLNA Renderer 1.0.2|Example Author|newest", "o DLNA Renderer 1.0.1|Example Author|", "- Weather Clock 1.0.0|Another Author|needs Toolkit 1.1.80 or newer", "o Weather Clock 0.9.1|Another Author|newest"]);
}

#[test]
fn packages_that_cannot_be_marked() {
    // picture A 6: a radio without the Apps package
    let mut kernel = pack("SleepSounds", "Sleep Sounds", "2.0.0", "Third Author");
    kernel.verdict = Verdict::Kernel;
    let others = found(vec![dlna("1.0.2"), pack("AirPlay", "Weather Clock", "0.9.1", "Another Author"), kernel]);
    let bare = OnRadio::from_lines("third.on=no\nthird.names=Clock\n");
    assert_eq!(drawn(&select_lines(&bare, &others, &[])), ["- DLNA Renderer 1.0.2|Example Author|requires the Apps package", "- Sleep Sounds 2.0.0|Third Author|contains a kernel", "- Weather Clock 0.9.1|Another Author|replaces files of the Apps package"]);
    // the cases of WORDS.md
    let one = |r: &OnRadio, p: &Package| select_lines(r, &found(vec![p.clone()]), &[])[0].note.clone();
    let mut bad = pack("", "app.zip", "", "");
    bad.verdict = Verdict::NotValid;
    assert_eq!(one(&radio(&[], ""), &bad), "not valid");
    assert_eq!(one(&radio(&[], "third.apps=Standalone Radio Apps 1.0.17 for x\n"), &dlna("1.0.2")), "requires Apps 1.0.21 or newer");
    assert_eq!(one(&radio(&[], ""), &pack("Clock", "My Clock", "1.0.0", "A")), "name already in use");
    assert_eq!(one(&radio(&[], "third.free=150\n"), &dlna("1.0.2")), "not enough space");
    assert_eq!(one(&radio(&[], "third.tree=no\n"), &dlna("1.0.2")), "restart the radio first");
}

/// The room is that of all the marked ones together: what does not fit beside them turns grey, and comes back with them gone.
#[test]
fn the_room_of_the_marked_ones() {
    let others = found(vec![dlna("1.0.2"), dlna("1.0.1"), pack("NightLight", "Night Light", "1.1.0", "A"), pack("SleepSounds", "Sleep Sounds", "2.0.0", "B")]);
    // each takes 100 KB, and 100 more to spare for an update of the Apps package: two fit
    let r = radio(&[], "third.free=26400\n");
    let notes = |marked: &[PathBuf]| select_lines(&r, &others, marked).iter().map(|l| (l.note.clone(), l.marked)).collect::<Vec<_>>();
    let marked = paths(&[&others.packages[0], &others.packages[2]]);
    // the other version of a marked app takes its place, so it still fits
    assert_eq!(notes(&marked), [("newest".to_string(), true), (String::new(), false), ("newest".to_string(), true), ("not enough space".to_string(), false)]);
    assert_eq!(notes(&marked[..1])[3].0, "newest");
}

#[test]
fn the_question_after_select() {
    let ask = |p: &[Package], r: &OnRadio, others: Vec<Package>| {
        let (a, b, c) = question(p, r, &found(others));
        [a, b, c]
    };
    let all = vec![dlna("1.0.2"), dlna("1.0.1"), dlna("1.0.0")];
    // pictures A 7 and A 8
    assert_eq!(ask(&[dlna("1.0.2")], &radio(&[], ""), all.clone()), ["Install DLNA Renderer 1.0.2?", "By Example Author. The radio will restart.", "Install 1.0.2"]);
    assert_eq!(ask(&[dlna("1.0.2")], &radio(&[DLNA_101], ""), all.clone()), ["Update DLNA Renderer to 1.0.2?", "By Example Author. The radio will restart.", "Update"]);
    // the same version and an older one, as the other cards name them
    assert_eq!(ask(&[dlna("1.0.1")], &radio(&[DLNA_101], ""), all.clone())[2], "Install 1.0.1");
    assert_eq!(ask(&[dlna("1.0.0")], &radio(&[DLNA_101], ""), all)[0], "Install DLNA Renderer 1.0.0?");
    // picture B 3
    let three = [dlna("1.0.2"), pack("NightLight", "Night Light", "1.1.0", "A"), pack("SleepSounds", "Sleep Sounds", "2.0.0", "B")];
    assert_eq!(ask(&three, &radio(&[], ""), three.to_vec()), ["Install 3 packages?", "DLNA Renderer 1.0.2, Night Light 1.1.0, Sleep Sounds 2.0.0. The radio will restart.", "Install"]);
    // an author whose name ends with a dot
    assert_eq!(ask(&[pack("Aaa", "A", "1.0.0", "J. D.")], &radio(&[], ""), vec![])[1], "By J. D. The radio will restart.");
}

#[test]
fn what_a_finished_install_says() {
    let three = [dlna("1.0.2"), pack("NightLight", "Night Light", "1.1.0", "Another Author"), pack("SleepSounds", "Sleep Sounds", "2.0.0", "Third Author")];
    let (night, sleep) = ("NightLight|Night Light|1.1.0|Another Author", "SleepSounds|Sleep Sounds|2.0.0|Third Author");
    let done = |ok: &[&str], bad: &[&str]| Done { installed: ok.iter().map(|f| f.to_string()).collect(), failed: bad.iter().map(|f| (f.to_string(), "x".to_string())).collect() };
    let said = |picks: &[Package], d: Done, r: OnRadio| {
        let (tone, text, good) = install_result(picks, &d, &r);
        (tone, text, good.len())
    };
    // picture A 10, B 5, B 6
    assert_eq!(said(&three[..1], done(&["DlnaRenderer"], &[]), radio(&[DLNA_102], "")), (Tone::Good, "Installed DLNA Renderer 1.0.2.".to_string(), 1));
    assert_eq!(said(&three, done(&["DlnaRenderer", "NightLight", "SleepSounds"], &[]), radio(&[DLNA_102, night, sleep], "")), (Tone::Good, "Installed DLNA Renderer, Night Light, Sleep Sounds.".to_string(), 3));
    assert_eq!(said(&three, done(&["DlnaRenderer", "SleepSounds"], &["NightLight"]), radio(&[DLNA_102, sleep], "")), (Tone::Partly, "Installed DLNA Renderer, Sleep Sounds. Night Light was not installed.".to_string(), 2));
    // none; and two of three
    assert_eq!(said(&three[1..2], done(&[], &["NightLight"]), radio(&[], "")), (Tone::Bad, "Night Light was not installed.".to_string(), 0));
    assert_eq!(said(&three, done(&["DlnaRenderer"], &["NightLight", "SleepSounds"]), radio(&[DLNA_102], "")), (Tone::Partly, "Installed DLNA Renderer. Night Light, Sleep Sounds were not installed.".to_string(), 1));
    // what is said is what the radio has: an app that was put in place and is not there afterward is not called installed
    assert_eq!(said(&three[..1], done(&["DlnaRenderer"], &[]), radio(&[DLNA_101], "")).0, Tone::Bad);
    // the version before is still there after a failed update: not a success either
    assert_eq!(said(&three[..1], done(&[], &["DlnaRenderer"]), radio(&[DLNA_102], "")).0, Tone::Bad);
}

#[test]
fn remove_and_what_it_says() {
    let r = radio(&[DLNA_102, TIMER, "NightLight|Night Light|1.1.0|Another Author"], "");
    let apps = r.removable();
    // picture B 7, A 11, B 8, A 13
    assert_eq!(drawn(&remove_lines(&apps, &["DlnaRenderer".to_string(), "NightLight".to_string()])), ["x DLNA Renderer 1.0.2|Example Author|", "o Kitchen Timer 1.0.0|Another Author|", "x Night Light 1.1.0|Another Author|"]);
    assert_eq!(remove_question(&apps[..1]), ("Remove DLNA Renderer?".to_string(), "The radio will restart.".to_string()));
    let two = [apps[0].clone(), apps[2].clone()];
    assert_eq!(remove_result(&two, 3, &radio(&[TIMER], "")).as_deref(), Some("DLNA Renderer, Night Light removed."));
    assert_eq!(remove_result(&apps[..1], 2, &radio(&[TIMER], "")).as_deref(), Some("DLNA Renderer removed."));
    assert_eq!(remove_result(&apps[..1], 1, &radio(&[], "")).as_deref(), Some("Removed."));
    // something is still there, or the radio did not say: no success is claimed
    assert_eq!(remove_result(&two, 3, &radio(&[DLNA_102, TIMER], "")), None);
    assert_eq!(remove_result(&two, 3, &radio(&[TIMER], "third.left=.NightLight.gone\nthird.of.version=1.1.0\n")), None);
    assert_eq!(remove_result(&two, 3, &OnRadio::default()), None);
}

#[test]
fn the_card_at_work_and_its_question_hold_the_others() {
    assert!(OthersWork::Backup.at_work() && running("x", 0.1).at_work() && !OthersWork::Idle.at_work());
    assert!(OthersWork::Ask { picks: vec![], backup: None }.asks() && !OthersWork::Backup.asks());
    let slots = RadioSlots::fresh();
    *slots.others.lock().unwrap() = running("Installing DLNA Renderer 1.0.2.", 0.4);
    assert_eq!(slots.running(), Some(("Working on apps", 0.4)));
    // while its backup runs, the radio is at a backup
    *slots.others.lock().unwrap() = OthersWork::Backup;
    *slots.backup.lock().unwrap() = BackupWork::Running { text: String::new(), part: 0.2, restore: false };
    assert_eq!(slots.running(), Some(("Backing up", 0.2)));
}

/// A name too long for its line loses its end, never the version.
#[test]
fn a_long_name_keeps_its_version() {
    let line = MarkLine { name: "WWWWWWWWWWWWWWWWWWWWWWWW".into(), version: "1000.1000.1000".into(), ..Default::default() };
    let seen = std::cell::RefCell::new(Vec::new());
    egui::__run_test_ui(|ui| {
        let laid = [1000.0, 230.0].map(|room| (name_in(ui, &line.name, &line.version, room, 13.5, INK), room));
        *seen.borrow_mut() = laid.iter().map(|(g, room)| (g.text().to_string(), g.size().x <= *room)).collect();
    });
    let seen = seen.borrow();
    assert_eq!(seen[0], ("WWWWWWWWWWWWWWWWWWWWWWWW 1000.1000.1000".to_string(), true));
    let (text, fits) = &seen[1];
    assert!(*fits && text.starts_with("WW") && text.ends_with("\u{2026} 1000.1000.1000"), "{text}");
}
