// cli.rs - the Toolkit's command line: a command and its options start what the window's buttons start, through the same functions, and the terminal shows what the cards say
use super::*;
use others::{MarkLine, Tone};
use radiolink::third_party::{self, Installed, Package};
use std::io::Write;

const HELP: &str = "\
Usage: UESmartRadioToolkit [command] [options]
The window opens when no command is given.

Commands:
  list                       List the radios on the network.
  status                     Show what is installed on a radio.
  backup                     Back up a radio.
  restore                    Restore a backup.
  install wifi               Install the Wi-Fi update.
  install firmware           Install firmware. It is started on the radio.
  install kernel             Install a kernel.
  install apps               Install the apps.
  install 3rd-party <name>   Install 3rd party packages by name,
                             for example \"Night Light\" \"Sleep Sounds\".
  remove wifi                Remove the Wi-Fi update.
  remove apps                Remove the apps.
  remove 3rd-party <name>    Remove 3rd party packages by name.
  restart                    Restart a radio.

Options:
  --radio <address>          The radio's address. Required except for list.
  --file <file>              The package or firmware file to install.
                             Default: the newest in the Packages folder.
  --select <text>            Select a package by part of its name,
                             for example 1.0.14, r17160 or Original.
  --backup <name>            The backup to restore, for example \"2026-12-24 2115\".
                             Default: the newest.
  --parts <list>             The parts to restore: firmware,settings,apps.
                             Default: all.
  --delete-stations          Remove the stations and settings with the apps.
  --dry-run                  Show what would be done. Nothing is changed.
  --yes                      Do not ask for confirmation.
  --password <password>      The radio's password, if it was changed.
  --data <folder>            Use another data folder.
  --help                     Show this help.
  --version                  Show the Toolkit's version.

Exit codes:
  0  Done
  1  Failed
  2  Wrong command or option
  3  The radio could not be read
  4  Confirmation required (--yes)
";

const FAILED: i32 = 1;
const USAGE: i32 = 2;
const NO_RADIO: i32 = 3;
const CONFIRM: i32 = 4;

/// The packages of other makers, as the commands name them.
const OTHERS: &str = "3rd-party";

/// Why a command ended without being done: the exit code and what is said.
type Stop = (i32, String);

/// Ctrl+C was pressed.
static STOP: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Copy, PartialEq, Debug)]
enum Command {
    Help,
    Version,
    List,
    Status,
    Backup,
    Restore,
    Install(Slot),
    Remove(Kind),
    /// Packages of other makers, by `Args::names`.
    InstallOthers,
    RemoveOthers,
    Restart,
}

#[derive(PartialEq, Debug)]
struct Args {
    command: Command,
    radio: Option<Ipv4Addr>,
    file: Option<PathBuf>,
    select: Option<String>,
    backup: Option<String>,
    parts: radiolink::restore::Parts,
    delete_stations: bool,
    dry_run: bool,
    yes: bool,
    password: Option<String>,
    data: Option<PathBuf>,
    /// The names behind "install 3rd-party" and "remove 3rd-party".
    names: Vec<String>,
}

fn parse(args: &[String]) -> Result<Args, String> {
    let mut out = Args {
        command: Command::Help,
        radio: None,
        file: None,
        select: None,
        backup: None,
        parts: radiolink::restore::Parts::ALL,
        delete_stations: false,
        dry_run: false,
        yes: false,
        password: None,
        data: None,
        names: Vec::new(),
    };
    // the names of packages keep their capitals
    let (mut words, mut typed): (Vec<String>, Vec<String>) = Default::default();
    let mut given: Vec<String> = Vec::new();
    let mut rest = args.iter();
    while let Some(arg) = rest.next() {
        if !arg.starts_with('-') && arg != "/?" {
            words.push(arg.to_lowercase());
            typed.push(arg.clone());
            continue;
        }
        let (name, joined) = match arg.split_once('=') {
            Some((n, v)) if n.starts_with("--") => (n, Some(v.to_string())),
            _ => (arg.as_str(), None),
        };
        match name {
            "--help" | "-h" | "/?" => return Ok(Args { command: Command::Help, ..out }),
            "--version" | "-V" => return Ok(Args { command: Command::Version, ..out }),
            _ => {}
        }
        let flag = match name {
            "--delete-stations" => Some(&mut out.delete_stations),
            "--dry-run" => Some(&mut out.dry_run),
            "--yes" | "-y" => Some(&mut out.yes),
            _ => None,
        };
        given.push(name.to_string());
        if let Some(flag) = flag {
            if joined.is_some() {
                return Err(format!("{} takes no value.", name));
            }
            *flag = true;
            continue;
        }
        if !["--radio", "--file", "--select", "--backup", "--parts", "--password", "--data"].contains(&name) {
            return Err(format!("Unknown option: {}", name));
        }
        let value = joined.or_else(|| rest.next().cloned()).filter(|v| !v.trim().is_empty()).ok_or_else(|| format!("{} needs a value.", name))?;
        match name {
            "--radio" => out.radio = Some(value.trim().parse().map_err(|_| format!("Not an address: {}", value))?),
            "--file" => out.file = Some(PathBuf::from(value)),
            "--select" => out.select = Some(value),
            "--backup" => out.backup = Some(value),
            "--password" => out.password = Some(value),
            "--data" => out.data = Some(PathBuf::from(value)),
            _ => {
                let mut parts = radiolink::restore::Parts { firmware: false, settings: false, apps: false };
                for part in value.split(',') {
                    match part.trim().to_lowercase().as_str() {
                        "firmware" => parts.firmware = true,
                        "settings" => parts.settings = true,
                        "apps" => parts.apps = true,
                        other => return Err(format!("Unknown part: {}", other)),
                    }
                }
                out.parts = parts;
            }
        }
    }
    // the names of packages stand behind the command
    if words.len() > 2 && words[1] == OTHERS {
        words.truncate(2);
        out.names = typed.split_off(2);
    }
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    out.command = match words.as_slice() {
        [] => return Err("No command was given.".to_string()),
        ["help"] => Command::Help,
        ["list"] => Command::List,
        ["status"] => Command::Status,
        ["backup"] => Command::Backup,
        ["restore"] => Command::Restore,
        ["restart"] => Command::Restart,
        ["install", OTHERS] => Command::InstallOthers,
        ["remove", OTHERS] => Command::RemoveOthers,
        ["install", what] => Command::Install(match *what {
            "wifi" | "wi-fi" => Slot::Package(Kind::Wifi),
            "apps" => Slot::Package(Kind::Apps),
            "kernel" => Slot::Package(Kind::Kernel),
            "firmware" => Slot::Firmware,
            other => return Err(format!("Cannot install: {}", other)),
        }),
        ["remove", what] => Command::Remove(match *what {
            "wifi" | "wi-fi" => Kind::Wifi,
            "apps" => Kind::Apps,
            other => return Err(format!("Cannot remove: {}", other)),
        }),
        ["install"] => return Err("install needs one of: wifi, firmware, kernel, apps, 3rd-party.".to_string()),
        ["remove"] => return Err("remove needs one of: wifi, apps, 3rd-party.".to_string()),
        _ => return Err(format!("Unknown command: {}", words.join(" "))),
    };
    // an option that a command does not use is a mistake, not something to pass over
    let install = matches!(out.command, Command::Install(_));
    let changes = install || matches!(out.command, Command::Remove(_) | Command::InstallOthers | Command::RemoveOthers | Command::Restore | Command::Restart);
    for name in &given {
        let fits = match name.as_str() {
            "--radio" | "--password" => !matches!(out.command, Command::List | Command::Help),
            "--file" => install || out.command == Command::InstallOthers,
            "--select" => install,
            "--backup" | "--parts" => out.command == Command::Restore,
            "--delete-stations" => out.command == Command::Remove(Kind::Apps),
            "--dry-run" | "--yes" | "-y" => changes,
            _ => true,
        };
        if !fits {
            return Err(format!("{} cannot be used with {}.", name, words.join(" ")));
        }
    }
    if out.radio.is_none() && !matches!(out.command, Command::List | Command::Help) {
        return Err("--radio is required.".to_string());
    }
    // the file is the package
    let named = matches!(out.command, Command::InstallOthers | Command::RemoveOthers) && out.file.is_none();
    if (named && out.names.is_empty()) || out.names.iter().any(|n| n.trim().is_empty()) {
        return Err(format!("{} needs the name of a package.", words.join(" ")));
    }
    if out.file.is_some() && !out.names.is_empty() {
        return Err("--file cannot be used with a name.".to_string());
    }
    Ok(out)
}

/// Writes a line; a terminal that is gone is no reason to stop work on a radio.
fn say(text: &str) {
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{}", text);
    let _ = out.flush();
}

/// What a card says while it works, as lines: a new sentence at once, and the same one again after every tenth part.
#[derive(Default)]
struct Progress {
    last: String,
    shown: Option<i32>,
}

impl Progress {
    /// The line for this state of the card, if it is worth one.
    fn line(&mut self, text: &str, part: Option<f32>) -> Option<String> {
        // counters change all the time; the words around them say whether it is another step
        let words: String = text.lines().next().unwrap_or("").chars().filter(|c| !c.is_ascii_digit()).collect();
        let percent = part.map(|p| (p.clamp(0.0, 1.0) * 100.0) as i32);
        let further = matches!((percent, self.shown), (Some(p), Some(s)) if p >= s + 10);
        if words == self.last && !further {
            return None;
        }
        self.last = words;
        self.shown = percent;
        let text = text.lines().map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join("  ");
        Some(match percent {
            Some(p) => format!("{:3}%  {}", p, text),
            None => text,
        })
    }

    fn say(&mut self, text: &str, part: Option<f32>) {
        if let Some(line) = self.line(text, part) {
            say(&line);
        }
    }
}

fn pause() {
    std::thread::sleep(Duration::from_millis(200));
}

/// Ctrl+C while something runs that has to run to its end.
fn cannot_stop() {
    if STOP.swap(false, Ordering::SeqCst) {
        say("This step cannot be stopped.");
    }
}

pub fn run(args: &[String]) -> i32 {
    terminal::attach();
    let args = match parse(args) {
        Ok(a) => a,
        Err(why) => {
            say(&format!("{}\nTo see the commands and options: UESmartRadioToolkit --help", why));
            return USAGE;
        }
    };
    match args.command {
        Command::Help => {
            say(HELP.trim_end());
            return 0;
        }
        Command::Version => {
            say(&format!("UE Smart Radio Toolkit {}", VERSION));
            return 0;
        }
        _ => {}
    }
    if let Some(folder) = &args.data {
        if !folder.is_dir() {
            say(&format!("The folder does not exist: {}", folder.display()));
            return USAGE;
        }
        // read by everything that asks for the data folder; no other thread runs yet
        std::env::set_var("UESR_DATA_DIR", folder);
    }
    let toolkit = Toolkit::with(&egui::Context::default());
    let done = match args.command {
        Command::List => list(&toolkit),
        _ => {
            // the PC does not go to sleep while the command works; the end of the program ends it
            keep_awake(true);
            on_radio(toolkit, &args)
        }
    };
    match done {
        Ok(()) => 0,
        Err((code, why)) => {
            if !why.is_empty() {
                say(&why);
            }
            code
        }
    }
}

/// The radio's name, or "Radio" when it has none.
fn name_of(id: &Identity) -> &str {
    if id.name.is_empty() { "Radio" } else { &id.name }
}

/// The row of the radio at `address` once it is read whole; what stands in the way otherwise.
fn read(toolkit: &Toolkit, address: Ipv4Addr) -> Result<(Row, Box<Identity>), Stop> {
    let begin = Instant::now();
    loop {
        let row = toolkit.shared.lock().unwrap().rows.iter().find(|r| r.radio.address == address).cloned();
        if let Some(row) = row {
            match &row.known {
                Known::Read(id) if !id.states_unread && !id.kernel_unread => {
                    let id = id.clone();
                    return Ok((row, id));
                }
                Known::Read(_) | Known::Reading => {}
                _ => return Err((NO_RADIO, format!("{}: {}.", address, Toolkit::pill(&row, &[]).0))),
            }
        }
        // a reading takes up to 150 seconds
        if begin.elapsed() > Duration::from_secs(170) {
            return Err((NO_RADIO, format!("{}: No answer.", address)));
        }
        pause();
    }
}

/// The files of the Packages folder, once the firmware files are read too.
fn listed(toolkit: &Toolkit) -> (Vec<Listed>, Vec<firmware::Found>) {
    loop {
        {
            let f = toolkit.folder.lock().unwrap();
            if f.firmware_listed {
                return (f.packages.clone(), f.firmware.clone());
            }
        }
        pause();
    }
}

fn list(toolkit: &Toolkit) -> Result<(), Stop> {
    toolkit.start_search();
    let begin = Instant::now();
    let rows = loop {
        {
            let s = toolkit.shared.lock().unwrap();
            let reading = |r: &Row| match &r.known {
                Known::Reading => true,
                Known::Read(id) => id.states_unread || id.kernel_unread,
                _ => false,
            };
            if !s.searching && (!s.rows.iter().any(reading) || begin.elapsed() > Duration::from_secs(170)) {
                break s.rows.clone();
            }
        }
        pause();
    };
    if rows.is_empty() {
        return Err((NO_RADIO, "No radios found.".to_string()));
    }
    let (packages, found) = listed(toolkit);
    let mut table = vec![["Address", "Radio", "Wi-Fi update", "Firmware", "Kernel", "Apps"].map(str::to_string).to_vec()];
    for row in &rows {
        let address = row.radio.address.to_string();
        table.push(match &row.known {
            Known::Read(id) => {
                let kind = |k: Kind| list_label(k, id.states.get(&k), &packages).0;
                // with its build, since two firmwares can have the same number
                let firmware = if firmware_update(id, &found) { firmware_label(id, &found).0 } else { id.firmware.trim().to_string() };
                vec![address, id.name.clone(), kind(Kind::Wifi), firmware, kernel_label(id, &packages).0, kind(Kind::Apps)]
            }
            _ => vec![address, Toolkit::pill(row, &packages).0],
        });
    }
    for line in columns(&table) {
        say(&line);
    }
    Ok(())
}

/// A table as lines, each column as wide as its longest entry.
fn columns(table: &[Vec<String>]) -> Vec<String> {
    let width = |c: usize| table.iter().filter_map(|r| r.get(c)).map(|t| t.chars().count()).max().unwrap_or(0);
    table.iter().map(|r| r.iter().enumerate().map(|(c, t)| format!("{:<w$}", t, w = width(c) + 2)).collect::<String>().trim_end().to_string()).collect()
}

/// A command for one radio: the radio is read as the window reads it, then the command starts what the button starts.
fn on_radio(mut toolkit: Toolkit, args: &Args) -> Result<(), Stop> {
    let address = args.radio.expect("checked by parse");
    let mut file = args.file.clone();
    if let Some(f) = &file {
        // the whole path: its folder is listed
        file = Some(std::path::absolute(f).ok().filter(|p| p.is_file()).ok_or_else(|| (USAGE, format!("The file does not exist: {}", f.display())))?);
    }
    if fake_radio_file().is_some() {
        toolkit.start_search();
    } else {
        Toolkit::list_folder(&toolkit.folder, &toolkit.ctx);
        // a package named by its file takes the place of the folder's packages of that kind, for the reading too
        if let (Some(f), Command::Install(Slot::Package(kind))) = (&file, args.command) {
            let (packages, others) = package::list_all(f.parent().unwrap_or(Path::new(".")), VERSION);
            let one = packages.into_iter().find(|p| p.path.file_name() == f.file_name());
            if one.as_ref().is_some_and(|p| p.description.kind != kind) || others.packages.iter().any(|p| p.path.file_name() == f.file_name()) {
                return Err((FAILED, format!("{} is not a {} package.", f.display(), kind.name())));
            }
            let one = one.ok_or_else(|| (FAILED, format!("Not a package: {}", f.display())))?;
            let mut folder = toolkit.folder.lock().unwrap();
            folder.packages.retain(|p| p.description.kind != kind);
            folder.packages.push(one);
            radiolink::set_state_scripts(state_scripts(&folder.packages));
        }
        if let (Some(f), Command::InstallOthers) = (&file, args.command) {
            let (ours, found) = package::list_all(f.parent().unwrap_or(Path::new(".")), VERSION);
            if ours.iter().any(|p| p.path.file_name() == f.file_name()) {
                return Err((FAILED, format!("{} is not a {} package.", f.display(), others::KIND)));
            }
            let one = found.packages.into_iter().find(|p| p.path.file_name() == f.file_name()).ok_or_else(|| (FAILED, format!("Not a package: {}", f.display())))?;
            toolkit.folder.lock().unwrap().others.packages = vec![one];
        }
        if let Some(p) = &args.password {
            toolkit.shared.lock().unwrap().typed.push(p.clone());
        }
        toolkit.look(address);
    }
    let (row, id) = read(&toolkit, address)?;
    toolkit.selected = Some(address);
    toolkit.ensure_slots();
    match args.command {
        Command::Status => status(&mut toolkit, &row, &id),
        Command::Backup => backup(&toolkit, &row, &id),
        Command::Restore => restore(&mut toolkit, &row, &id, args),
        Command::Install(Slot::Firmware) => install_firmware(&toolkit, &row, &id, file, args),
        Command::Install(Slot::Package(kind)) => install(&toolkit, &row, &id, kind, args),
        Command::Remove(kind) => remove(&toolkit, &row, &id, kind, args),
        Command::InstallOthers => install_others(&toolkit, &row, &id, args),
        Command::RemoveOthers => remove_others(&toolkit, &row, &id, args),
        _ => restart(&toolkit, &row, &id, args),
    }
}

/// What the cards say of the radio now.
fn status(toolkit: &mut Toolkit, row: &Row, id: &Identity) -> Result<(), Stop> {
    let (packages, found) = listed(toolkit);
    let backups = toolkit.backups_of(&id.hardware_address);
    let card = |kind: Kind| package_card(kind, id, &packages, None).text;
    let update = if firmware_update(id, &found) { ". Update available." } else { "" };
    let mut table: Vec<Vec<String>> = [
        ["Name", &id.name],
        ["Address", &row.radio.address.to_string()],
        ["Hardware version", &Toolkit::hardware(id)],
        ["Hardware address", &id.hardware_address],
        ["Backup", &backup_words(&backups)],
        ["Wi-Fi update", &card(Kind::Wifi)],
        ["Firmware", &format!("{}{}", id.firmware.trim(), update)],
        // a kernel that the package has no sentence for is named by its number
        ["Kernel", &Some(card(Kind::Kernel)).filter(|t| !t.is_empty()).unwrap_or_else(|| kernel::number(id))],
        ["Apps", &card(Kind::Apps)],
        [others::TITLE, &others::card_text(&id.third_party, &toolkit.folder.lock().unwrap().others.clone())],
        ["Wi-Fi network", &id.network],
    ]
    .iter()
    .map(|r| r.map(str::to_string).to_vec())
    .collect();
    if let Some(dbm) = id.signal_dbm {
        table.push(vec!["Wi-Fi signal".to_string(), format!("{} ({} dBm)", id.signal_word(), dbm)]);
    }
    if let Some(what) = last_change(&id.hardware_address) {
        table.push(vec!["Last change".to_string(), what]);
    }
    for line in columns(&table) {
        say(&line);
    }
    Ok(())
}

/// The window's question: without --yes the command ends here, and with --dry-run always.
fn confirm(args: &Args, ask: &str, text: &str) -> Result<(), Stop> {
    let question = [ask, text].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" ");
    if args.dry_run {
        if !question.is_empty() {
            say(&question);
        }
        return Err((0, "Nothing was changed.".to_string()));
    }
    if question.is_empty() || args.yes {
        return Ok(());
    }
    Err((CONFIRM, format!("{}\nTo confirm, add --yes.", question)))
}

/// Follows a card until its work is over. None: the card has nothing to say beyond what the radio has now.
fn follow(work: &Mutex<Work>) -> Option<(bool, String)> {
    let mut progress = Progress::default();
    loop {
        match &*work.lock().unwrap() {
            Work::Running { text, part, .. } => progress.say(text, Some(*part)),
            Work::Done { good, text } => return Some((*good, text.clone())),
            _ => return None,
        }
        cannot_stop();
        pause();
    }
}

fn ended(result: (bool, String)) -> Result<(), Stop> {
    if !result.0 {
        return Err((FAILED, result.1));
    }
    say(&result.1);
    Ok(())
}

/// The line of the "Select package" list: the one --select names, else the newest.
fn choose<'a>(lines: &'a [Line], select: Option<&str>, name: &str) -> Result<&'a Line, Stop> {
    fn names(lines: &[&Line]) -> String {
        lines.iter().map(|l| format!("  {}", l.name)).collect::<Vec<_>>().join("\n")
    }
    let all: Vec<&Line> = lines.iter().collect();
    if lines.is_empty() {
        return Err((FAILED, format!("No {} packages are available. None were found in the packages folder.", name)));
    }
    let line = match select {
        None => lines.iter().find(|l| l.newest).unwrap_or(&lines[0]),
        Some(text) => {
            let hits: Vec<&Line> = all.iter().copied().filter(|l| l.name.to_lowercase().contains(&text.to_lowercase())).collect();
            match hits.as_slice() {
                [one] => *one,
                [] => return Err((FAILED, format!("No {} package matches \"{}\". Available:\n{}", name, text, names(&all)))),
                _ => return Err((FAILED, format!("More than one {} package matches \"{}\":\n{}", name, text, names(&hits)))),
            }
        }
    };
    if !line.selectable {
        return Err((FAILED, format!("{} {}.", line.name, line.note)));
    }
    Ok(line)
}

fn install(toolkit: &Toolkit, row: &Row, id: &Identity, kind: Kind, args: &Args) -> Result<(), Stop> {
    let packages = toolkit.folder.lock().unwrap().packages.clone();
    let state = id.states.get(&kind);
    let card = package_card(kind, id, &packages, None);
    if !card.select {
        return Err((FAILED, card.text));
    }
    let lines = package_lines(kind, state, &packages);
    let line = choose(&lines, args.select.as_deref(), kind.name())?;
    let Some(mut p) = pending(kind, line, state, &packages) else {
        return Err((FAILED, "This package contains information not supported by this Toolkit version. Check for an updated Toolkit or package.".to_string()));
    };
    say(&format!("{}: {}", name_of(id), line.name));
    let questions = std::mem::take(&mut p.questions);
    let asked = questions.iter().map(|q| [q.ask.as_str(), q.text.as_str()].join(" ")).collect::<Vec<_>>().join("\n");
    confirm(args, asked.trim(), "")?;
    for q in &questions {
        p.command = with_argument(&p.command, &q.argument);
    }
    let (version, item) = (p.version.clone(), p.item.clone());
    toolkit.start_install(row, id, p);
    if let Some(result) = follow(&toolkit.card_work(kind)) {
        return ended(result);
    }
    // the card says it from what the radio has now
    let (_, now) = read(toolkit, row.radio.address)?;
    let s = now.states.get(&kind);
    let there = s.is_some_and(|s| if item.is_empty() { s.installed == version } else { s.current == item || s.restart == item });
    ended((there, package_card(kind, &now, &packages, None).text))
}

fn remove(toolkit: &Toolkit, row: &Row, id: &Identity, kind: Kind, args: &Args) -> Result<(), Stop> {
    let packages = toolkit.folder.lock().unwrap().packages.clone();
    let Some(r) = removal(kind, id, &packages) else {
        return Err((FAILED, package_card(kind, id, &packages, None).text));
    };
    // as in the card: a Remove that did not finish is run again without a question
    let again = r.ask.is_empty() || id.states.get(&kind).is_some_and(|s| s.installed.is_empty());
    let ticked = !again && r.option.is_some() && !args.delete_stations;
    let text = match &r.option {
        Some(o) if ticked => &o.text,
        _ => &r.ask_text,
    };
    say(&format!("{}: {}", name_of(id), r.record));
    if again {
        confirm(args, "", "")?;
    } else {
        confirm(args, &r.ask, text)?;
    }
    toolkit.start_remove(row, id, r, ticked);
    if let Some(result) = follow(&toolkit.card_work(kind)) {
        return ended(result);
    }
    let (_, now) = read(toolkit, row.radio.address)?;
    Err((FAILED, package_card(kind, &now, &packages, None).text))
}

/// The one of `list` that `text` names: by its whole name, else by a part of it with its version. `app` tells the versions of
/// one app from another's; of several versions the first that can be taken, unless two makers have one: then each is said with
/// its maker, and that very line names it.
fn by_name<'a, T>(list: &'a [T], text: &str, app: impl Fn(&T) -> String, line: impl Fn(&T) -> MarkLine) -> Result<&'a T, Stop> {
    let title = |t: &T| {
        let l = line(t);
        format!("{} {}", l.name, l.version).trim_end().to_string()
    };
    let said = |list: &[&T]| list.iter().map(|t| format!("  {}", title(t))).collect::<Vec<_>>().join("\n");
    let by_maker = |t: &T| format!("{} ({})", title(t), line(t).author);
    if let Some(one) = list.iter().find(|t| by_maker(t).to_lowercase() == text.to_lowercase() && line(t).selectable) {
        return Ok(one);
    }
    let exact: Vec<&T> = list.iter().filter(|t| line(t).name.to_lowercase() == text.to_lowercase()).collect();
    let hits = if exact.is_empty() { list.iter().filter(|t| title(t).to_lowercase().contains(&text.to_lowercase())).collect() } else { exact };
    let Some(first) = hits.first() else {
        return Err((FAILED, format!("No {} package matches \"{}\". Available:\n{}", others::KIND, text, said(&list.iter().collect::<Vec<_>>()))));
    };
    let several = |text: &str, list: &[&T]| {
        // two makers with an app of the same name
        let (first, same) = (line(list[0]), |t: &&T| line(t).name.to_lowercase() == line(list[0]).name.to_lowercase());
        if list.iter().all(same) && list.iter().any(|t| line(t).author != first.author) {
            return Err((FAILED, format!("Available: {}", list.iter().map(|t| by_maker(t)).collect::<Vec<_>>().join(", "))));
        }
        Err((FAILED, format!("More than one {} package matches \"{}\":\n{}", others::KIND, text, said(list))))
    };
    if hits.iter().any(|t| app(t) != app(first)) {
        return several(text, &hits);
    }
    let can: Vec<&T> = hits.iter().copied().filter(|t| line(t).selectable).collect();
    if can.iter().any(|t| line(t).author != line(can[0]).author) {
        return several(text, &can);
    }
    match can.first() {
        Some(one) => Ok(one),
        // each version with what is against it
        None => Err((FAILED, hits.iter().map(|t| format!("{}: {}.", title(t), line(t).note)).collect::<Vec<_>>().join("\n"))),
    }
}

/// The packages the command names, each judged beside the ones before it, as the window's list judges a mark.
fn chosen_others(id: &Identity, found: &package::Others, args: &Args) -> Result<Vec<Package>, Stop> {
    if found.packages.is_empty() {
        return Err((FAILED, none_words(others::KIND)));
    }
    let mut marked: Vec<PathBuf> = Vec::new();
    // with a file the list has that one package
    let names = if args.file.is_some() { vec![String::new()] } else { args.names.clone() };
    for name in &names {
        let lines = others::select_lines(&id.third_party, found, &marked);
        let line = |p: &Package| found.packages.iter().position(|q| q.path == p.path).map(|i| lines[i].clone()).unwrap_or_default();
        let p = by_name(&found.packages, name, |p| if p.folder.is_empty() { p.path.display().to_string() } else { p.folder.to_lowercase() }, line)?;
        if marked.contains(&p.path) {
            continue;
        }
        // of one app only one version can be installed
        if let Some(q) = found.packages.iter().find(|q| marked.contains(&q.path) && third_party::same_folder(&q.folder, &p.folder)) {
            return Err((FAILED, format!("More than one {} package matches \"{}\":\n  {}\n  {}", others::KIND, p.name, q.title(), p.title())));
        }
        marked.push(p.path.clone());
    }
    Ok(found.packages.iter().filter(|p| marked.contains(&p.path)).cloned().collect())
}

fn install_others(toolkit: &Toolkit, row: &Row, id: &Identity, args: &Args) -> Result<(), Stop> {
    let found = toolkit.folder.lock().unwrap().others.clone();
    let picks = chosen_others(id, &found, args)?;
    say(&format!("{}: {}", name_of(id), picks.iter().map(Package::title).collect::<Vec<_>>().join(", ")));
    let (ask, text, _) = others::question(&picks, &id.third_party, &found);
    confirm(args, &ask, &text)?;
    toolkit.start_others_install(row, id, picks, false);
    follow_others(toolkit, row, &found)
}

fn remove_others(toolkit: &Toolkit, row: &Row, id: &Identity, args: &Args) -> Result<(), Stop> {
    let found = toolkit.folder.lock().unwrap().others.clone();
    let apps = id.third_party.removable();
    if apps.is_empty() {
        return Err((FAILED, others::card_text(&id.third_party, &found)));
    }
    let mut picks: Vec<Installed> = Vec::new();
    for name in &args.names {
        let line = |a: &Installed| others::remove_lines(std::slice::from_ref(a), &[]).remove(0);
        let one = by_name(&apps, name, |a| a.folder.clone(), line)?;
        if !picks.contains(one) {
            picks.push(one.clone());
        }
    }
    say(&format!("{}: {}", name_of(id), picks.iter().map(Installed::title).collect::<Vec<_>>().join(", ")));
    let (ask, text) = others::remove_question(&picks);
    confirm(args, &ask, &text)?;
    toolkit.start_others_remove(row, id, picks);
    follow_others(toolkit, row, &found)
}

/// Follows the card "3rd party packages" until its work is over.
fn follow_others(toolkit: &Toolkit, row: &Row, found: &package::Others) -> Result<(), Stop> {
    let mut progress = Progress::default();
    loop {
        match &*toolkit.others.lock().unwrap() {
            OthersWork::Running { text, part, .. } => progress.say(text, Some(*part)),
            OthersWork::Done { tone, text } => return ended((*tone == Tone::Good, text.clone())),
            _ => break,
        }
        cannot_stop();
        pause();
    }
    // the card says it from what the radio has now
    let (_, now) = read(toolkit, row.radio.address)?;
    Err((FAILED, others::card_text(&now.third_party, found)))
}

fn install_firmware(toolkit: &Toolkit, row: &Row, id: &Identity, file: Option<PathBuf>, args: &Args) -> Result<(), Stop> {
    let path = match file {
        Some(f) => f,
        None => {
            let lines = firmware_lines(id, &listed(toolkit).1);
            choose(&lines, args.select.as_deref(), "Firmware")?.path.clone()
        }
    };
    toolkit.open_firmware(path);
    loop {
        match &*toolkit.firmware.lock().unwrap() {
            Fw::Checking(_) => {}
            Fw::Bad(name, why) => return Err((FAILED, format!("{}: {}", name, why))),
            Fw::Good(image) => {
                say(&format!("{}: from {} to {}", name_of(id), id.firmware.trim(), image.version));
                // said for a dry run too
                image.fits(id).and_then(|()| image.room_on(&id.flash)).map_err(|why| (FAILED, why))?;
                break;
            }
            Fw::None => return Err((FAILED, String::new())),
        }
        pause();
    }
    confirm(args, "", "")?;
    if fake_radio_file().is_some() {
        return Err((FAILED, String::new()));
    }
    // a file left on the radio by an earlier run is taken off first
    if !id.firmware_file.is_empty() {
        firmware::take_off(row.radio.address, &row.password).map_err(|why| (FAILED, why))?;
    }
    toolkit.take_opened(row, id);
    let mut progress = Progress::default();
    loop {
        if let FwSend::Failed(why) = &*toolkit.fw_send.lock().unwrap() {
            return Err((FAILED, why.clone()));
        }
        let stop = {
            let offer = toolkit.offer.lock().unwrap();
            let Some(o) = offer.as_ref() else {
                return Err((FAILED, "Stopped.".to_string()));
            };
            if let Some(result) = &o.result {
                return ended(result.clone());
            }
            let (text, _, part, stop) = offer_words(o);
            if !o.running() {
                return Err((FAILED, text));
            }
            progress.say(&text, part);
            stop
        };
        // the radio installs by itself once it has the file: then there is nothing to stop
        if stop.is_empty() {
            cannot_stop();
        } else if STOP.swap(false, Ordering::SeqCst) {
            toolkit.stop_firmware();
        }
        pause();
    }
}

/// Follows a backup or a restore until it is over; Ctrl+C stops a backup.
fn follow_backup(toolkit: &Toolkit) -> Result<(), Stop> {
    let mut progress = Progress::default();
    loop {
        let restoring = match &*toolkit.backup.lock().unwrap() {
            BackupWork::Running { text, part, restore } => {
                progress.say(text, Some(*part));
                *restore
            }
            BackupWork::Done { good, text } => return ended((*good, text.clone())),
            BackupWork::Idle => return Err((FAILED, "Stopped.".to_string())),
        };
        if restoring {
            cannot_stop();
        } else if STOP.swap(false, Ordering::SeqCst) {
            say("Stopping.");
            toolkit.stop_backup.store(true, Ordering::SeqCst);
        }
        pause();
    }
}

fn backup(toolkit: &Toolkit, row: &Row, id: &Identity) -> Result<(), Stop> {
    toolkit.start_backup(row, id);
    follow_backup(toolkit)
}

fn restore(toolkit: &mut Toolkit, row: &Row, id: &Identity, args: &Args) -> Result<(), Stop> {
    let list = toolkit.backups_of(&id.hardware_address);
    let one = match &args.backup {
        None => list.first(),
        Some(name) => list.iter().find(|s| s.when == *name),
    };
    let Some(one) = one else {
        let names = list.iter().map(|s| format!("\n  {}", s.when)).collect::<String>();
        return Err((FAILED, if list.is_empty() { "No backup yet.".to_string() } else { format!("There is no backup with that name. Available:{}", names) }));
    };
    let p = args.parts;
    let parts = [(p.firmware, "firmware"), (p.settings, "settings"), (p.apps, "apps")].into_iter().filter(|(on, _)| *on).map(|(_, n)| n).collect::<Vec<_>>().join(", ");
    confirm(args, &format!("Restore {}? Backup {} ({}).", name_of(id), one.when, parts), "The radio restarts when it is done.")?;
    toolkit.start_restore(row, id, one.folder.clone(), short_when(&one.when), p);
    follow_backup(toolkit)
}

fn restart(toolkit: &Toolkit, row: &Row, id: &Identity, args: &Args) -> Result<(), Stop> {
    confirm(args, &format!("Restart {}?", name_of(id)), "The radio will restart.")?;
    toolkit.start_plain_restart(row, id);
    say("Restarting the radio.");
    loop {
        match toolkit.restarts.lock().unwrap().get(&row.radio.address) {
            Some(None) => {}
            Some(Some(why)) => return Err((FAILED, why.clone())),
            None => break,
        }
        cannot_stop();
        pause();
    }
    say("The radio is back.");
    Ok(())
}

/// The terminal the program was started from, and its Ctrl+C.
mod terminal {
    use super::STOP;
    use std::sync::atomic::Ordering;

    #[cfg(windows)]
    pub fn attach() {
        use std::ffi::c_void;
        #[link(name = "kernel32")]
        extern "system" {
            fn AttachConsole(process: u32) -> i32;
            fn SetConsoleCtrlHandler(handler: Option<unsafe extern "system" fn(u32) -> i32>, add: i32) -> i32;
            fn GetStdHandle(which: u32) -> *mut c_void;
            fn GetFileType(handle: *mut c_void) -> u32;
        }
        /// Ctrl+C and Ctrl+Break; closing the terminal ends the program as always.
        unsafe extern "system" fn pressed(event: u32) -> i32 {
            if event > 1 {
                return 0;
            }
            STOP.store(true, Ordering::SeqCst);
            1
        }
        const PARENT: u32 = u32::MAX;
        const OUTPUT: u32 = -11i32 as u32;
        // a program with a window is given no terminal by Windows: it takes the one it was started from. Output that
        // was sent to a file or another program stays there.
        let unset = || unsafe { GetFileType(GetStdHandle(OUTPUT)) == 0 };
        let own = unset();
        unsafe {
            AttachConsole(PARENT);
            SetConsoleCtrlHandler(Some(pressed), 1);
        }
        if own && !unset() {
            // the terminal has written its prompt already
            super::say("");
        }
    }

    #[cfg(unix)]
    pub fn attach() {
        extern "C" {
            fn signal(number: i32, handler: extern "C" fn(i32)) -> usize;
        }
        extern "C" fn pressed(_: i32) {
            STOP.store(true, Ordering::SeqCst);
        }
        const INTERRUPT: i32 = 2;
        unsafe {
            signal(INTERRUPT, pressed);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(line: &str) -> Result<Args, String> {
        parse(&line.split_whitespace().map(str::to_string).collect::<Vec<_>>())
    }

    #[test]
    fn commands_and_options() {
        let a = args("install wifi --radio 192.168.1.85 --file x.zip --yes").unwrap();
        assert_eq!((a.command, a.radio, a.file, a.yes), (Command::Install(Slot::Package(Kind::Wifi)), Some(Ipv4Addr::new(192, 168, 1, 85)), Some(PathBuf::from("x.zip")), true));
        let a = args("--radio=192.168.1.85 INSTALL firmware --select=r17160 --dry-run").unwrap();
        assert_eq!((a.command, a.select.as_deref(), a.dry_run, a.yes), (Command::Install(Slot::Firmware), Some("r17160"), true, false));
        assert_eq!(args("list").unwrap().command, Command::List);
        assert_eq!(args("/?").unwrap().command, Command::Help);
        assert_eq!(args("status --help").unwrap().command, Command::Help);
        assert_eq!(args("--version").unwrap().command, Command::Version);
        let a = args("restore --radio 10.0.0.2 --parts settings,apps").unwrap();
        assert_eq!(a.parts, radiolink::restore::Parts { firmware: false, settings: true, apps: true });
    }

    #[test]
    fn mistakes_are_refused() {
        for (line, why) in [
            ("--yes", "No command was given."),
            ("status", "--radio is required."),
            ("status --radio 192.168.1", "Not an address: 192.168.1"),
            ("status --radio", "--radio needs a value."),
            ("install --radio 10.0.0.2", "install needs one of: wifi, firmware, kernel, apps, 3rd-party."),
            ("remove --radio 10.0.0.2", "remove needs one of: wifi, apps, 3rd-party."),
            ("install 3rd-party --radio 10.0.0.2", "install 3rd-party needs the name of a package."),
            ("remove 3rd-party --radio 10.0.0.2", "remove 3rd-party needs the name of a package."),
            ("install 3rd-party timer", "--radio is required."),
            ("install 3rd-party timer --radio 10.0.0.2 --file x.zip", "--file cannot be used with a name."),
            ("install 3rd-party timer --radio 10.0.0.2 --select 1.0", "--select cannot be used with install 3rd-party."),
            ("remove 3rd-party timer --radio 10.0.0.2 --file x.zip", "--file cannot be used with remove 3rd-party."),
            ("install apps timer --radio 10.0.0.2", "Unknown command: install apps timer"),
            ("install clock --radio 10.0.0.2", "Cannot install: clock"),
            ("remove kernel --radio 10.0.0.2", "Cannot remove: kernel"),
            ("explode --radio 10.0.0.2", "Unknown command: explode"),
            ("status --radio 10.0.0.2 --force", "Unknown option: --force"),
            ("status --radio 10.0.0.2 --file x.zip", "--file cannot be used with status."),
            ("remove wifi --radio 10.0.0.2 --delete-stations", "--delete-stations cannot be used with remove wifi."),
            ("restore --radio 10.0.0.2 --parts kernel", "Unknown part: kernel"),
            ("restart --radio 10.0.0.2 --yes=no", "--yes takes no value."),
            ("list --radio 10.0.0.2", "--radio cannot be used with list."),
        ] {
            assert_eq!(args(line).unwrap_err(), why, "{line}");
        }
    }

    #[test]
    fn packages_of_other_makers_are_named() {
        let a = quoted(&["install", "3rd-party", "Night Light", "--radio", "10.0.0.2", "Sleep Sounds 2.0.0", "--yes"]).unwrap();
        assert_eq!((a.command, a.names, a.yes), (Command::InstallOthers, vec!["Night Light".to_string(), "Sleep Sounds 2.0.0".to_string()], true));
        let a = quoted(&["REMOVE", "3RD-PARTY", "dlna", "--radio=10.0.0.2", "--dry-run"]).unwrap();
        assert_eq!((a.command, a.names, a.dry_run), (Command::RemoveOthers, vec!["dlna".to_string()], true));
        assert_eq!(quoted(&["install", "3rd-party", "--file", "x.zip", "--radio", "10.0.0.2"]).unwrap().names, Vec::<String>::new());

        // a radio with one app, a folder with four packages of three apps, one of them for a newer Toolkit
        let pack = |folder: &str, name: &str, version: &str| Package { path: PathBuf::from(format!("{folder}{version}.zip")), folder: folder.into(), name: name.into(), version: version.into(), author: "A".into(), kb: 100, verdict: radiolink::third_party::Verdict::Good };
        let mut late = pack("NightLight", "Night Light", "1.2.0");
        late.verdict = radiolink::third_party::Verdict::NeedsToolkit("1.1.90".into());
        let mut found = package::Others { packages: vec![pack("NightLight", "Night Light", "1.1.0"), late, pack("NightClock", "Night Clock", "2.0.0"), pack("Night", "Night", "1.0.0")], apps_names: vec![] };
        third_party::sort(&mut found.packages);
        let mut id = Identity { third_party: third_party::OnRadio::from_lines("third.on=yes\nthird.apps=Standalone Radio Apps 1.0.21 for x\nthird.tree=yes\nthird.free=26400\n"), ..Identity::default() };
        let choose = |id: &Identity, names: &[&str]| chosen_others(id, &found, &Args { names: names.iter().map(|n| n.to_string()).collect(), ..quoted(&["remove", "3rd-party", "x", "--radio", "10.0.0.2"]).unwrap() }).map(|p| p.iter().map(|p| p.title()).collect::<Vec<_>>()).map_err(|e| e.1);
        // the newest that can be installed; a part of the name; the whole name of one that is a part of others; a version
        assert_eq!(choose(&id, &["night light"]).unwrap(), ["Night Light 1.1.0"]);
        assert_eq!(choose(&id, &["clock", "light"]).unwrap(), ["Night Clock 2.0.0", "Night Light 1.1.0"]);
        assert_eq!(choose(&id, &["night"]).unwrap(), ["Night 1.0.0"]);
        assert_eq!(choose(&id, &["night light 1.2"]).unwrap_err(), "Night Light 1.2.0: needs Toolkit 1.1.90 or newer.");
        assert_eq!(choose(&id, &["nigh"]).unwrap_err(), "More than one 3rd party package matches \"nigh\":\n  Night 1.0.0\n  Night Clock 2.0.0\n  Night Light 1.2.0\n  Night Light 1.1.0");
        assert!(choose(&id, &["dlna"]).unwrap_err().starts_with("No 3rd party package matches \"dlna\". Available:\n  Night 1.0.0\n"));
        // the third does not fit beside the other two
        assert_eq!(choose(&id, &["night", "clock", "light"]).unwrap_err(), "Night Light 1.2.0: needs Toolkit 1.1.90 or newer.\nNight Light 1.1.0: not enough space.");
        id.third_party.on = false;
        assert_eq!(choose(&id, &["clock"]).unwrap_err(), "Night Clock 2.0.0: requires the Apps package.");
    }

    fn quoted(a: &[&str]) -> Result<Args, String> {
        parse(&a.iter().map(|s| s.to_string()).collect::<Vec<_>>())
    }

    /// A name that is empty (a script's variable that is not set) names nothing, and not whatever the radio has.
    #[test]
    fn an_empty_name_is_refused() {
        for (names, what) in [(&[""][..], "remove"), (&["  "], "remove"), (&["Night Light", ""], "remove"), (&["", "Night Light"], "install")] {
            let line = [&[what, "3rd-party"], names, &["--radio", "10.0.0.2", "--yes"]].concat();
            assert_eq!(quoted(&line).unwrap_err(), format!("{what} 3rd-party needs the name of a package."), "{line:?}");
        }
        assert_eq!(quoted(&["install", "3rd-party", "", "--file", "x.zip", "--radio", "10.0.0.2"]).unwrap_err(), "install 3rd-party needs the name of a package.");
    }

    #[test]
    fn two_packages_of_one_app_are_refused() {
        let pack = |name: &str, version: &str, author: &str| {
            let folder = name.replace(' ', "");
            Package { path: PathBuf::from(format!("{folder}{version}{author}.zip")), folder, name: name.into(), version: version.into(), author: author.into(), kb: 100, verdict: third_party::Verdict::Good }
        };
        let mut found = package::Others { packages: vec![pack("DLNA Renderer", "1.0.1", "A"), pack("DLNA Renderer", "1.0.2", "A"), pack("Night Light", "1.1.0", "B"), pack("Night Light", "3.0.0", "C")], apps_names: vec![] };
        third_party::sort(&mut found.packages);
        let mut id = Identity { third_party: third_party::OnRadio::from_lines("third.on=yes\nthird.apps=Standalone Radio Apps 1.0.21 for x\nthird.tree=yes\nthird.free=40000\n"), ..Identity::default() };
        let choose = |id: &Identity, names: &[&str]| {
            let args = quoted(&[&["install", "3rd-party"], names, &["--radio", "10.0.0.2"]].concat()).unwrap();
            chosen_others(id, &found, &args).map(|p| p.iter().map(|p| format!("{} by {}", p.title(), p.author)).collect::<Vec<_>>())
        };
        // two versions of one app
        assert_eq!(choose(&id, &["DLNA Renderer 1.0.1", "DLNA Renderer 1.0.2"]), Err((FAILED, "More than one 3rd party package matches \"DLNA Renderer\":\n  DLNA Renderer 1.0.1\n  DLNA Renderer 1.0.2".to_string())));
        assert_eq!(choose(&id, &["dlna", "DLNA Renderer 1.0.2"]).unwrap(), ["DLNA Renderer 1.0.2 by A"]);
        // two makers' packages for one app folder: the version tells them apart, and so does what the radio has
        assert_eq!(choose(&id, &["Night Light"]), Err((FAILED, "Available: Night Light 3.0.0 (C), Night Light 1.1.0 (B)".to_string())));
        assert_eq!(choose(&id, &["night light 1.1.0 (b)"]).unwrap(), ["Night Light 1.1.0 by B"]);
        assert_eq!(choose(&id, &["Night Light 1.1.0"]).unwrap(), ["Night Light 1.1.0 by B"]);
        id.third_party = third_party::OnRadio::from_lines("third.on=yes\nthird.apps=Standalone Radio Apps 1.0.21 for x\nthird.tree=yes\nthird.free=40000\nthird.app=NightLight yes 100\nthird.of.name=Night Light\nthird.of.version=1.0.0\nthird.of.author=B\n");
        assert_eq!(choose(&id, &["Night Light"]).unwrap(), ["Night Light 1.1.0 by B"]);
        // the name as it was typed
        assert!(choose(&id, &["Day Light"]).unwrap_err().1.starts_with("No 3rd party package matches \"Day Light\"."));
    }

    /// A zip with one file, not packed.
    fn zip(name: &str, data: &[u8]) -> Vec<u8> {
        let crc = !data.iter().fold(!0u32, |c, b| (0..8).fold(c ^ u32::from(*b), |c, _| if c & 1 == 1 { c >> 1 ^ 0xEDB8_8320 } else { c >> 1 }));
        let size = data.len() as u32;
        let sizes = [&crc.to_le_bytes()[..], &size.to_le_bytes(), &size.to_le_bytes(), &(name.len() as u16).to_le_bytes()].concat();
        let file = [b"PK\x03\x04\x14\0\0\x08\0\0\0\0\0\0", &sizes[..], b"\0\0", name.as_bytes(), data].concat();
        let list = [b"PK\x01\x02\x14\0\x14\0\0\x08\0\0\0\0\0\0", &sizes[..], &[0; 16], name.as_bytes()].concat();
        let (at, long) = (file.len() as u32, list.len() as u32);
        [&file[..], &list, b"PK\x05\x06\0\0\0\0\x01\0\x01\0", &long.to_le_bytes(), &at.to_le_bytes(), b"\0\0"].concat()
    }

    /// A file of another kind is said to be one; before anything is asked of the radio.
    #[test]
    fn a_file_of_another_kind() {
        let folder = others::window_tests::own_data_folder().join("files");
        std::fs::create_dir_all(&folder).unwrap();
        let said = |file: &str, data: &[u8]| {
            let path = folder.join(file);
            std::fs::write(&path, data).unwrap();
            let args = quoted(&["install", "apps", "--file", path.to_str().unwrap(), "--radio", "127.78.9.9"]).unwrap();
            on_radio(Toolkit::with(&egui::Context::default()), &args).unwrap_err().1.replace(&path.display().to_string(), file)
        };
        let ini = b"[package]\nkind = 3rd party\nname = Night Light\nversion = 1.1.0\nauthor = A\ntoolkit = 1.1.80\n";
        assert_eq!(said("NightLight_1.1.0.zip", &zip("p/package.ini", ini)), "NightLight_1.1.0.zip is not a Apps package.");
        assert_eq!(said("nothing.zip", b"hello"), "Not a package: nothing.zip");
    }

    #[test]
    fn nothing_starts_without_a_yes() {
        let a = args("restart --radio 10.0.0.2").unwrap();
        assert_eq!(confirm(&a, "Restart Radio-1?", "The radio will restart."), Err((CONFIRM, "Restart Radio-1? The radio will restart.\nTo confirm, add --yes.".to_string())));
        // nothing to ask: as in the window, it starts
        assert_eq!(confirm(&a, "", ""), Ok(()));
        assert_eq!(confirm(&args("restart --radio 10.0.0.2 --yes").unwrap(), "Restart?", ""), Ok(()));
        // a dry run wins over a yes
        assert_eq!(confirm(&args("restart --radio 10.0.0.2 --yes --dry-run").unwrap(), "", ""), Err((0, "Nothing was changed.".to_string())));
    }

    #[test]
    fn a_package_is_selected_by_part_of_its_name() {
        let line = |name: &str, newest: bool, selectable: bool| Line { name: name.to_string(), newest, selectable, note: if selectable { String::new() } else { "needs Toolkit 9.0.0 or newer".to_string() }, ..Line::default() };
        let lines = [line("Apps 2.0.0", false, false), line("Community Firmware 9.0.2 r17164", true, true), line("Community Firmware 9.0.2 r17160", false, true)];
        assert_eq!(choose(&lines, None, "Firmware").unwrap().name, "Community Firmware 9.0.2 r17164");
        assert_eq!(choose(&lines, Some("R17160"), "Firmware").unwrap().name, "Community Firmware 9.0.2 r17160");
        assert!(choose(&lines, Some("9.0.2"), "Firmware").unwrap_err().1.starts_with("More than one"));
        assert!(choose(&lines, Some("r1"), "Firmware").is_err());
        assert!(choose(&lines, Some("r9"), "Firmware").unwrap_err().1.starts_with("No Firmware package matches"));
        assert_eq!(choose(&lines, Some("2.0.0"), "Apps").unwrap_err().1, "Apps 2.0.0 needs Toolkit 9.0.0 or newer.");
        assert_eq!(choose(&[], None, "Apps").unwrap_err().0, FAILED);
    }

    #[test]
    fn progress_is_a_line_for_each_step_and_tenth() {
        let mut p = Progress::default();
        assert_eq!(p.line("Reading part 1 of 9.\n1.2 MB\n", Some(0.01)).as_deref(), Some("  1%  Reading part 1 of 9.  1.2 MB"));
        assert_eq!(p.line("Reading part 1 of 9.\n1.9 MB\n", Some(0.05)), None);
        assert!(p.line("Reading part 2 of 9.", Some(0.12)).is_some());
        assert!(p.line("Verifying part 2 of 9.", Some(0.12)).is_some());
        assert_eq!(p.line("Stopping.", None).as_deref(), Some("Stopping."));
        assert_eq!(p.line("Stopping.", None), None);
    }

    #[test]
    fn a_table_lines_up() {
        let t = [vec!["Name".to_string(), "Radio-1".to_string()], vec!["Hardware version".to_string(), "5".to_string()]];
        assert_eq!(columns(&t), ["Name              Radio-1", "Hardware version  5"]);
    }
}
