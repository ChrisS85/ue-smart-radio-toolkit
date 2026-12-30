// main.rs - Radio Viewer: the window with the radio, the folder of the app, the check and the log; usage: "Radio Viewer.exe" [folder]
#![cfg_attr(not(test), windows_subsystem = "windows")]
mod check;
#[cfg(test)]
mod check_tests;
mod folder;
mod front;
mod https;
mod journal;
mod lua;
mod radio;
mod rules;
mod win;

use check::Checked;
use eframe::egui::{self, pos2, vec2, Color32, CornerRadius, FontFamily, FontId, Margin, Rect, RichText, Stroke};
use folder::Package;
use journal::Line;
use radio::{Life, News, Radio, Setup};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

const NAME: &str = "Radio Viewer";
const NOT_UNZIPPED: &str = "Unzip the whole folder first.";
const PAGE: Color32 = Color32::from_rgb(246, 246, 244);
const INK: Color32 = Color32::from_rgb(34, 34, 34);
const INK2: Color32 = Color32::from_rgb(68, 68, 68);
const GREEN: Color32 = Color32::from_rgb(20, 150, 122);
const RED: Color32 = Color32::from_rgb(176, 58, 40);
const LOG: Color32 = Color32::from_rgb(17, 17, 17);
const LOG_INK: Color32 = Color32::from_rgb(207, 207, 207);
const LOG_RED: Color32 = Color32::from_rgb(255, 143, 127);
const GAP: f32 = 24.0;
const MOST_LINES: usize = 1000;

// ---- the folder of the maker, looked at in a thread of its own -----------------------------------------------------------

enum Seen {
    Chosen(Package),
    /// A file of the app is another one now.
    Changed(Package),
    Checked(Checked),
}

/// Looks at the folder again and again. A change counts when the folder is the same for two looks after it, so that a
/// program that is still saving is not disturbed.
fn watch(ask: Receiver<PathBuf>, tell: Sender<Seen>, wake: impl Fn()) {
    let mut now: Option<(PathBuf, Package, folder::State)> = None;
    let mut last = folder::State::new();
    loop {
        match ask.recv_timeout(Duration::from_millis(400)) {
            Ok(chosen) => {
                let package = folder::package(&chosen);
                last = folder::state(&package.folder);
                now = Some((chosen, package.clone(), last.clone()));
                let _ = tell.send(Seen::Chosen(package.clone()));
                wake();
                let _ = tell.send(Seen::Checked(check::check(&package.folder)));
                wake();
            }
            Err(RecvTimeoutError::Disconnected) => return,
            Err(RecvTimeoutError::Timeout) => {
                let Some((chosen, package, known)) = &mut now else { continue };
                let state = folder::state(&package.folder);
                if state == *known || state != last {
                    last = state;
                    continue;
                }
                let new = folder::package(chosen);
                let of_app = |s: &folder::State| s.iter().filter(|(p, _)| new.app.as_ref().is_some_and(|a| p.starts_with(a))).map(|(p, s)| (p.clone(), *s)).collect::<folder::State>();
                if new != *package || of_app(&state) != of_app(known) {
                    let _ = tell.send(Seen::Changed(new.clone()));
                }
                (*package, *known) = (new, state);
                let _ = tell.send(Seen::Checked(check::check(&package.folder)));
                wake();
            }
        }
    }
}

/// A thread with room for the check, which goes 150 levels deep into a Lua file.
fn deep(what: impl FnOnce() + Send + 'static) -> std::thread::JoinHandle<()> {
    std::thread::Builder::new().stack_size(64 * 1024 * 1024).spawn(what).expect("a thread")
}

// ---- the window ------------------------------------------------------------------------------------------------------------

enum Picked {
    Folder(Option<PathBuf>),
    Picture(Option<PathBuf>, radio::Picture),
}

struct Viewer {
    setup: Setup,
    settings: PathBuf,
    ctx: egui::Context,
    radio: Option<Radio>,
    front: front::Front,
    package: Option<Package>,
    checked: Option<Checked>,
    log: VecDeque<Line>,
    /// The Meta files have run: the app is told as loaded when nothing red has come a moment later.
    ready: Option<Instant>,
    mistake: bool,
    ask: Sender<PathBuf>,
    seen: Receiver<Seen>,
    picking: Option<Receiver<Picked>>,
    /// A test works the window with messages from a screen that is not shown: Windows says after every move that
    /// the mouse is gone, and that another window has the keys.
    tested: bool,
    _place: Option<std::fs::File>,
}

impl Viewer {
    fn new(cc: &eframe::CreationContext<'_>, chosen: Option<PathBuf>) -> Result<Viewer, String> {
        letters(&cc.egui_ctx);
        let mut visuals = egui::Visuals::light();
        visuals.panel_fill = PAGE;
        visuals.override_text_color = Some(INK);
        for state in [&mut visuals.widgets.hovered, &mut visuals.widgets.active, &mut visuals.widgets.inactive] {
            state.expansion = 0.0; // a button keeps its size under the mouse
        }
        cc.egui_ctx.set_visuals(visuals);

        let (home, place, settings) = data_folder().map_err(|e| e.to_string())?;
        let setup = Setup {
            program: program_folder(&home)?,
            home,
            window: win::unseen_window(),
            job: win::Job::new().into(),
            https: https::start().map_err(|e| e.to_string())?,
            silent: https::start_silent().map_err(|e| e.to_string())?,
        };
        let (ask, asked) = channel();
        let (tell, seen) = channel();
        let ctx = cc.egui_ctx.clone();
        deep(move || watch(asked, tell, move || ctx.request_repaint()));
        let mut viewer = Viewer {
            setup,
            settings,
            ctx: cc.egui_ctx.clone(),
            radio: None,
            front: Default::default(),
            package: None,
            checked: None,
            log: VecDeque::new(),
            ready: None,
            mistake: false,
            ask,
            seen,
            picking: None,
            tested: std::env::var_os("RADIO_VIEWER_TEST").is_some(),
            _place: Some(place),
        };
        let last = std::fs::read_to_string(&viewer.settings).ok().and_then(|t| t.lines().find_map(|l| l.strip_prefix("folder = ").map(PathBuf::from)));
        match chosen.or(last).filter(|f| f.is_dir()) {
            Some(folder) => drop(viewer.ask.send(folder)),
            None => viewer.start(),
        }
        Ok(viewer)
    }

    fn app(&self) -> Option<&Path> {
        self.package.as_ref().and_then(|p| p.app.as_deref())
    }

    fn app_name(&self) -> String {
        self.app().and_then(|a| a.file_name()).map_or_else(|| "SqueezePlay".to_string(), |n| n.to_string_lossy().to_string())
    }

    fn say(&mut self, line: Line) {
        if self.tested {
            eprintln!("LOG{} {}", if line.red { " RED" } else { "" }, line.text);
        }
        self.mistake |= line.red;
        self.log.push_back(line);
        if self.log.len() > MOST_LINES {
            self.log.pop_front();
        }
    }

    fn start(&mut self) {
        self.radio = None; // the one before has ended when this line is done
        (self.ready, self.mistake) = (None, false);
        let ctx = self.ctx.clone();
        match Radio::start(&self.setup, self.app(), move || ctx.request_repaint()) {
            Ok(radio) => self.radio = Some(radio),
            Err(why) => self.say(Line::now(why.to_string(), true)),
        }
    }

    /// What has come from the radio and from the folder.
    fn take_news(&mut self) {
        while let Ok(seen) = self.seen.try_recv() {
            match seen {
                Seen::Chosen(package) => {
                    self.package = Some(package);
                    self.checked = None;
                    self.start();
                }
                Seen::Changed(package) => {
                    self.package = Some(package);
                    let text = self.app().is_some().then(|| format!("{} changed, restarted", self.app_name()));
                    self.start();
                    // the app is gone: the check says it
                    if let Some(text) = text {
                        self.say(Line::now(text, false));
                    }
                }
                Seen::Checked(checked) => self.checked = Some(checked),
            }
        }
        let mut ended = false;
        while let Some(news) = self.radio.as_ref().and_then(Radio::news) {
            match news {
                News::Ready => self.ready = Some(Instant::now()),
                News::Line(line) => self.say(line),
                News::Ended => ended = true,
            }
        }
        let life = self.radio.as_mut().map_or(Life::Fine, Radio::life);
        ended |= life == Life::Over;
        if life == Life::Hangs {
            self.say(Line::now(format!("{}: busy for 10 seconds", self.app_name()), true));
            self.radio = None;
        } else if ended {
            if self.tested {
                eprintln!("ended: {}", self.radio.as_mut().map_or(String::new(), Radio::end));
            }
            if !self.mistake {
                self.say(Line::now(format!("{} stopped", self.app_name()), true));
            }
            self.radio = None;
        }
        if self.ready.is_some_and(|r| r.elapsed() > Duration::from_millis(400)) {
            self.ready = None;
            let has_meta = self.app().is_some_and(|a| a.join(format!("{}Meta.lua", self.app_name())).is_file());
            if has_meta && !self.mistake {
                let name = self.checked.as_ref().and_then(|c| c.name.clone()).unwrap_or_else(|| self.app_name());
                self.say(Line::now(format!("{name} loaded"), false));
            }
        }
        if let Some(picked) = self.picking.as_ref().and_then(|p| p.try_recv().ok()) {
            self.picking = None;
            match picked {
                Picked::Folder(Some(folder)) => {
                    let _ = std::fs::write(&self.settings, format!("folder = {}\n", folder.display()));
                    let _ = self.ask.send(folder);
                }
                Picked::Picture(Some(path), picture) => {
                    if let Err(why) = image::save_buffer(&path, &picture, radio::WIDTH as u32, radio::HEIGHT as u32, image::ColorType::Rgb8) {
                        self.say(Line::now(why.to_string(), true));
                    }
                }
                _ => {}
            }
        }
    }

    /// Opens a window of Windows beside this one's thread, so that the radio goes on.
    fn pick(&mut self, what: impl FnOnce(usize) -> Picked + Send + 'static) {
        let (send, receive) = channel();
        let (owner, ctx) = (win::own_window(), self.ctx.clone());
        std::thread::spawn(move || {
            let _ = send.send(what(owner));
            ctx.request_repaint();
        });
        self.picking = Some(receive);
    }

    fn cards(&mut self, ui: &mut egui::Ui) {
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new("App folder").font(FontId::new(15.0, bold())));
            ui.add_space(2.0);
            let path = self.package.as_ref().map_or(String::new(), |p| p.folder.display().to_string());
            let font = FontId::proportional(15.0);
            let room = ui.available_width();
            let short = shortened(&path, |t| ui.painter().layout_no_wrap(t.to_string(), font.clone(), INK2).size().x <= room);
            let label = ui.add(egui::Label::new(RichText::new(&short).color(INK2).font(font.clone())).truncate());
            if short != path {
                label.on_hover_text(path);
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 9.0;
                let free = self.picking.is_none();
                if ui.add_enabled(free, button("Select folder", true)).clicked() {
                    let start = self.package.as_ref().and_then(|p| p.folder.parent()).map(Path::to_path_buf);
                    self.pick(move |owner| Picked::Folder(win::pick_folder(owner, start.as_deref())));
                }
                if ui.add(button("Restart", false)).clicked() {
                    self.start();
                }
                let picture = self.radio.as_ref().and_then(Radio::picture);
                if ui.add_enabled(free && picture.is_some(), button("Save picture", false)).clicked() {
                    let name = format!("{}.png", self.app_name());
                    self.pick(move |owner| Picked::Picture(win::pick_png(owner, &name), picture.unwrap()));
                }
            });
        });
        ui.add_space(14.0);
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 14.0;
                ui.label(RichText::new("Check").font(FontId::new(15.0, bold())));
                let Some(checked) = &self.checked else { return };
                if checked.passed.is_some() {
                    let part = |t: &Option<String>| t.clone().unwrap_or_default();
                    ui.label(RichText::new(format!("PASS: {} {}", part(&checked.name), part(&checked.version))).color(GREEN).size(15.0));
                } else {
                    egui::ScrollArea::vertical().max_height(118.0).show(ui, |ui| {
                        ui.vertical(|ui| {
                            for problem in &checked.problems {
                                ui.add(egui::Label::new(RichText::new(problem).color(RED).size(14.0)).wrap());
                            }
                        });
                    });
                }
            });
        });
        ui.add_space(14.0);
    }

    fn log(&mut self, ui: &mut egui::Ui) {
        egui::Frame::NONE.fill(LOG).corner_radius(CornerRadius::same(10)).inner_margin(Margin::symmetric(16, 14)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.set_height(ui.available_height());
            ui.visuals_mut().override_text_color = None;
            ui.spacing_mut().item_spacing.y = 5.0;
            egui::ScrollArea::vertical().auto_shrink(false).stick_to_bottom(true).show(ui, |ui| {
                for line in &self.log {
                    let text = RichText::new(format!("{}  {}", line.time, line.text)).monospace().size(13.0);
                    ui.add(egui::Label::new(text.color(if line.red { LOG_RED } else { LOG_INK })).wrap());
                }
            });
        });
    }
}

impl eframe::App for Viewer {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.take_news();
        ctx.request_repaint_after(Duration::from_millis(200));
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        egui::CentralPanel::default().frame(egui::Frame::NONE.fill(PAGE)).show(ui, |ui| {
            // the radio as large as the height allows, and the cards never narrower than their buttons need
            let all = ui.max_rect().shrink(GAP);
            let height = all.height().min((all.width() - GAP - 350.0) * front::SIZE.y / front::SIZE.x).max(200.0);
            let radio = Rect::from_min_size(all.min, vec2(height * front::SIZE.x / front::SIZE.y, height));
            let picture = self.radio.as_ref().and_then(Radio::picture);
            for line in self.front.show(ui, radio, picture.as_ref()) {
                if self.tested {
                    eprintln!("{line}");
                }
                if let Some(radio) = &self.radio {
                    radio.send(&line);
                }
            }
            let right = Rect::from_min_max(pos2(radio.right() + GAP, all.top()), all.max);
            ui.scope_builder(egui::UiBuilder::new().max_rect(right), |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                self.cards(ui);
                self.log(ui);
            });
        });
    }

    fn raw_input_hook(&mut self, _ctx: &egui::Context, raw: &mut egui::RawInput) {
        // the Tab key would give the keys to a button of the window, and the radio would have none
        raw.events.retain(|e| !matches!(e, egui::Event::Key { key: egui::Key::Tab, .. }));
        if self.tested {
            raw.events.retain(|e| !matches!(e, egui::Event::PointerGone));
            raw.focused = true;
        }
    }

    fn on_exit(&mut self) {
        self.radio = None;
        let _ = std::fs::remove_dir_all(self.setup.home.join("temp"));
    }
}

/// A path that is too long for its line, without its first folders: the end is what tells one folder from another.
fn shortened(path: &str, fits: impl Fn(&str) -> bool) -> String {
    if fits(path) {
        return path.to_string();
    }
    let cuts = path.char_indices().filter(|(_, c)| *c == '\\').map(|(i, _)| format!("...{}", &path[i..]));
    cuts.skip(1).find(|t| fits(t)).unwrap_or_else(|| path.to_string())
}

fn card() -> egui::Frame {
    egui::Frame::NONE.fill(Color32::WHITE).corner_radius(CornerRadius::same(10)).inner_margin(Margin::symmetric(18, 16))
}

fn button(text: &str, main: bool) -> egui::Button<'_> {
    let (ink, fill) = if main { (Color32::WHITE, GREEN) } else { (GREEN, Color32::WHITE) };
    egui::Button::new(RichText::new(text).color(ink).size(15.0)).fill(fill).stroke(Stroke::new(1.0, GREEN)).corner_radius(CornerRadius::same(7)).min_size(vec2(0.0, 35.0))
}

fn bold() -> FontFamily {
    FontFamily::Name("bold".into())
}

/// Windows' own letters, as its other windows have them; where they are missing the ones of egui stay.
fn letters(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let folder = PathBuf::from(std::env::var_os("WINDIR").unwrap_or("C:\\Windows".into())).join("Fonts");
    let ordinary = fonts.families[&FontFamily::Proportional].clone();
    fonts.families.insert(bold(), ordinary);
    for (family, file) in [(FontFamily::Proportional, "segoeui.ttf"), (bold(), "seguisb.ttf"), (FontFamily::Monospace, "consola.ttf")] {
        if let Ok(data) = std::fs::read(folder.join(file)) {
            fonts.font_data.insert(file.to_string(), egui::FontData::from_owned(data).into());
            fonts.families.entry(family).or_default().insert(0, file.to_string());
        }
    }
    ctx.set_fonts(fonts);
    ctx.all_styles_mut(|s| s.spacing.button_padding = vec2(14.0, 7.0));
}

/// The folder that stands for the radio, one for each viewer that is open, and the file of the settings. Its path has
/// only letters that SqueezePlay can read.
fn data_folder() -> std::io::Result<(PathBuf, std::fs::File, PathBuf)> {
    let own = PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_else(|| std::env::temp_dir().into())).join(NAME);
    std::fs::create_dir_all(&own)?;
    let settings = own.join("settings.ini");
    let base = match win::plain_path(&own) {
        Some(base) => base,
        // a user's name in letters of another script, on a drive without short names
        None => {
            use std::hash::{DefaultHasher, Hash, Hasher};
            let mut number = DefaultHasher::new();
            own.hash(&mut number);
            let all = PathBuf::from(std::env::var_os("ProgramData").unwrap_or("C:\\ProgramData".into()));
            all.join(NAME).join(format!("{:08x}", number.finish() as u32))
        }
    };
    let mut why = None;
    for n in 1..=20 {
        let home = base.join(if n == 1 { "radio".to_string() } else { format!("radio {n}") });
        std::fs::create_dir_all(&home)?;
        // held open for as long as the viewer runs, and by no second one
        use std::os::windows::fs::OpenOptionsExt;
        match std::fs::OpenOptions::new().write(true).create(true).truncate(true).share_mode(0).open(home.join("in use")) {
            Ok(file) => return Ok((home, file, settings)),
            Err(e) => why = Some(e),
        }
    }
    Err(why.unwrap())
}

/// The folder of squeezeplay.exe beside this program, under a path that SqueezePlay can read. Without one it is copied
/// to the data folder.
fn program_folder(home: &Path) -> Result<PathBuf, String> {
    let beside = std::env::current_exe().ok().and_then(|e| e.parent().map(|p| p.join("SqueezePlay"))).unwrap_or_default();
    if !beside.join("squeezeplay.exe").is_file() {
        // Windows takes the program alone out of a zip when it is started in there
        return Err(NOT_UNZIPPED.to_string());
    }
    if let Some(path) = win::plain_path(&beside) {
        return Ok(path);
    }
    let copy = home.join("SqueezePlay");
    folder::copy(&beside, &copy).map_err(|e| e.to_string())?;
    Ok(copy)
}

/// For a comparison with check_package.py: the check of every folder of a list, a line per problem or the line PASS.
#[cfg(debug_assertions)]
fn check_list(list: &Path) {
    use std::io::Write;
    let mut out = Vec::new();
    for folder in std::fs::read_to_string(list).unwrap_or_default().lines() {
        let checked = check::check(Path::new(folder));
        checked.problems.iter().chain(&checked.passed).for_each(|l| drop(writeln!(out, "{l}")));
        let _ = writeln!(out);
    }
    let _ = std::io::stdout().write_all(&out);
}

fn main() -> eframe::Result {
    #[cfg(debug_assertions)]
    if let (Some(first), Some(list)) = (std::env::args_os().nth(1), std::env::args_os().nth(2)) {
        if first == "--check" {
            let _ = deep(move || check_list(Path::new(&list))).join();
            return Ok(());
        }
    }
    let chosen = std::env::args_os().nth(1).map(PathBuf::from).and_then(|p| std::path::absolute(p).ok());
    let (mut w, mut h) = (1152.0_f32, 738.0_f32);
    let mut viewport = egui::ViewportBuilder::default();
    if let Some((left, top, sw, sh)) = win::work_area() {
        w = w.min(sw - 20.0).max(400.0);
        h = h.min(sh - 50.0).max(300.0);
        viewport = viewport.with_position([left + ((sw - w) / 2.0).max(0.0), top + ((sh - 50.0 - h) / 2.0).max(0.0)]);
    }
    if let Ok(icon) = eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon.png")) {
        viewport = viewport.with_icon(std::sync::Arc::new(icon));
    }
    let options = eframe::NativeOptions {
        viewport: viewport.with_inner_size([w, h]).with_min_inner_size([w.min(760.0), h.min(480.0)]),
        ..Default::default()
    };
    let ended = eframe::run_native(NAME, options, Box::new(|cc| Ok(Box::new(Viewer::new(cc, chosen)?))));
    if let Err(why) = &ended {
        let text = match why {
            eframe::Error::AppCreation(why) => why.to_string(),
            why => why.to_string(),
        };
        win::message(NAME, &text);
    }
    ended
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_path_keeps_its_end() {
        let fits = |n: usize| move |t: &str| t.len() <= n;
        assert_eq!(shortened("C:\\Radio\\egg-1.0.0", fits(30)), "C:\\Radio\\egg-1.0.0");
        assert_eq!(shortened("C:\\Users\\someone\\Documents\\Radio\\egg-1.0.0", fits(24)), "...\\Radio\\egg-1.0.0");
        assert_eq!(shortened("C:\\a-very-long-name-of-one-folder", fits(10)), "C:\\a-very-long-name-of-one-folder");
    }

    /// The folder is looked at in its thread: chosen, checked, changed in the app, changed beside it.
    #[test]
    fn a_change_is_told_when_the_folder_is_quiet_again() {
        let root = std::env::temp_dir().join(format!("radio-viewer-watch-{}", std::process::id()));
        let app = root.join("EggTimer");
        std::fs::create_dir_all(&app).unwrap();
        std::fs::write(root.join("package.ini"), "[package]").unwrap();
        std::fs::write(app.join("EggTimerMeta.lua"), "x = 1").unwrap();
        let (ask, asked) = channel();
        let (tell, seen) = channel();
        let thread = deep(move || watch(asked, tell, || ()));
        let next = || seen.recv_timeout(Duration::from_secs(5));
        ask.send(root.clone()).unwrap();
        assert!(matches!(next(), Ok(Seen::Chosen(p)) if p.app.as_deref() == Some(app.as_path())));
        assert!(matches!(next(), Ok(Seen::Checked(c)) if !c.problems.is_empty()));
        assert!(seen.recv_timeout(Duration::from_millis(1200)).is_err());
        std::fs::write(app.join("EggTimerMeta.lua"), "x = 1000").unwrap();
        assert!(matches!(next(), Ok(Seen::Changed(_))));
        assert!(matches!(next(), Ok(Seen::Checked(_))));
        std::fs::write(root.join("README.md"), "x").unwrap();
        assert!(matches!(next(), Ok(Seen::Checked(_))));
        drop(ask);
        thread.join().unwrap();
        std::fs::remove_dir_all(root).unwrap();
    }
}
