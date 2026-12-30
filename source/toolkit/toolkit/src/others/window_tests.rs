// others/window_tests.rs - tests of what the window draws and of what its buttons start, without a window: the cards and lists are drawn into a context, and their buttons are read and pressed by name, as a screen reader does it
use super::*;
use egui::accesskit::{Action, ActionRequest, Node, NodeId, Role, TreeId};
use radiolink::third_party::Verdict;

/// A data folder of the tests' own, beside the test program, so that the user's is neither read nor written; empty at each
/// run.
pub(crate) fn own_data_folder() -> PathBuf {
    static MADE: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    MADE.get_or_init(|| {
        let dir = std::env::current_exe().unwrap().with_file_name("window_tests_data");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("Packages")).unwrap();
        std::env::set_var("UESR_DATA_DIR", &dir);
        dir
    })
    .clone()
}

/// Held by a test that draws the whole window, which keeps the PC awake or lets it sleep, and by the test of that.
pub(crate) static WHOLE_WINDOW: Mutex<()> = Mutex::new(());

/// What was drawn, without a window.
struct Drawn {
    ctx: egui::Context,
    size: egui::Vec2,
    time: f64,
    nodes: Vec<(NodeId, Node)>,
    shapes: Vec<egui::epaint::ClippedShape>,
}

impl Drawn {
    fn new(size: [f32; 2]) -> Drawn {
        own_data_folder();
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        Drawn { ctx, size: size.into(), time: 0.0, nodes: Vec::new(), shapes: Vec::new() }
    }

    fn draw(&mut self, events: Vec<egui::Event>, mut add: impl FnMut(&mut egui::Ui)) {
        // a window that opens fades in
        self.time += 0.1;
        let input = egui::RawInput { time: Some(self.time), screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, self.size)), events, focused: true, ..Default::default() };
        let mut out = self.ctx.run_ui(input, |ui| add(ui));
        out.textures_delta.clear();
        self.nodes = out.platform_output.accesskit_update.take().map(|u| u.nodes).unwrap_or_default();
        self.shapes = std::mem::take(&mut out.shapes);
    }

    /// The names of the buttons that can be pressed, in the order they are drawn.
    fn buttons(&self) -> Vec<String> {
        self.nodes.iter().filter(|(_, n)| n.role() == Role::Button && !n.is_disabled()).filter_map(|(_, n)| n.label().map(str::to_string)).collect()
    }

    fn node(&self, name: &str) -> &(NodeId, Node) {
        self.nodes.iter().find(|(_, n)| n.label().or(n.value()) == Some(name)).unwrap_or_else(|| panic!("not there: {name}"))
    }

    /// Where it stands: its top and its bottom.
    fn place(&self, name: &str) -> (f32, f32) {
        let r = self.node(name).1.bounds().unwrap();
        (r.y0 as f32, r.y1 as f32)
    }

    fn press(&self, name: &str) -> Vec<egui::Event> {
        vec![egui::Event::AccessKitActionRequest(ActionRequest { action: Action::Click, target_tree: TreeId::ROOT, target_node: self.node(name).0, data: None })]
    }

    /// The rows of the text drawn that has these words.
    fn rows(&self, words: &str) -> Vec<String> {
        let text = |s: &egui::Shape| match s {
            egui::Shape::Text(t) if t.galley.text().contains(words) => Some(t.galley.rows.iter().map(|r| r.text()).collect::<Vec<_>>()),
            _ => None,
        };
        self.shapes.iter().find_map(|s| text(&s.shape)).unwrap_or_else(|| panic!("not there: {words}"))
    }
}

fn key(key: egui::Key) -> Vec<egui::Event> {
    vec![egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: Default::default() }]
}

const HERE: Ipv4Addr = Ipv4Addr::new(127, 78, 9, 9);

fn a_radio(last: u8, id: &Identity) -> Row {
    Row { radio: Radio { address: Ipv4Addr::new(127, 78, 9, last), hardware: [0, 4, 32, 1, 2, last], answered_discovery: false, remote_login: false, ssh_banner: String::new() }, known: Known::Read(Box::new(id.clone())), password: String::new(), reads: 0 }
}

fn with_apps() -> Identity {
    let third_party = OnRadio::from_lines("third.on=yes\nthird.apps=Standalone Radio Apps 1.0.21 for x\nthird.tree=yes\nthird.free=40000\nthird.app=NightLight yes 100\nthird.of.name=Night Light\nthird.of.version=1.1.0\nthird.of.author=A\n");
    Identity { name: "Radio-1".into(), hardware_address: "00:04:20:01:02:09".into(), third_party, ..Identity::default() }
}

fn pack(name: &str, version: &str) -> Package {
    let folder = name.replace(' ', "");
    Package { path: own_data_folder().join(format!("{folder}_{version}.zip")), folder, name: name.into(), version: version.into(), author: "A".into(), kb: 100, verdict: Verdict::Good }
}

fn the_toolkit(ctx: &egui::Context) -> Toolkit {
    let mut t = Toolkit::with(ctx);
    (t.selected, t.current) = (Some(HERE), Some(HERE));
    t
}

fn backing_up() -> BackupWork {
    BackupWork::Running { text: "Reading.".into(), part: 0.2, restore: false }
}

fn at_work() -> Work {
    Work::Running { text: "Installing.".into(), part: 0.4, since: Instant::now() }
}

/// Everything that holds the cards back, one at a time: a backup, the "Restart radio" button, the firmware, another card.
fn other_work(t: &Toolkit, which: usize, on: bool) {
    match which {
        0 => *t.backup.lock().unwrap() = if on { backing_up() } else { BackupWork::Idle },
        1 => {
            t.restarts.lock().unwrap().remove(&HERE);
            if on {
                t.restarts.lock().unwrap().insert(HERE, None);
            }
        }
        2 => *t.fw_send.lock().unwrap() = if on { FwSend::Installing("Starting".into(), 0.0) } else { FwSend::Idle },
        3 => *t.kernel.lock().unwrap() = if on { at_work() } else { Work::Idle },
        _ => *t.others.lock().unwrap() = if on { running("Installing.", 0.4) } else { OthersWork::Idle },
    }
}

#[test]
fn an_open_question_of_the_card_starts_nothing_while_other_work_runs() {
    let mut w = Drawn::new([1140.0, 840.0]);
    let (id, mut t) = (with_apps(), the_toolkit(&w.ctx));
    let (row, others) = (a_radio(9, &id), package::Others::default());
    let (picks, app) = (vec![pack("Sleep Sounds", "2.0.0")], id.third_party.installed[0].clone());
    for (question, words) in [(OthersWork::Ask { picks: picks.clone(), backup: Some(true) }, ["Install 2.0.0", "Not now"]), (OthersWork::ConfirmRemove(app.clone()), ["Keep it", "Yes, remove"])] {
        for which in 0..4 {
            *t.others.lock().unwrap() = question.clone();
            other_work(&t, which, true);
            w.draw(vec![], |ui| t.others_row(ui, &row, &id, &others, 1));
            assert_eq!(w.buttons(), Vec::<String>::new(), "other work {which}");
            // and what a button would start does not start
            t.start_others_install(&row, &id, picks.clone(), false);
            t.start_others_install(&row, &id, picks.clone(), true);
            t.start_others_remove(&row, &id, vec![app.clone()]);
            assert_eq!(*t.others.lock().unwrap(), question, "other work {which}");
            // the question is still there once the radio is free, and can be answered
            other_work(&t, which, false);
            w.draw(vec![], |ui| t.others_row(ui, &row, &id, &others, 1));
            let mut shown = w.buttons();
            shown.sort();
            assert_eq!(shown, words, "other work {which}");
        }
    }
    let events = w.press("Keep it");
    w.draw(events, |ui| t.others_row(ui, &row, &id, &others, 1));
    assert_eq!(*t.others.lock().unwrap(), OthersWork::Idle);
}

#[test]
fn an_open_question_of_the_older_cards_starts_nothing_while_other_work_runs() {
    let mut w = Drawn::new([1140.0, 840.0]);
    let (id, mut t) = (with_apps(), the_toolkit(&w.ctx));
    let row = a_radio(9, &id);
    let question = Question { ask: "Install it?".into(), text: "The radio will restart.".into(), argument: String::new(), no: "Not now" };
    let p = Pending { kind: Kind::Wifi, path: own_data_folder().join("none.zip"), command: String::new(), after: After::Restart, version: "2".into(), item: String::new(), record: "Wi-Fi update".into(), questions: vec![question] };
    let option = package::RemoveOption { argument: "--keep".into(), label: "Keep my apps".into(), text: "They stay.".into(), done: String::new() };
    let r = Removal { kind: Kind::Wifi, path: None, run: String::new(), kept: String::new(), ask: "Remove it?".into(), ask_text: "The radio will restart.".into(), option: Some(option), after: After::Restart, record: "Wi-Fi update".into() };
    for (question, words) in [(Work::Ask(p.clone()), ["Not now", "Yes, install"]), (Work::ConfirmRemove(r.clone(), true), ["Keep it", "Yes, remove"])] {
        for which in 0..5 {
            *t.work.lock().unwrap() = question.clone();
            other_work(&t, which, true);
            w.draw(vec![], |ui| t.package_row(ui, &row, &id, Kind::Wifi, &[], 1));
            assert_eq!(w.buttons(), Vec::<String>::new(), "other work {which}");
            t.start_install(&row, &id, p.clone());
            t.start_remove(&row, &id, r.clone(), true);
            assert!(!matches!(*t.work.lock().unwrap(), Work::Running { .. }), "other work {which}");
            other_work(&t, which, false);
            w.draw(vec![], |ui| t.package_row(ui, &row, &id, Kind::Wifi, &[], 1));
            let mut shown = w.buttons();
            shown.sort();
            assert_eq!(shown, words, "other work {which}");
        }
    }
}

/// The lines of a list, "App 01" and on.
fn lines(n: usize, marked: bool) -> Vec<MarkLine> {
    (1..=n).map(|i| MarkLine { name: format!("App {i:02}"), version: "1.0.0".into(), author: "A".into(), note: String::new(), selectable: true, marked }).collect()
}

/// Draws the list with `n` lines until it stands still: a window that changes its size takes a few passes.
fn list(w: &mut Drawn, n: usize, marked: bool) {
    for _ in 0..6 {
        w.draw(vec![], |ui| {
            mark_modal(ui.ctx(), TITLE, Below::Words(RESTART), &lines(n, marked), "Select");
        });
    }
}

#[test]
fn a_list_is_as_high_as_what_it_holds() {
    let mut w = Drawn::new([1140.0, 840.0]);
    // from the last line to the buttons under it
    let under = |w: &Drawn| w.place("Cancel").0 - w.place("App 02 1.0.0, A").1;
    list(&mut w, 2, false);
    let gap = under(&w);
    list(&mut w, 6, false);
    w.draw(vec![], |_| {});
    list(&mut w, 2, false);
    assert_eq!(under(&w), gap);

    // the lists of the other cards: a line has no name, the title and the button stand for them
    let mut w = Drawn::new([1140.0, 840.0]);
    let mut drawn = |n: usize| {
        let lines: Vec<Line> = (0..n).map(|i| Line { name: format!("Package {i}"), selectable: true, ..Default::default() }).collect();
        for _ in 0..6 {
            w.draw(vec![], |ui| {
                select_modal(ui.ctx(), "Kernel", Path::new("Packages"), &lines, Some(0));
            });
        }
        w.place("Cancel").0 - w.place("Kernel packages").0
    };
    let two = drawn(2);
    assert!(drawn(6) > two);
    assert_eq!(drawn(2), two);
}

#[test]
fn a_list_opens_at_its_top() {
    let mut w = Drawn::new([1140.0, 840.0]);
    list(&mut w, 40, false);
    list(&mut w, 40, false);
    let top = w.place("App 01 1.0.0, A").0;
    let at = egui::pos2(570.0, top + 100.0);
    for _ in 0..3 {
        let wheel = egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Line, delta: vec2(0.0, -10.0), phase: egui::TouchPhase::Move, modifiers: Default::default(), source: egui::MouseWheelSource::Unknown };
        w.draw(vec![egui::Event::PointerMoved(at), wheel], |ui| {
            mark_modal(ui.ctx(), TITLE, Below::Words(RESTART), &lines(40, false), "Select");
        });
    }
    list(&mut w, 40, false);
    // what is scrolled away has no node any more, or stands above the list
    let first = |w: &Drawn| w.nodes.iter().find(|(_, n)| n.label() == Some("App 01 1.0.0, A")).and_then(|(_, n)| n.bounds()).map(|r| r.y0 as f32);
    assert!(first(&w).is_none_or(|y| y < top - 100.0), "the list was not scrolled");
    // closed, and opened again
    w.draw(vec![], |_| {});
    list(&mut w, 40, false);
    list(&mut w, 40, false);
    assert_eq!(first(&w), Some(top));
}

#[test]
fn the_list_shows_where_the_keyboard_is() {
    let mut w = Drawn::new([1140.0, 840.0]);
    list(&mut w, 40, false);
    let (top, cancel) = (w.place("App 01 1.0.0, A").0, w.place("Cancel").0);
    let edges = |w: &Drawn| w.shapes.iter().filter(|s| matches!(&s.shape, egui::Shape::Rect(r) if r.stroke == Stroke::new(2.0, ACC_INK))).map(|s| s.shape.visual_bounding_rect()).collect::<Vec<_>>();
    assert_eq!(edges(&w), []);
    for _ in 0..25 {
        w.draw(key(egui::Key::Tab), |ui| {
            mark_modal(ui.ctx(), TITLE, Below::Words(RESTART), &lines(40, false), "Select");
        });
    }
    // the list goes along in some passes, not in one
    for _ in 0..10 {
        list(&mut w, 40, false);
    }
    let seen = edges(&w);
    assert_eq!(seen.len(), 1);
    assert!(seen[0].top() > top - 3.0 && seen[0].bottom() < cancel, "the line with the keyboard is at {:?}", seen[0]);
}

#[test]
fn the_pale_button_has_a_white_word() {
    let mut w = Drawn::new([1140.0, 840.0]);
    list(&mut w, 2, false);
    assert!(w.node("Select").1.is_disabled());
    let word = w.shapes.iter().find_map(|s| match &s.shape {
        egui::Shape::Text(t) if t.galley.text() == "Select" => Some((t.opacity_factor, t.galley.rows[0].visuals.mesh.vertices.iter().map(|v| v.color).collect::<Vec<_>>())),
        _ => None,
    });
    let (factor, letters) = word.expect("the button's word");
    assert!(factor == 1.0 && !letters.is_empty() && letters.iter().all(|c| *c == Color32::WHITE), "{factor} {letters:?}");
    // the green of the picture under it
    let fills: Vec<Color32> = w.shapes.iter().filter_map(|s| if let egui::Shape::Rect(r) = &s.shape { Some(r.fill) } else { None }).collect();
    assert!(fills.contains(&Color32::from_rgb(147, 203, 185)) && !fills.contains(&ACC), "{fills:?}");
    list(&mut w, 2, true);
    assert!(!w.node("Select").1.is_disabled());
}

#[test]
fn a_question_breaks_its_line_between_two_names() {
    let mut w = Drawn::new([1140.0, 840.0]);
    let (id, mut t) = (with_apps(), the_toolkit(&w.ctx));
    let row = a_radio(9, &id);
    let picks = vec![pack("DLNA Renderer", "1.0.2"), pack("Night Light", "1.1.0"), pack("Sleep Sounds", "2.0.0")];
    *t.others.lock().unwrap() = OthersWork::Ask { picks, backup: Some(true) };
    // the words are those of the question, and no name is parted, wherever the line ends
    for width in [560.0, 600.0, 640.0, 700.0] {
        w.draw(vec![], |ui| {
            ui.set_max_width(width);
            t.others_row(ui, &row, &id, &package::Others::default(), 1);
        });
        let rows: Vec<String> = w.rows("Renderer").iter().map(|r| r.replace('\u{a0}', " ").trim().to_string()).collect();
        assert_eq!(rows.join(" "), "DLNA Renderer 1.0.2, Night Light 1.1.0, Sleep Sounds 2.0.0. The radio will restart.");
        let whole = |title: &str| rows.iter().any(|r| r.contains(title));
        assert!(rows.len() > 1 && whole("DLNA Renderer 1.0.2") && whole("Night Light 1.1.0") && whole("Sleep Sounds 2.0.0"), "{width}: {rows:?}");
    }
}

#[test]
fn after_a_stopped_or_failed_backup_the_question_is_there_again() {
    let picks = vec![pack("Night Light", "1.1.0"), pack("Sleep Sounds", "2.0.0")];
    let again = Some(OthersWork::Ask { picks: picks.clone(), backup: Some(true) });
    assert_eq!(after_backup(&Mutex::new(BackupWork::Idle), &picks), again);
    assert_eq!(after_backup(&Mutex::new(BackupWork::Done { good: false, text: "That did not work: x.".into() }), &picks), again);
    assert_eq!(after_backup(&Mutex::new(BackupWork::Done { good: true, text: String::new() }), &picks), None);
    // it waits for the end
    let backup = Arc::new(Mutex::new(backing_up()));
    let other = backup.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(300));
        *other.lock().unwrap() = BackupWork::Idle;
    });
    assert_eq!(after_backup(&backup, &picks), again);
}

#[test]
fn one_package_whose_file_is_gone() {
    let w = Drawn::new([1140.0, 840.0]);
    let (id, t) = (with_apps(), the_toolkit(&w.ctx));
    t.start_others_install(&a_radio(9, &id), &id, vec![pack("Lost Package", "1.0.0")], false);
    let begin = Instant::now();
    while t.others.lock().unwrap().at_work() && begin.elapsed() < Duration::from_secs(20) {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(*t.others.lock().unwrap(), OthersWork::Done { tone: Tone::Bad, text: "Lost Package was not installed.".into() });
    let noted = std::fs::read_to_string(own_data_folder().join("Toolkit errors.txt")).unwrap();
    assert!(noted.contains("Lost Package 1.0.0 was not installed on Radio-1: The file could not be read."), "{noted}");
}

/// The window as it opens on a screen with room for it, with three radios in the list: all six cards are there whole, with
/// nothing to scroll, however many lines a card's text has.
#[test]
fn six_cards_and_three_radios_fit_the_window_as_it_opens() {
    // a notebook's screen, 1920 x 1200 at 125 %: 912 units without the taskbar
    let _alone = WHOLE_WINDOW.lock().unwrap_or_else(|e| e.into_inner());
    let size = [START[0], START[1].min(912.0 - FRAME)];
    let mut w = Drawn::new(size);
    let mut t = the_toolkit(&w.ctx);
    let mut id = with_apps();
    for (kind, version) in [(Kind::Wifi, "2.2.1.385_hf"), (Kind::Apps, "1.0.21")] {
        id.states.insert(kind, package::parse_state(&format!("fits=yes\ninstalled={version}\n")));
    }
    t.folder.lock().unwrap().firmware_listed = true;
    t.shared.lock().unwrap().rows = [9, 10, 11].map(|n| a_radio(n, &id)).to_vec();
    let mut frame = eframe::Frame::_new_kittest();
    for _ in 0..3 {
        w.draw(vec![], |ui| eframe::App::ui(&mut t, ui, &mut frame));
    }
    let buttons: Vec<f32> = w.nodes.iter().filter(|(_, n)| n.label() == Some("Select package")).map(|(_, n)| n.bounds().unwrap().y1 as f32).collect();
    assert_eq!(buttons.len(), 5);
    // the last card's lower edge, and the margin of the page under it, above the bottom line
    let cards: Vec<egui::Rect> = w.shapes.iter().filter_map(|s| if let egui::Shape::Rect(r) = &s.shape { Some(r.rect) } else { None }).filter(|r| r.width() > 500.0 && r.width() < 700.0 && r.height() > 60.0).collect();
    assert_eq!(cards.len(), 6, "{cards:?}");
    let high = cards[0].height();
    assert!(cards.iter().all(|c| (c.height() - high).abs() < 0.5), "{cards:?}");
    assert!(cards[5].bottom() + 14.0 <= size[1] - 30.0, "the last card ends at {} of {}", cards[5].bottom(), size[1]);
    // each gap between two cards is as wide as the one beside them
    let gaps: Vec<f32> = cards.windows(2).map(|c| c[1].top() - c[0].bottom()).collect();
    assert!(gaps.iter().all(|g| (g - CARD_GAP).abs() < 1.1), "{gaps:?}");
    // the words of a card stand in its middle, a title with one line of text as well
    let middle = (w.place(TITLE).0 + w.place("Night Light 1.1.0 is installed.").1) / 2.0;
    assert!((middle - cards[5].center().y).abs() < 1.5, "{middle} {:?}", cards[5]);
    // and each number stands beside the middle of its card
    let numbers: Vec<f32> = w.shapes.iter().filter_map(|s| if let egui::Shape::Circle(c) = &s.shape { Some(c) } else { None }).filter(|c| c.radius == STEP_RADIUS).map(|c| c.center.y).collect();
    assert!(numbers.len() == 6 && numbers.iter().zip(&cards).all(|(n, c)| (n - c.center().y).abs() < 1.0), "{numbers:?} {cards:?}");
}

/// The same window while cards say the most they ever do: a backup with its four lines and its bar, a firmware whose radio
/// is lost, each alone and both together, with every radio of the list at work. Nothing is scrolled then either.
#[test]
fn the_longest_messages_fit_the_window_as_it_opens() {
    let _alone = WHOLE_WINDOW.lock().unwrap_or_else(|e| e.into_inner());
    let size = [START[0], START[1].min(912.0 - FRAME)];
    let mut id = with_apps();
    for (kind, version) in [(Kind::Wifi, "2.2.1.385_hf"), (Kind::Apps, "1.0.21")] {
        id.states.insert(kind, package::parse_state(&format!("fits=yes\ninstalled={version}\n")));
    }
    for (backup, firmware) in [(true, false), (false, true), (true, true)] {
        let mut w = Drawn::new(size);
        let mut t = the_toolkit(&w.ctx);
        t.folder.lock().unwrap().firmware_listed = true;
        t.shared.lock().unwrap().rows = [9, 10, 11].map(|n| a_radio(n, &id)).to_vec();
        if backup {
            let text = "Verifying vol_7_kernel_prev.bin (file 12 of 12)\nreceived 279.2 MB of max. 279.2 MB\naverage transfer speed 393.1 kB/s\nelapsed: 12m 32s  remaining: 22m 49s".to_string();
            *t.backup.lock().unwrap() = BackupWork::Running { text, part: 0.4, restore: false };
        }
        if firmware {
            *t.offer.lock().unwrap() = Some(Offering { way: Offered::Copied(Copied::Lost), key: Instant::now(), radio: HERE, name: firmware_name("9.0.2 r17164"), stage: None, result: None });
        }
        let mut frame = eframe::Frame::_new_kittest();
        for _ in 0..3 {
            w.draw(vec![], |ui| eframe::App::ui(&mut t, ui, &mut frame));
        }
        let cards: Vec<egui::Rect> = w.shapes.iter().filter_map(|s| if let egui::Shape::Rect(r) = &s.shape { Some(r.rect) } else { None }).filter(|r| r.width() > 500.0 && r.width() < 700.0 && r.height() > 60.0).collect();
        assert_eq!(cards.len(), 6, "{backup} {firmware} {cards:?}");
        assert!(!backup || cards[0].height() > cards[4].height() + 20.0, "the backup's lines are not there: {cards:?}");
        assert!(cards[5].bottom() + 8.0 <= size[1] - 30.0, "{backup} {firmware}: the last card ends at {} of {}", cards[5].bottom(), size[1]);
    }
    keep_awake(false);
}
