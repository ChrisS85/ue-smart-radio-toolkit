// journal.rs - the lines of the log: takes from SqueezePlay's log what the app says and what goes wrong in it, with file and line, and leaves the rest out

#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    pub time: String,
    pub text: String,
    pub red: bool,
}

impl Line {
    pub fn now(text: impl Into<String>, red: bool) -> Line {
        Line { time: chrono::Local::now().format("%-I:%M:%S").to_string(), text: text.into(), red }
    }
}

/// Reads SqueezePlay's log as it grows. A record begins with "<seconds>.<ms> <LEVEL> <category> - "; the lines that
/// follow until the next one belong to it.
#[derive(Default)]
pub struct Journal {
    app: String,
    rest: String,
    record: Vec<String>,
    /// Where in the app an error came from that is reported from elsewhere: (line of the app, the error).
    wheres: Vec<(String, String)>,
}

/// The parts of a record's first line: level, category, text.
fn head(line: &str) -> Option<(&str, &str, &str)> {
    let (time, rest) = line.split_once(' ')?;
    let (seconds, ms) = time.split_once('.')?;
    if ms.len() != 3 || !seconds.bytes().chain(ms.bytes()).all(|b| b.is_ascii_digit()) {
        return None;
    }
    let (level, rest) = rest.trim_start().split_once(' ')?;
    if !["ERROR", "WARN", "INFO", "DEBUG"].contains(&level) {
        return None;
    }
    let (category, text) = rest.trim_start().split_once(" - ")?;
    Some((level, category, text))
}

/// "<path>File.lua:115: words" in a text: (what stands before the name of the file, "File.lua:115", the words).
fn place(text: &str) -> Option<(&str, String, &str)> {
    let mut from = 0;
    while let Some(i) = text[from..].find(".lua:") {
        let end = from + i + 4;
        let digits = text[end + 1..].bytes().take_while(u8::is_ascii_digit).count();
        let after = &text[end + 1 + digits..];
        if digits > 0 && after.starts_with(": ") {
            let begin = text[..end].rfind(|c: char| !(c.is_alphanumeric() || matches!(c, '_' | '.' | '-'))).map_or(0, |b| b + text[b..].chars().next().unwrap().len_utf8());
            let name = text[begin..end].trim_start_matches('.');
            return Some((&text[..begin], format!("{name}:{}", &text[end + 1..end + 1 + digits]), &after[2..]));
        }
        from = end;
    }
    None
}

/// The applet that a path leads into.
fn applet_in(path: &str) -> Option<&str> {
    let path = path.rsplit_once("applets/").or_else(|| path.rsplit_once("applets\\"))?.1;
    path.split(['/', '\\']).next().filter(|n| !n.is_empty())
}

/// The same for a file and the path before its name. SqueezePlay shortens long paths at the beginning, so "applets" can
/// be cut: then it is the folder of the file, or the name of the file itself. The radio's own folders have small letters.
fn applet_of<'a>(path: &'a str, file: &'a str) -> Option<&'a str> {
    let named = || ["Applet.lua", "Meta.lua"].iter().find_map(|e| file.strip_suffix(e)).filter(|n| !matches!(*n, "" | "Applet"));
    let folder = || path.trim_end_matches(['/', '\\']).rsplit(['/', '\\']).next().filter(|n| n.starts_with(|c: char| c.is_ascii_uppercase()));
    applet_in(path).or_else(named).or_else(folder)
}

/// The file in "File.lua:115".
fn file(at: &str) -> &str {
    at.split(':').next().unwrap_or("")
}

impl Journal {
    pub fn new(app: &str) -> Journal {
        Journal { app: app.to_string(), ..Default::default() }
    }

    pub fn note_where(&mut self, line: &str, message: &str) {
        self.wheres.push((line.to_string(), message.to_string()));
        if self.wheres.len() > 50 {
            self.wheres.remove(0);
        }
    }

    /// More of the log; gives the lines that are shown. `quiet`: nothing has come for a moment, so the last record is
    /// whole.
    pub fn read(&mut self, more: &str, quiet: bool) -> Vec<Line> {
        self.rest += more;
        let mut out = Vec::new();
        while let Some(end) = self.rest.find('\n') {
            let line: String = self.rest.drain(..=end).collect();
            let line = line.trim_end_matches(['\r', '\n']);
            if head(line).is_some() {
                out.extend(self.end_record());
            }
            if self.record.len() < 200 {
                self.record.push(line.to_string());
            }
        }
        if quiet {
            out.extend(self.end_record());
        }
        out
    }

    fn end_record(&mut self) -> Vec<Line> {
        let record = std::mem::take(&mut self.record);
        let Some((level, category, text)) = record.first().and_then(|l| head(l)) else { return Vec::new() };
        let wrong = level == "ERROR" || level == "WARN";
        let body: Vec<&str> = std::iter::once(text).chain(record[1..].iter().map(String::as_str)).take_while(|l| !l.starts_with("stack traceback:")).collect();
        let own = category.strip_prefix("applet.") == Some(self.app.as_str());
        if own && place(&body.join("\n")).is_none() {
            // what the app itself writes: "File.lua:43 words", or ":43 words" when the file is not known
            let (from, words) = body[0].split_once(' ').filter(|(f, _)| f.contains(':')).unwrap_or(("", body[0]));
            let words = std::iter::once(words).chain(body[1..].iter().copied()).filter(|l| !l.trim().is_empty());
            let red = level == "ERROR";
            return words.enumerate().map(|(i, l)| Line::now(if red && i == 0 && !from.starts_with(':') { format!("{from}: {l}") } else { l.to_string() }, red)).collect();
        }
        if !wrong || self.app.is_empty() {
            return Vec::new();
        }
        // what the sound function says about a call of the app
        if let Some((_, words)) = text.split_once(&format!("appSound: {}: ", self.app)) {
            if place(words).is_none() {
                return vec![Line::now(words, true)];
            }
        }
        self.mistake(&body.join("\n")).into_iter().map(|t| Line::now(t, true)).collect()
    }

    /// An error of Lua in the text of a record, when it is the app's.
    fn mistake(&self, body: &str) -> Option<String> {
        let (path, at, words) = place(body)?;
        // an error can hold another one: "error loading meta `X' (...XMeta.lua:12: '=' expected near 'y')"
        let (path, at, words) = match place(words) {
            Some(inner) if applet_of(path, file(&at)) != Some(&self.app) => inner,
            _ => (path, at, words),
        };
        let mut words = words.lines().next().unwrap_or("").trim_end();
        if words.ends_with(')') && words.matches(')').count() > words.matches('(').count() {
            words = &words[..words.len() - 1];
        }
        let applet = applet_of(path, file(&at));
        if applet == Some(&self.app) {
            return Some(format!("{at}: {words}"));
        }
        // it happened in a file of the radio, on the way from a line of the app
        if let Some((line, _)) = self.wheres.iter().rev().find(|(_, message)| body.contains(message.as_str())) {
            return Some(format!("{line}: {at}: {words}"));
        }
        // the radio's own apps have faults of their own on a PC: their helpers are not there
        if applet.is_some() || applet_in(body).is_some_and(|a| a != self.app) {
            return None;
        }
        ["attempt to ", "bad argument ", "stack overflow", "busy for "].iter().any(|w| words.contains(w)).then(|| format!("{at}: {words}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(app: &str, log: &str) -> Vec<(String, bool)> {
        Journal::new(app).read(log, true).into_iter().map(|l| (l.text, l.red)).collect()
    }

    fn red(text: &str) -> Vec<(String, bool)> {
        vec![(text.to_string(), true)]
    }

    #[test]
    fn an_error_of_the_app_has_file_and_line() {
        let log = "1798410996.276 WARN   squeezeplay.ui.draw - jiveL_dispatch_event:875 error in event function:\r\n\t...userpath\\applets/KitchenTimer/KitchenTimerApplet.lua:115: attempt to index field 'nothing' (a nil value)\r\nstack traceback:\r\n\t...userpath\\applets/KitchenTimer/KitchenTimerApplet.lua:115: in function 'startTimer'\r\n";
        assert_eq!(shown("KitchenTimer", log), red("KitchenTimerApplet.lua:115: attempt to index field 'nothing' (a nil value)"));
        assert_eq!(shown("OtherApp", log), []);
        assert_eq!(shown("", log), []);
    }

    #[test]
    fn a_file_that_cannot_be_read_names_the_place() {
        let log = "1798410996.276 ERROR  squeezeplay.applets - AppletManager.lua:246 Error while loading meta for EggTimer:D:\\r\\lua\\jive\\AppletManager.lua:205: error loading meta `EggTimer' (...t\\applets/EggTimer/EggTimerMeta.lua:12: '=' expected near 'x')\nstack traceback:\n\t[C]: ?\n";
        assert_eq!(shown("EggTimer", log), red("EggTimerMeta.lua:12: '=' expected near 'x'"));
        let log = "1798410996.276 ERROR  squeezeplay.applets - AppletManager.lua:341 Error registering meta for EggTimer:...\\applets/EggTimer/EggTimerMeta.lua:25: busy for 10 seconds\n";
        assert_eq!(shown("EggTimer", log), red("EggTimerMeta.lua:25: busy for 10 seconds"));
    }

    #[test]
    fn an_error_in_a_file_of_the_radio_names_the_line_of_the_app() {
        let log = "1798410996.276 WARN   squeezeplay.ui.draw - jiveL_dispatch_event:875 error in event function:\n\t...\\lua\\jive\\ui\\SimpleMenu.lua:189: bad argument #1 to 'pairs' (table expected, got nil)\n";
        let mut journal = Journal::new("EggTimer");
        journal.note_where("EggTimerApplet.lua:40", "...\\lua\\jive\\ui\\SimpleMenu.lua:189: bad argument #1 to 'pairs' (table expected, got nil)");
        let lines = journal.read(log, true);
        assert_eq!(lines[0].text, "EggTimerApplet.lua:40: SimpleMenu.lua:189: bad argument #1 to 'pairs' (table expected, got nil)");
        // without the line of the app it is still an error of this run
        assert_eq!(shown("EggTimer", log), red("SimpleMenu.lua:189: bad argument #1 to 'pairs' (table expected, got nil)"));
    }

    #[test]
    fn faults_of_the_radios_own_apps_are_left_out() {
        let log = "1798413276.300 ERROR  StandaloneBase - StandaloneBaseApplet.lua:245 StandaloneBase: unsupported board; services not started\nstack traceback:\n\t[C]: in function 'error'\n1798413281.498 WARN   squeezeplay.ui.draw - jiveL_dispatch_event:875 error in event function:\n\t...queezePlay\\lua\\applets/SlimMenus/SlimMenusApplet.lua:1036: bad argument #1 to 'pairs' (table expected, got nil)\n1798413351.429 ERROR  net.http - :378 SocketHttp {bandcamp}:t_sendRequest.pump: inactivity timeout\n";
        assert_eq!(shown("EggTimer", log), []);
        // the beginning of a long path is cut, also in the middle of "applets" and of the folder
        let log = "1798413281.498 WARN   squeezeplay.ui.draw - jiveL_dispatch_event:875 error in event function:\n\t...pplets/CustomizeHomeMenu/CustomizeHomeMenuApplet.lua:369: attempt to index field '_nodes' (a nil value)\nstack traceback:\n";
        assert_eq!(shown("EggTimer", log), []);
        assert_eq!(shown("EggTimer", &log.replace("...pplets/Cust", "...st")), []);
        assert_eq!(shown("EggTimer", &log.replace("CustomizeHomeMenuApplet", "Rows")), []);
        // of the app itself every file is told, and the radio's own files are too
        assert_eq!(shown("CustomizeHomeMenu", &log.replace("CustomizeHomeMenuApplet", "Rows")), red("Rows.lua:369: attempt to index field '_nodes' (a nil value)"));
        assert_eq!(shown("EggTimer", &log.replace("pplets/CustomizeHomeMenu/CustomizeHomeMenuApplet", "Play\\lua\\jive\\ui\\Menu")), red("Menu.lua:369: attempt to index field '_nodes' (a nil value)"));
    }

    #[test]
    fn what_the_app_writes_is_shown() {
        let log = "1798413276.300 INFO   applet.EggTimer - EggTimerApplet.lua:43 the melody: playing\n1798413276.301 ERROR  applet.EggTimer - EggTimerApplet.lua:44 no answer\nstack traceback:\n\t[C]: ?\n1798413276.302 INFO   applet.Other - OtherApplet.lua:1 x\n1798413276.303 WARN   applet.EggTimer - EggTimerApplet.lua:45 one\ntwo\n";
        let want = [("the melody: playing", false), ("EggTimerApplet.lua:44: no answer", true), ("one", false), ("two", false)];
        assert_eq!(shown("EggTimer", log), want.map(|(t, r)| (t.to_string(), r)));
    }

    #[test]
    fn a_call_that_the_sound_function_refuses_is_red() {
        let log = "1798413276.300 WARN   StandaloneRadio - SoundPlay.lua:219 appSound: EggTimer: play: no file /usr/share/jive/applets/EggTimer/x.mp3\n1798413276.301 WARN   StandaloneRadio - Sound.lua:43 appSound: Other: play: no\n";
        assert_eq!(shown("EggTimer", log), red("play: no file /usr/share/jive/applets/EggTimer/x.mp3"));
        let log = "1798413276.300 WARN   StandaloneRadio - Sound.lua:43 appSound: EggTimer: onState: ...applets/EggTimer/EggTimerApplet.lua:9: attempt to call global 'x' (a nil value)\n";
        assert_eq!(shown("EggTimer", log), red("EggTimerApplet.lua:9: attempt to call global 'x' (a nil value)"));
    }

    #[test]
    fn a_record_that_comes_in_parts_is_shown_once_and_whole() {
        let mut journal = Journal::new("EggTimer");
        assert!(journal.read("1798410996.276 WARN   squeezeplay.ui.draw - jiveL:875 error in event function:\n\t...applets/EggTimer/EggTi", false).is_empty());
        assert!(journal.read("merApplet.lua:3: attempt to call nil", false).is_empty());
        assert!(journal.read("\nstack traceback:\n", false).is_empty());
        assert_eq!(journal.read("", true).len(), 1);
        assert!(journal.read("", true).is_empty());
    }
}
