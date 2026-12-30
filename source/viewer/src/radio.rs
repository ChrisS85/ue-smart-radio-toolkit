// radio.rs - runs SqueezePlay unseen as the radio: starts and ends it, takes its pictures, log and sounds, gives it the buttons and knobs
use crate::folder;
use crate::journal::{Journal, Line};
use crate::win::Job;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::net::{TcpListener, TcpStream};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

pub const WIDTH: usize = 320;
pub const HEIGHT: usize = 240;

/// What stays the same from one start to the next.
#[derive(Clone)]
pub struct Setup {
    /// The folder of squeezeplay.exe.
    pub program: PathBuf,
    /// The folder that stands for the radio: settings, the copy of the app, pictures, log.
    pub home: PathBuf,
    /// The window nobody sees (win.rs).
    pub window: usize,
    pub job: Arc<Job>,
    /// The ports of https.rs.
    pub https: u16,
    pub silent: u16,
}

pub enum News {
    /// The first screen comes now, and the Meta files of all apps have run.
    Ready,
    Line(Line),
    /// It ended by itself, or was ended because an app kept it busy.
    Ended,
}

/// 320 x 240 points, three bytes each.
pub type Picture = Arc<Vec<u8>>;

pub struct Radio {
    /// None until the app is copied.
    child: Arc<Mutex<Option<Child>>>,
    talk: Option<JoinHandle<()>>,
    link: Arc<Mutex<Option<TcpStream>>>,
    news: Receiver<News>,
    picture: Arc<Mutex<Option<Picture>>>,
    signs: Arc<AtomicU32>,
    stopped: Arc<AtomicBool>,
    seen: u32,
    quiet: Duration,
    looked: Instant,
}

/// Longer than the 10 seconds after which lua\viewer\mistakes.lua ends the function that does not come back.
const QUIET: Duration = Duration::from_secs(14);
/// Until its first word: a virus scanner can hold a program that it sees for the first time for a long while.
const START: Duration = Duration::from_secs(60);

#[derive(PartialEq)]
pub enum Life {
    Fine,
    /// Nothing has come from it for too long.
    Hangs,
    /// It ended before it had said anything.
    Over,
}

impl Radio {
    /// Starts the radio with a copy of the app folder, in a thread of its own. `wake` is called when there is news or a new
    /// picture.
    pub fn start(setup: &Setup, app: Option<&Path>, wake: impl Fn() + Send + Clone + 'static) -> std::io::Result<Radio> {
        let name = app.and_then(|a| a.file_name()).map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let temp = setup.home.join("temp");
        let listener = TcpListener::bind(("127.0.0.1", 0))?;
        listener.set_nonblocking(true)?;
        let port = listener.local_addr()?.port();
        let (send, news) = channel();
        let mut radio = Radio {
            child: Default::default(),
            talk: None,
            link: Default::default(),
            news,
            picture: Default::default(),
            signs: Default::default(),
            stopped: Default::default(),
            seen: 0,
            quiet: Duration::ZERO,
            looked: Instant::now(),
        };
        let journal = Arc::new(Mutex::new(Journal::new(&name)));
        let talk = Talk {
            app: name,
            key: new_key(),
            picture_files: temp.join("picture"),
            log: temp,
            link: radio.link.clone(),
            picture: radio.picture.clone(),
            signs: radio.signs.clone(),
            stopped: radio.stopped.clone(),
            full: Default::default(),
            journal,
            send,
        };
        let (setup, app, child) = (setup.clone(), app.map(Path::to_path_buf), radio.child.clone());
        radio.talk = Some(std::thread::spawn(move || match talk.launch(&setup, app.as_deref(), port, &child) {
            Ok(()) => talk.run(listener, wake),
            Err(why) => {
                let _ = talk.send.send(News::Line(Line::now(why.to_string(), true)));
                let _ = talk.send.send(News::Ended);
                wake();
            }
        }));
        Ok(radio)
    }

    /// A button or a knob, as lua\viewer\link.lua reads it: "down KEY_HOME", "scroll 1".
    pub fn send(&self, line: &str) {
        if let Some(link) = self.link.lock().unwrap().as_mut() {
            let _ = link.write_all(format!("{line}\n").as_bytes());
        }
    }

    /// How it ended, for a test.
    pub fn end(&mut self) -> String {
        format!("{:?}", self.child.lock().unwrap().as_mut().map(Child::try_wait))
    }

    pub fn news(&self) -> Option<News> {
        self.news.try_recv().ok()
    }

    pub fn picture(&self) -> Option<Picture> {
        self.picture.lock().unwrap().clone()
    }

    /// Asked again and again. The time counts in short steps, so that a PC that slept does not count.
    pub fn life(&mut self) -> Life {
        let talks = self.link.lock().unwrap().is_some();
        if !talks && matches!(self.child.lock().unwrap().as_mut().map(Child::try_wait), Some(Ok(Some(_)))) {
            return Life::Over;
        }
        let signs = self.signs.load(Ordering::Relaxed);
        self.quiet = if signs == self.seen { self.quiet + self.looked.elapsed().min(Duration::from_secs(1)) } else { Duration::ZERO };
        (self.seen, self.looked) = (signs, Instant::now());
        if self.quiet > if talks { QUIET } else { START } {
            Life::Hangs
        } else {
            Life::Fine
        }
    }
}

impl Drop for Radio {
    fn drop(&mut self) {
        self.stopped.store(true, Ordering::Relaxed);
        if let Some(child) = self.child.lock().unwrap().as_mut() {
            let _ = child.kill();
            let _ = child.wait();
        }
        // the next one copies its app into the same folder
        let _ = self.talk.take().map(JoinHandle::join);
    }
}

fn empty(folder: &Path) -> std::io::Result<()> {
    if folder.exists() {
        std::fs::remove_dir_all(folder)?;
    }
    std::fs::create_dir_all(folder)
}

/// A word that another program of this PC does not know.
fn new_key() -> String {
    use std::hash::{BuildHasher, Hasher};
    let word = || std::collections::hash_map::RandomState::new().build_hasher().finish();
    format!("{:016x}{:016x}", word(), word())
}

/// The other end of lua\viewer\link.lua, in a thread of its own.
struct Talk {
    app: String,
    key: String,
    picture_files: PathBuf,
    log: PathBuf,
    link: Arc<Mutex<Option<TcpStream>>>,
    picture: Arc<Mutex<Option<Picture>>>,
    signs: Arc<AtomicU32>,
    stopped: Arc<AtomicBool>,
    /// The log is large, and SqueezePlay waits until it is emptied.
    full: Arc<AtomicBool>,
    journal: Arc<Mutex<Journal>>,
    send: Sender<News>,
}

impl Talk {
    /// Copies the app and starts SqueezePlay.
    fn launch(&self, setup: &Setup, app: Option<&Path>, port: u16, child: &Mutex<Option<Child>>) -> std::io::Result<()> {
        let applets = setup.home.join("userpath").join("applets");
        let mut tries = 0;
        loop {
            // a file that is being saved can be locked for a moment
            let copied = match app {
                Some(app) => empty(&applets).and_then(|_| folder::copy(app, &applets.join(&self.app))),
                None => empty(&applets),
            };
            match copied {
                Ok(()) => break,
                Err(_) if tries < 10 => tries += 1,
                Err(why) => return Err(why),
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        empty(&self.log)?;
        // By its name alone and found through PATH: SqueezePlay writes its folder and the name it was started by one behind
        // the other into 260 letters, and ends itself when a whole path stands there for the name.
        let mut command = Command::new("squeezeplay.exe");
        let mut path = setup.program.clone().into_os_string();
        path.push(";");
        path.push(std::env::var_os("PATH").unwrap_or_default());
        command.env("PATH", path);
        for other in ["SDL_VIDEODRIVER", "SDL_AUDIODRIVER", "SDL_VIDEO_WINDOW_POS", "JIVE_FRAMERATE", "UTMAC", "LUA_PATH", "LUA_CPATH", "LUA_INIT"] {
            command.env_remove(other);
        }
        command
            .arg("viewer.start")
            .current_dir(&setup.program)
            .env("SQUEEZEPLAY_HOME", &setup.home)
            .env("TEMP", &self.log)
            .env("TMP", &self.log)
            .env("SDL_WINDOWID", setup.window.to_string())
            .env("VIEW_PROGRAM", &setup.program)
            .env("VIEW_APP", &self.app)
            .env("VIEW_PICTURE", &self.picture_files)
            .env("VIEW_PORT", port.to_string())
            .env("VIEW_KEY", &self.key)
            .env("VIEW_HTTPS", setup.https.to_string())
            .env("VIEW_SILENT", setup.silent.to_string());
        const NO_CONSOLE: u32 = 0x0800_0000;
        let mut child = child.lock().unwrap();
        // ended before it began
        if self.stopped.load(Ordering::Relaxed) {
            return Ok(());
        }
        let new = command.creation_flags(NO_CONSOLE).spawn()?;
        setup.job.take(&new);
        *child = Some(new);
        Ok(())
    }

    fn run(self, listener: TcpListener, wake: impl Fn() + Send + Clone + 'static) {
        let (path, journal, send, stopped, wake_too) = (self.log.join("stdout-SqueezePlay.txt"), self.journal.clone(), self.send.clone(), self.stopped.clone(), wake.clone());
        let over = Arc::new(AtomicBool::new(false));
        let (ends, full, link) = (over.clone(), self.full.clone(), self.link.clone());
        let emptied = move || {
            if let Some(link) = link.lock().unwrap().as_mut() {
                let _ = link.write_all(b"emptied\n");
            }
        };
        let reader = std::thread::spawn(move || read_log(&path, &journal, &send, &stopped, &ends, &full, emptied, wake_too));
        if let Some(stream) = self.accept(&listener) {
            *self.link.lock().unwrap() = stream.try_clone().ok();
            for line in BufReader::new(stream).split(b'\n').map_while(Result::ok) {
                self.signs.fetch_add(1, Ordering::Relaxed);
                if self.take(&String::from_utf8_lossy(&line)) {
                    wake();
                }
            }
        }
        over.store(true, Ordering::Relaxed);
        let _ = reader.join();
        if !self.stopped.load(Ordering::Relaxed) {
            // what ended the interface itself is not in the log
            let last = std::fs::read(self.log.join("stderr-SqueezePlay.txt")).unwrap_or_default();
            let last = format!("0.000 ERROR  squeezeplay - :1 {}\n", String::from_utf8_lossy(&last));
            for line in self.journal.lock().unwrap().read(&last, true) {
                let _ = self.send.send(News::Line(line));
            }
            let _ = self.send.send(News::Ended);
            wake();
        }
    }

    /// SqueezePlay's connection, by its key.
    fn accept(&self, listener: &TcpListener) -> Option<TcpStream> {
        let begin = Instant::now();
        while !self.stopped.load(Ordering::Relaxed) && begin.elapsed() < START {
            if let Ok((stream, _)) = listener.accept() {
                let _ = stream.set_nonblocking(false);
                let _ = stream.set_nodelay(true);
                let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                let want = format!("hello\t{}\n", self.key);
                let mut hello = vec![0u8; want.len()];
                if (&stream).read_exact(&mut hello).is_ok() && hello == want.as_bytes() {
                    let _ = stream.set_read_timeout(None);
                    return Some(stream);
                }
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        None
    }

    fn take(&self, line: &str) -> bool {
        let words: Vec<&str> = line.split('\t').collect();
        let say = |text: String, red: bool| {
            let _ = self.send.send(News::Line(Line::now(text, red)));
            true
        };
        match words[..] {
            ["picture", n] => {
                let picture = std::fs::read(format!("{}{n}.bmp", self.picture_files.display())).ok().and_then(|b| from_bmp(&b));
                let new = picture.is_some();
                if let Some(picture) = picture {
                    *self.picture.lock().unwrap() = Some(Arc::new(picture));
                }
                new
            }
            ["ready"] => self.send.send(News::Ready).is_ok(),
            ["full"] => {
                self.full.store(true, Ordering::Relaxed);
                false
            }
            ["mistake", text] => say(text.to_string(), true),
            ["sound", name, state] => say(format!("{name}: {state}"), matches!(state, "failed" | "error" | "bad request")),
            ["where", at, message] => {
                self.journal.lock().unwrap().note_where(at, message);
                false
            }
            ["command", at, name, command] => say(format!("{at}: {name}: {command}"), false),
            ["print", text] => say(text.to_string(), false),
            ["gone", at] => {
                let at = if at.is_empty() { self.app.as_str() } else { at };
                say(format!("{at}: busy for 10 seconds"), true);
                self.send.send(News::Ended).is_ok()
            }
            _ => false,
        }
    }
}

/// Follows the log until the radio is over and nothing more comes. A log that is `full` is emptied when all of it is read.
#[allow(clippy::too_many_arguments)]
fn read_log(path: &Path, journal: &Mutex<Journal>, send: &Sender<News>, stopped: &AtomicBool, over: &AtomicBool, full: &AtomicBool, emptied: impl Fn(), wake: impl Fn()) {
    let (mut at, mut quiet) = (0u64, 0);
    while !stopped.load(Ordering::Relaxed) {
        let (ends, is_full) = (over.load(Ordering::Relaxed), full.load(Ordering::Relaxed));
        let mut more = Vec::new();
        if let Ok(mut file) = std::fs::File::open(path) {
            let _ = file.seek(SeekFrom::Start(at)).and_then(|_| file.take(1024 * 1024).read_to_end(&mut more));
        }
        at += more.len() as u64;
        if is_full && more.is_empty() {
            if std::fs::OpenOptions::new().write(true).open(path).and_then(|f| f.set_len(0)).is_ok() {
                at = 0;
            }
            full.store(false, Ordering::Relaxed);
            emptied();
            continue;
        }
        quiet = if more.is_empty() { quiet + 1 } else { 0 };
        let lines = journal.lock().unwrap().read(&String::from_utf8_lossy(&more), quiet == 2 || ends && more.is_empty());
        if !lines.is_empty() {
            lines.into_iter().for_each(|l| drop(send.send(News::Line(l))));
            wake();
        }
        if ends && more.is_empty() {
            return;
        }
        if more.is_empty() {
            std::thread::sleep(Duration::from_millis(60));
        }
    }
}

/// The points of a BMP file as SqueezePlay writes it, 24 or 32 bits, from the bottom up.
fn from_bmp(b: &[u8]) -> Option<Vec<u8>> {
    let n = |at: usize| Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?) as usize);
    let (start, width, height) = (n(10)?, n(18)?, n(22)?);
    let bytes = b.get(28).copied()? as usize / 8;
    if !b.starts_with(b"BM") || (width, height) != (WIDTH, HEIGHT) || !(3..=4).contains(&bytes) {
        return None;
    }
    let row = (width * bytes).next_multiple_of(4);
    let rows = b.get(start..start + row * height)?;
    let points = rows.chunks(row).rev().flat_map(|r| r[..width * bytes].chunks(bytes).flat_map(|p| [p[2], p[1], p[0]]));
    Some(points.collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_file_becomes_points() {
        let mut b = vec![0u8; 54];
        b[..2].copy_from_slice(b"BM");
        b[10] = 54;
        b[18..22].copy_from_slice(&(WIDTH as u32).to_le_bytes());
        b[22..26].copy_from_slice(&(HEIGHT as u32).to_le_bytes());
        b[28] = 24;
        b.resize(54 + WIDTH * HEIGHT * 3, 7);
        // the last row of the file is the first of the picture; blue, green, red
        let first = 54 + WIDTH * 3 * (HEIGHT - 1);
        b[first..first + 3].copy_from_slice(&[1, 2, 3]);
        let points = from_bmp(&b).unwrap();
        assert_eq!(points.len(), WIDTH * HEIGHT * 3);
        assert_eq!(points[..4], [3, 2, 1, 7]);
        assert!(from_bmp(&b[..b.len() - 1]).is_none());
        b[18] = 0;
        assert!(from_bmp(&b).is_none());
    }

    #[test]
    fn keys_differ() {
        assert_ne!(new_key(), new_key());
        assert_eq!(new_key().len(), 32);
    }
}
