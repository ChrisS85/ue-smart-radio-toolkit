// others.rs - the sixth card, "3rd party packages": the packages of other makers in the packages folder, several of them in one go with one restart, and their Remove. What is read, judged and done on a radio is in radiolink's third_party.
use super::*;
use radiolink::third_party::{fits, refusal, same_folder, Done, Installed, OnRadio, Package, Refusal};

pub(super) const TITLE: &str = "3rd party packages";
/// As the lists of the other cards name their kind: "No 3rd party packages are available."
pub(super) const KIND: &str = "3rd party";
const RESTART: &str = "The radio will restart.";

/// How a finished action is said: all of it done, a part of it, nothing.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Tone {
    Good,
    Partly,
    Bad,
}

/// What is happening in the card.
#[derive(Clone, PartialEq, Debug)]
pub(super) enum OthersWork {
    Idle,
    /// Packages were selected: the question. `backup` is its check mark, for a radio that has no backup.
    Ask { picks: Vec<Package>, backup: Option<bool> },
    /// Remove was pressed, and there is one app.
    ConfirmRemove(Installed),
    /// The backup before the install runs, in its own card.
    Backup,
    Running { text: String, part: f32, since: Instant },
    Done { tone: Tone, text: String },
}

impl OthersWork {
    pub(super) fn at_work(&self) -> bool {
        matches!(self, OthersWork::Backup | OthersWork::Running { .. })
    }

    pub(super) fn asks(&self) -> bool {
        matches!(self, OthersWork::Ask { .. } | OthersWork::ConfirmRemove(_))
    }
}

/// The open list: what is marked in it.
#[derive(Clone, PartialEq, Debug)]
pub(super) enum OthersList {
    /// "Select package", by the packages' files, of the folder's `listing`.
    Select { listing: u64, marked: Vec<PathBuf> },
    /// "Remove which packages?", by the app folders.
    Remove { marked: Vec<String> },
}

/// One line of a list with check marks.
#[derive(Clone, PartialEq, Debug, Default)]
pub(super) struct MarkLine {
    pub(super) name: String,
    pub(super) version: String,
    pub(super) author: String,
    /// At the right: "newest", "installed", or why it cannot be marked.
    pub(super) note: String,
    pub(super) selectable: bool,
    pub(super) marked: bool,
}

// ---- what the card and its lists say --------------------------------------------------------------------------------
// Plain functions, so that each case of the pictures is tested without a window.

/// Whether this very version of this author's app is on the radio, whole.
fn is_installed(p: &Package, radio: &OnRadio) -> bool {
    radio.app(&p.folder).is_some_and(|a| a.whole && a.version == p.version && a.author == p.author && a.folder == p.folder)
}

/// The newest package of an app that can go on this radio.
fn is_newest(p: &Package, radio: &OnRadio, others: &package::Others) -> bool {
    let first = others.packages.iter().find(|q| same_folder(&q.folder, &p.folder) && refusal(q, radio, &others.apps_names).is_none());
    first.is_some_and(|q| q.path == p.path)
}

/// The lines of the "Select package" list. What does not fit beside the marked ones cannot be marked.
pub(super) fn select_lines(radio: &OnRadio, others: &package::Others, marked: &[PathBuf]) -> Vec<MarkLine> {
    let line = |p: &Package| {
        let marks = others.packages.iter().filter(|q| marked.contains(&q.path) && !same_folder(&q.folder, &p.folder));
        let is_marked = marked.contains(&p.path);
        let why = refusal(p, radio, &others.apps_names).or_else(|| (!is_marked && !fits(&marks.chain([p]).collect::<Vec<_>>(), radio)).then_some(Refusal::NoRoom));
        let note = match &why {
            Some(why) => why.to_string(),
            None if is_installed(p, radio) => "installed".to_string(),
            None if is_newest(p, radio, others) => "newest".to_string(),
            None => String::new(),
        };
        MarkLine { name: p.name.clone(), version: p.version.clone(), author: p.author.clone(), note, selectable: why.is_none(), marked: is_marked }
    };
    others.packages.iter().map(line).collect()
}

/// The marks after a click on package `i`: of one app only one version can be marked.
pub(super) fn mark(others: &package::Others, marked: &[PathBuf], i: usize) -> Vec<PathBuf> {
    let Some(p) = others.packages.get(i) else { return marked.to_vec() };
    let mut out: Vec<PathBuf> = marked.iter().filter(|m| !others.packages.iter().any(|q| q.path == **m && same_folder(&q.folder, &p.folder))).cloned().collect();
    if !marked.contains(&p.path) {
        out.push(p.path.clone());
    }
    out
}

/// The marked packages, in the order of the list.
fn picks(others: &package::Others, marked: &[PathBuf]) -> Vec<Package> {
    others.packages.iter().filter(|p| marked.contains(&p.path)).cloned().collect()
}

pub(super) fn remove_lines(apps: &[Installed], marked: &[String]) -> Vec<MarkLine> {
    apps.iter().map(|a| MarkLine { name: a.name.clone(), version: a.version.clone(), author: a.author.clone(), note: String::new(), selectable: true, marked: marked.contains(&a.folder) }).collect()
}

fn update_available(radio: &OnRadio, others: &package::Others) -> bool {
    others.packages.iter().any(|p| refusal(p, radio, &others.apps_names).is_none() && radio.app(&p.folder).is_some_and(|a| package::newer(&p.version, &a.version)))
}

fn names<'a>(list: impl Iterator<Item = &'a String>) -> String {
    list.map(|n| n.as_str()).collect::<Vec<_>>().join(", ")
}

/// The card's sentence.
pub(super) fn card_text(radio: &OnRadio, others: &package::Others) -> String {
    if !radio.read {
        return "The packages on this radio could not be read. Search again.".to_string();
    }
    if let Some(a) = radio.interrupted() {
        return format!("The install of {} was interrupted. Install it again.", a.title());
    }
    let mut text = match radio.installed.as_slice() {
        [] => return "Not installed.".to_string(),
        _ if radio.waiting().is_some() => format!("{} is installed but not running. Restart the radio.", radio.waiting().map(|a| a.title()).unwrap_or_default()),
        [one] => format!("{} is installed.", one.title()),
        more => format!("{}.", names(more.iter().map(|a| &a.name))),
    };
    if update_available(radio, others) {
        text.push_str(" Update available.");
    }
    text
}

/// The packages by name and version; `space` stands between the words of one.
fn titles(picks: &[Package], space: &str) -> String {
    picks.iter().map(|p| p.title().replace(' ', space)).collect::<Vec<_>>().join(", ")
}

/// The question after "Select": its title, its text, the word of its button. "Update" as in the other cards: the newest
/// package, newer than what the radio has.
pub(super) fn question(picks: &[Package], radio: &OnRadio, others: &package::Others) -> (String, String, String) {
    match picks {
        [p] => {
            let text = format!("By {}. {RESTART}", p.author.trim_end_matches('.'));
            if is_newest(p, radio, others) && radio.app(&p.folder).is_some_and(|a| package::newer(&p.version, &a.version)) {
                (format!("Update {} to {}?", p.name, p.version), text, "Update".to_string())
            } else {
                (format!("Install {}?", p.title()), text, format!("Install {}", p.version))
            }
        }
        more => (format!("Install {} packages?", more.len()), format!("{}. {RESTART}", titles(more, " ")), "Install".to_string()),
    }
}

/// The question before a Remove: its title and its text.
pub(super) fn remove_question(apps: &[Installed]) -> (String, String) {
    (format!("Remove {}?", names(apps.iter().map(|a| &a.name))), RESTART.to_string())
}

/// What a finished install says, and which of the packages are on the radio as it was read afterward.
fn install_result(picks: &[Package], done: &Done, now: &OnRadio) -> (Tone, String, Vec<Package>) {
    let there = |p: &&Package| done.installed.contains(&p.folder) && is_installed(p, now);
    let good: Vec<Package> = picks.iter().filter(there).cloned().collect();
    let bad: Vec<&Package> = picks.iter().filter(|p| !good.contains(p)).collect();
    let installed = match (good.as_slice(), picks.len()) {
        ([], _) => String::new(),
        ([p], 1) => format!("Installed {}.", p.title()),
        (more, _) => format!("Installed {}.", names(more.iter().map(|p| &p.name))),
    };
    let not = match bad.as_slice() {
        [] => String::new(),
        [p] => format!("{} was not installed.", p.name),
        more => format!("{} were not installed.", names(more.iter().map(|p| &p.name))),
    };
    let tone = if bad.is_empty() { Tone::Good } else if good.is_empty() { Tone::Bad } else { Tone::Partly };
    (tone, format!("{installed} {not}").trim().to_string(), good)
}

/// What a finished Remove says; none when something of an app is still there (the card says what). `before`: how many there
/// were.
fn remove_result(apps: &[Installed], before: usize, now: &OnRadio) -> Option<String> {
    let still = now.removable();
    if !now.read || apps.iter().any(|a| still.iter().any(|s| s.folder == a.folder)) {
        return None;
    }
    Some(if before == 1 { "Removed.".to_string() } else { format!("{} removed.", names(apps.iter().map(|a| &a.name))) })
}

// ---- the lists --------------------------------------------------------------------------------------------------------

/// What stands under a list's title: the folder's path, which opens it, or a sentence.
pub(super) enum Below<'a> {
    Folder(&'a Path),
    Words(&'a str),
}

pub(super) enum Marking {
    Open,
    /// The line that was clicked.
    Clicked(usize),
    Closed,
    Go,
}

/// A name and what stands behind it (its version) in `room`: a name that is too long is shortened, the rest never.
fn name_in(ui: &egui::Ui, name: &str, rest: &str, room: f32, size: f32, ink: Color32) -> Arc<egui::Galley> {
    let lay = |text: String| ui.painter().layout_no_wrap(text.trim_end().to_string(), FontId::proportional(size), ink);
    let whole = lay(format!("{name} {rest}"));
    if whole.size().x <= room {
        return whole;
    }
    let letters: Vec<char> = name.chars().collect();
    (0..letters.len()).rev().map(|n| lay(format!("{}\u{2026} {rest}", letters[..n].iter().collect::<String>().trim_end()))).find(|g| g.size().x <= room).unwrap_or(whole)
}

/// The number of this opening of the list: another one when the list was not drawn in the pass before. The scroll position is
/// kept by it, so that each opening begins at the top.
fn opening(ctx: &egui::Context) -> u64 {
    let now = ctx.cumulative_pass_nr();
    ctx.data_mut(|d| {
        let seen = d.get_temp_mut_or(egui::Id::unique("mark_packages_opening"), (now, now));
        if seen.1 + 1 < now {
            seen.0 = now;
        }
        seen.1 = now;
        seen.0
    })
}

/// An edge around what has the keyboard.
fn focus_edge(ui: &egui::Ui, resp: &egui::Response, at: egui::Rect) {
    if resp.has_focus() {
        ui.painter().rect_stroke(at, 6.0, Stroke::new(2.0, ACC_INK), egui::StrokeKind::Inside);
    }
}

/// The list's green button; pale, its word still white, while nothing is marked.
fn go_button(ui: &mut egui::Ui, text: &str, on: bool) -> egui::Response {
    ui.scope(|ui| {
        ui.visuals_mut().disabled_alpha = 1.0;
        let fill = if on { ACC } else { Color32::from_rgb(147, 203, 185) };
        ui.add_enabled(on, egui::Button::new(RichText::new(text).color(Color32::WHITE).strong()).fill(fill).min_size(vec2(96.0, 34.0)).corner_radius(6))
    })
    .inner
}

/// A list with check marks: a line's package or app is marked by a click, any number of them. `action` is the word of its
/// button. Where nothing can be marked there is only Close.
pub(super) fn mark_modal(ctx: &egui::Context, title: &str, below: Below, lines: &[MarkLine], action: &str) -> Marking {
    let (mut out, mut close, mut go) = (Marking::Open, false, false);
    let modal = egui::Modal::new(egui::Id::unique("mark_packages")).frame(egui::Frame::NONE.fill(Color32::WHITE).corner_radius(14).inner_margin(egui::Margin::same(24))).show(ctx, |ui| {
        ui.set_width(470.0);
        ui.spacing_mut().item_spacing.y = 4.0;
        ui.label(RichText::new(title).size(18.0).strong().color(INK));
        match below {
            Below::Folder(folder) => {
                let path = folder_line(ui, folder);
                focus_edge(ui, &path, path.rect.expand2(vec2(4.0, 1.0)));
            }
            Below::Words(words) => {
                ui.label(RichText::new(words).size(13.5).color(INK2));
            }
        }
        ui.add_space(10.0);
        if lines.is_empty() {
            ui.add(egui::Label::new(RichText::new(none_words(KIND)).size(13.5).color(INK2)).wrap());
        }
        egui::ScrollArea::vertical().id_salt(opening(ctx)).max_height(330.0).show(ui, |ui| {
            for (i, line) in lines.iter().enumerate() {
                let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 48.0), if line.selectable { Sense::click() } else { Sense::hover() });
                // named for a screen reader
                resp.widget_info(|| {
                    let said = [format!("{} {}", line.name, line.version).trim_end(), &line.author, &line.note].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(", ");
                    egui::WidgetInfo::selected(egui::Role::CheckBox, line.selectable, line.marked, said)
                });
                let (fill, edge, ink, ink2) = if !line.selectable {
                    (PAGE, LINE, INK3, INK3)
                } else if line.marked {
                    (SEL, ACC_LINE, INK, INK2)
                } else {
                    (if resp.hovered() { BAND } else { Color32::WHITE }, LINE, INK, INK2)
                };
                ui.painter().rect_filled(r, 6.0, fill);
                ui.painter().rect_stroke(r, 6.0, Stroke::new(1.0, edge), egui::StrokeKind::Inside);
                let mark = egui::Rect::from_center_size(egui::pos2(r.left() + 17.5, r.center().y), vec2(14.5, 14.5));
                if line.marked {
                    ui.painter().rect_filled(mark, 3.0, ACC);
                    let at = |x: f32, y: f32| mark.min + vec2(x, y) * (mark.width() / 14.5);
                    ui.painter().add(egui::Shape::line(vec![at(3.6, 7.6), at(6.2, 10.2), at(11.0, 4.8)], Stroke::new(1.9, Color32::WHITE)));
                } else {
                    let (paper, border) = if line.selectable { (Color32::WHITE, INK3) } else { (PAGE, LINE) };
                    ui.painter().rect_filled(mark, 3.0, paper);
                    ui.painter().rect_stroke(mark, 3.0, Stroke::new(1.2, border), egui::StrokeKind::Inside);
                }
                let note = ui.painter().text(egui::pos2(r.right() - 12.0, r.center().y), Align2::RIGHT_CENTER, &line.note, FontId::proportional(13.5), ink2);
                let left = r.left() + 33.0;
                let room = note.left() - 10.0 - left;
                let name = name_in(ui, &line.name, &line.version, room, 13.5, ink);
                ui.painter().galley(egui::pos2(left, r.top() + 15.5 - name.size().y / 2.0), name, ink);
                let author = name_in(ui, &line.author, "", room, 12.5, ink2);
                ui.painter().galley(egui::pos2(left, r.top() + 32.0 - author.size().y / 2.0), author, ink2);
                focus_edge(ui, &resp, r);
                if resp.gained_focus() {
                    resp.scroll_to_me(None);
                }
                if resp.clicked() {
                    out = Marking::Clicked(i);
                }
                if line.selectable && resp.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                ui.add_space(2.0);
            }
        });
        ui.add_space(12.0);
        button_row(ui, |ui| {
            let pressed = |ui: &egui::Ui, button: egui::Response| {
                focus_edge(ui, &button, button.rect);
                button.clicked()
            };
            if lines.iter().any(|l| l.selectable) {
                let button = go_button(ui, action, lines.iter().any(|l| l.marked));
                go = pressed(ui, button);
                let button = plain_button(ui, "Cancel");
                close = pressed(ui, button);
            } else {
                let button = main_button(ui, "Close");
                close = pressed(ui, button);
            }
        });
    });
    match out {
        Marking::Open if go => Marking::Go,
        Marking::Open if close || modal.should_close() => Marking::Closed,
        out => out,
    }
}

// ---- the card --------------------------------------------------------------------------------------------------------

/// What the card shows once the backup before an install has ended without one, stopped or failed (its own card says why): the
/// question again, with the same packages. None: there is a backup, and the install goes on.
fn after_backup(backup: &Mutex<BackupWork>, picks: &[Package]) -> Option<OthersWork> {
    loop {
        match &*backup.lock().unwrap() {
            BackupWork::Running { .. } => {}
            BackupWork::Done { good: true, .. } => return None,
            _ => return Some(OthersWork::Ask { picks: picks.to_vec(), backup: Some(true) }),
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

impl Toolkit {
    /// True while other work of this card's radio runs: nothing starts here then.
    fn others_held(&self, address: Ipv4Addr) -> bool {
        self.radio_busy(self.kinds_busy(None), address)
    }

    /// The sixth card.
    pub(super) fn others_row(&mut self, ui: &mut egui::Ui, row: &Row, id: &Identity, others: &package::Others, listing: u64) {
        let slot = self.others.clone();
        let work = slot.lock().unwrap().clone();
        let radio = &id.third_party;
        let busy = self.others_held(row.radio.address);
        let nothing = |_: &mut egui::Ui| {};
        let mut next: Option<OthersWork> = None;
        let (mut install, mut remove) = (None, None);
        match &work {
            OthersWork::Backup => item(ui, true, "3", TITLE, "Backing up the radio.", INK2, 0.0, nothing, nothing),
            OthersWork::Running { text, part, since } => {
                // as in the other cards: the bar creeps forward a little while a step runs
                let part = (part + (since.elapsed().as_secs_f32() * 0.004).min(0.10)).min(0.97);
                item(ui, true, "3", TITLE, text, INK2, 0.0, nothing, |ui| {
                    ui.add_space(6.0);
                    // the way still to go, as the picture has it
                    ui.visuals_mut().extreme_bg_color = Color32::from_rgb(232, 230, 223);
                    ui.add(egui::ProgressBar::new(part).desired_height(6.0).fill(ACC));
                });
            }
            OthersWork::Ask { picks, backup } => {
                let (title, text, button) = question(picks, radio, others);
                // a line ends between two packages, not inside a name
                let text = text.replacen(&titles(picks, " "), &titles(picks, "\u{a0}"), 1);
                let mut ticked = *backup;
                // a question that is open while another card works stays, without its buttons
                let reserve = if busy { 0.0 } else { CARD_BUTTON + 10.0 + card_button_width(ui, &button) };
                item(ui, !busy, "3", &title, &text, INK2, reserve, |ui| {
                    if busy {
                        return;
                    }
                    if card_button(ui, &button, true).clicked() {
                        install = Some((picks.clone(), *backup == Some(true)));
                    }
                    if card_button(ui, "Not now", false).clicked() {
                        next = Some(OthersWork::Idle);
                    }
                }, |ui| {
                    if let Some(on) = &mut ticked {
                        ui.add_space(6.0);
                        tick_box(ui, !busy, on, "Back up the radio first");
                    }
                });
                if ticked != *backup {
                    next = Some(OthersWork::Ask { picks: picks.clone(), backup: ticked });
                }
            }
            OthersWork::ConfirmRemove(app) => {
                let (title, text) = remove_question(std::slice::from_ref(app));
                item(ui, !busy, "3", &title, &text, INK2, if busy { 0.0 } else { 230.0 }, |ui| {
                    if busy {
                        return;
                    }
                    if card_button(ui, "Yes, remove", true).clicked() {
                        remove = Some(vec![app.clone()]);
                    }
                    if card_button(ui, "Keep it", false).clicked() {
                        next = Some(OthersWork::Idle);
                    }
                }, nothing);
            }
            OthersWork::Idle | OthersWork::Done { .. } => {
                let (text, color) = match &work {
                    OthersWork::Done { tone, text } => (text.clone(), match tone {
                        Tone::Good => ACC_INK,
                        Tone::Partly => INK2,
                        Tone::Bad => RED,
                    }),
                    _ => (card_text(radio, others), INK2),
                };
                let apps = radio.removable();
                let mut buttons = Vec::new();
                if !busy {
                    if !apps.is_empty() {
                        buttons.push("Remove");
                    }
                    buttons.push("Select package");
                }
                // `item` keeps the gap before the first button itself
                let reserve = buttons.iter().map(|b| card_button_width(ui, b)).sum::<f32>() - if buttons.is_empty() { 0.0 } else { ui.spacing().item_spacing.x };
                let mut pressed = "";
                item(ui, !busy && !radio.installed.is_empty(), "3", TITLE, &text, color, reserve, |ui| {
                    for b in buttons.iter().rev() {
                        if card_button(ui, b, false).clicked() {
                            pressed = b;
                        }
                    }
                }, nothing);
                match (pressed, apps.as_slice()) {
                    ("Remove", [one]) => next = Some(OthersWork::ConfirmRemove(one.clone())),
                    ("Remove", _) => self.others_list = Some(OthersList::Remove { marked: Vec::new() }),
                    ("", _) => {}
                    // a folder that has changed is listed first (`others_wait`, in rows_of)
                    _ if self.folder_as_listed() => self.others_list = Some(OthersList::Select { listing, marked: Vec::new() }),
                    _ => self.others_wait = Some(listing),
                }
            }
        }
        if let Some((picks, backup)) = install {
            self.start_others_install(row, id, picks, backup);
        } else if let Some(apps) = remove {
            self.start_others_remove(row, id, apps);
        } else if let Some(w) = next {
            *slot.lock().unwrap() = w;
        }
    }

    /// The card's list, when it is open.
    pub(super) fn others_dialog(&mut self, ctx: &egui::Context, row: &Row, id: &Identity, others: &package::Others) {
        match self.others_list.clone() {
            None => {}
            Some(OthersList::Select { listing, marked }) => {
                let folder = data_dir().map(|d| d.join("Packages")).unwrap_or_default();
                match mark_modal(ctx, TITLE, Below::Folder(&folder), &select_lines(&id.third_party, others, &marked), "Select") {
                    Marking::Open => {}
                    Marking::Clicked(i) => self.others_list = Some(OthersList::Select { listing, marked: mark(others, &marked, i) }),
                    Marking::Closed => self.others_list = None,
                    Marking::Go => {
                        self.others_list = None;
                        let backup = self.backups_of(&id.hardware_address).is_empty().then_some(true);
                        *self.others.lock().unwrap() = OthersWork::Ask { picks: picks(others, &marked), backup };
                    }
                }
            }
            Some(OthersList::Remove { mut marked }) => {
                let apps = id.third_party.removable();
                match mark_modal(ctx, "Remove which packages?", Below::Words(RESTART), &remove_lines(&apps, &marked), "Remove") {
                    Marking::Open => {}
                    Marking::Clicked(i) => {
                        let folder = &apps[i].folder;
                        match marked.iter().position(|m| m == folder) {
                            Some(at) => drop(marked.remove(at)),
                            None => marked.push(folder.clone()),
                        }
                        self.others_list = Some(OthersList::Remove { marked });
                    }
                    Marking::Closed => self.others_list = None,
                    Marking::Go => {
                        self.others_list = None;
                        self.start_others_remove(row, id, apps.into_iter().filter(|a| marked.contains(&a.folder)).collect());
                    }
                }
            }
        }
    }

    /// Installs the packages on the radio of `row` in a worker thread, after a backup when `backup` says so.
    pub(super) fn start_others_install(&self, row: &Row, id: &Identity, picks: Vec<Package>, backup: bool) {
        if fake_radio_file().is_some() || self.others_held(row.radio.address) {
            return;
        }
        let (shared, work, address, password, id, ctx) = (self.shared.clone(), self.others.clone(), row.radio.address, row.password.clone(), id.clone(), self.ctx.clone());
        let set = move |w: OthersWork| {
            *work.lock().unwrap() = w;
            ctx.request_repaint();
        };
        let first = if backup {
            self.start_backup(row, &id);
            set(OthersWork::Backup);
            Some(self.backup.clone())
        } else {
            set(running("Connecting to the radio.", 0.02));
            None
        };
        std::thread::spawn(move || {
            if let Some(question) = first.and_then(|b| after_backup(&b, &picks)) {
                return set(question);
            }
            set(running("Connecting to the radio.", 0.02));
            let (mut opened, mut damaged) = (Vec::new(), Vec::new());
            for p in &picks {
                match radiolink::third_party::open(p, VERSION) {
                    Ok(o) => opened.push(o),
                    Err(why) => damaged.push((p.folder.clone(), why)),
                }
            }
            let ended = if opened.is_empty() { Ok((Done::default(), Some(id.clone()))) } else { radiolink::third_party::install(address, &password, &id, &opened, &|text, part| set(running(text, part))) };
            let (mut done, now) = match ended {
                Ok(r) => r,
                Err(e) => {
                    // whatever the radio has now is read by itself as soon as it answers
                    Self::await_radio(&shared, address);
                    return set(OthersWork::Done { tone: Tone::Bad, text: e.to_string() });
                }
            };
            done.failed.extend(damaged);
            for (folder, why) in &done.failed {
                let title = picks.iter().find(|p| p.folder == *folder).map(|p| p.title()).unwrap_or_default();
                note_failure(&format!("{title} was not installed on {}: {why}", id.name));
            }
            let Some(now) = now else {
                Self::await_radio(&shared, address);
                return set(OthersWork::Done { tone: Tone::Bad, text: "The radio hasn't come back yet. Search again in a minute.".to_string() });
            };
            let (tone, text, installed) = install_result(&picks, &done, &now.third_party);
            for p in &installed {
                remember(&now.hardware_address, &format!("{} installed", p.title()));
            }
            Self::set_known(&shared, address, Known::Read(Box::new(now)), &password);
            set(OthersWork::Done { tone, text });
        });
    }

    /// Removes the apps from the radio of `row` in a worker thread.
    pub(super) fn start_others_remove(&self, row: &Row, id: &Identity, apps: Vec<Installed>) {
        if fake_radio_file().is_some() || self.others_held(row.radio.address) {
            return;
        }
        let (shared, work, address, password, id, ctx) = (self.shared.clone(), self.others.clone(), row.radio.address, row.password.clone(), id.clone(), self.ctx.clone());
        let set = move |w: OthersWork| {
            *work.lock().unwrap() = w;
            ctx.request_repaint();
        };
        set(running("Connecting to the radio.", 0.02));
        std::thread::spawn(move || {
            let now = match radiolink::third_party::remove(address, &password, &id, &apps, &|text, part| set(running(text, part))) {
                Ok(now) => now,
                Err(e) => {
                    Self::await_radio(&shared, address);
                    return set(OthersWork::Done { tone: Tone::Bad, text: e.to_string() });
                }
            };
            let Some(now) = now else {
                Self::await_radio(&shared, address);
                return set(OthersWork::Done { tone: Tone::Bad, text: "The radio hasn't come back yet. Search again in a minute.".to_string() });
            };
            let result = remove_result(&apps, id.third_party.removable().len(), &now.third_party);
            if result.is_some() {
                for a in &apps {
                    remember(&now.hardware_address, &format!("{} removed", a.name));
                }
            }
            Self::set_known(&shared, address, Known::Read(Box::new(now)), &password);
            set(result.map(|text| OthersWork::Done { tone: Tone::Good, text }).unwrap_or(OthersWork::Idle));
        });
    }

    /// For pictures, from the `show.others` lines of UESR_FAKE_RADIO's file, drawn only: "backup" for the card during the
    /// backup, "0.58 Installing Night Light 1.1.0 (2 of 3)." for it at work, "good Installed ...", "partly ..." and "bad ..."
    /// for a finished action.
    pub(super) fn show_others(&mut self, value: &str) {
        let (first, words) = value.trim().split_once(' ').unwrap_or((value.trim(), ""));
        let done = |tone| OthersWork::Done { tone, text: words.to_string() };
        *self.others.lock().unwrap() = match first {
            "backup" => OthersWork::Backup,
            "good" => done(Tone::Good),
            "partly" => done(Tone::Partly),
            "bad" => done(Tone::Bad),
            part => running(words, part.parse().unwrap_or(0.4)),
        };
    }
}

fn running(text: &str, part: f32) -> OthersWork {
    OthersWork::Running { text: text.to_string(), part, since: Instant::now() }
}

#[cfg(test)]
mod tests;
#[cfg(test)]
pub(crate) mod window_tests;
