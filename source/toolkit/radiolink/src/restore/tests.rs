// restore/tests.rs - Restore against a radio made in memory: its flash volumes (with the room UBI counts in blocks, and the system volume in use until a restart), its two stores as files, and a connection that can be cut after any change; every case ends with the radio compared with the backup.
use super::*;
use crate::backup::{md5_of, STORE_DIR};
use std::path::PathBuf;

const HW: &str = "00:04:20:2C:B4:B9";
const FW: &str = "9.0.2 r17160";

struct Fake {
    vols: BTreeMap<u32, (String, Vec<u8>)>,
    /// Blocks UBI can give to volumes, all together.
    capacity: u64,
    running_cramfs: u32,
    stores: BTreeMap<String, BTreeMap<String, Vec<u8>>>,
    firmware: String,
    /// The connection is cut right after this change (counted from 1).
    cut_at: Option<usize>,
    changes: usize,
    lost: bool,
    restarts: usize,
    /// The writable layer is mounted at STORE_DIR (the second mount); a restart lets go of it.
    store_open: bool,
    /// So many times a volume is refused to be removed, though nothing uses it.
    refuse_rmvol: usize,
    /// The radio does not come back after its next restart (it does start).
    away: bool,
    /// A firmware update is writing its volumes.
    updating: bool,
    /// The apps volume is there and not mounted, as after another firmware; a restart with the backup's firmware mounts it.
    apps_off: bool,
    /// The firmware cannot mount it.
    no_mount: bool,
}

fn blocks(n: usize) -> u64 {
    (n as u64).div_ceil(LEB)
}

fn tar_of(files: &BTreeMap<String, Vec<u8>>) -> Vec<u8> {
    let list: Vec<(&str, &[u8])> = files.iter().map(|(p, d)| (p.as_str(), d.as_slice())).collect();
    crate::tar::write(&[], &list)
}

/// The paths of an "rm -f -- './a' './b'" command, quotes undone.
fn quoted(args: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut inside = false;
    let b = args.as_bytes();
    let mut i = 0;
    while i < b.len() {
        let c = b[i] as char;
        if inside {
            if c == '\'' {
                inside = false;
            } else {
                cur.push(c);
            }
        } else if c == '\'' {
            inside = true;
        } else if c == '\\' && i + 1 < b.len() {
            cur.push(b[i + 1] as char);
            i += 1;
        } else if c == ' ' {
            if !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
            }
        }
        i += 1;
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out.into_iter().map(|p| p.trim_start_matches("./").to_string()).collect()
}

impl Fake {
    fn avail(&self) -> u64 {
        self.capacity - self.vols.values().map(|(_, d)| blocks(d.len())).sum::<u64>()
    }

    fn id(&self, name: &str) -> Option<u32> {
        self.vols.iter().find(|(_, (n, _))| n == name).map(|(i, _)| *i)
    }

    fn vol(&self, name: &str) -> Vec<u8> {
        self.vols[&self.id(name).unwrap()].1.clone()
    }

    fn names(&self) -> Vec<String> {
        let mut n: Vec<String> = self.vols.values().map(|(n, _)| n.clone()).collect();
        n.sort();
        n
    }

    fn change(&mut self) -> Result<(), LinkError> {
        self.changes += 1;
        if self.cut_at == Some(self.changes) {
            self.lost = true;
            return Err(LinkError::Other("Channel send error".to_string()));
        }
        Ok(())
    }

    fn answer(&mut self, command: &str, input: Option<&[u8]>) -> Result<(Option<u32>, Vec<u8>), LinkError> {
        let ok = |s: String| Ok((Some(0), s.into_bytes()));
        if command == STATE {
            let mut s = format!("cmdline=console=ttymxc0 root=ubi0:cramfs\navail={}\n", self.avail());
            for (i, (n, d)) in &self.vols {
                s.push_str(&format!("vol {i} {n} {}\n", d.len()));
            }
            for m in self.stores.keys().filter(|m| m.as_str() != STORE_DIR && !(self.apps_off && m.as_str() == "/mnt/sbdata")) {
                s.push_str(&format!("mounted {m}\n"));
            }
            s.push_str(&format!("firmware={}\n", self.firmware));
            return ok(s);
        }
        let summed = command.strip_prefix("( while :; do echo .; sleep 5; done ) & T=$!; S=`{ ").and_then(|c| c.strip_suffix("; } | md5sum | cut -c1-32`; kill $T 2>/dev/null; wait $T 2>/dev/null; echo; echo \"md5=$S\""));
        if let Some(inner) = summed {
            let (_, bytes) = self.answer(inner, None)?;
            return ok(format!(".\n.\n\nmd5={}\n", md5_of(&bytes)));
        }
        for i in self.vols.keys().copied().collect::<Vec<_>>() {
            if command == volume_command(&i.to_string()) {
                return Ok((Some(0), self.vols[&i].1.clone()));
            }
        }
        if command == MOUNT_APPS {
            assert!(self.apps_off, "mounted twice");
            self.apps_off = self.no_mount;
            return Ok((Some(self.no_mount as u32), Vec::new()));
        }
        if command == UNMOUNT_APPS {
            assert!(!self.apps_off, "unmounted twice");
            self.apps_off = true;
            return ok(String::new());
        }
        assert!(!(self.apps_off && command.contains("/mnt/sbdata")), "the apps volume is not mounted: {command}");
        if command == crate::backup::open_store_command() {
            self.store_open = true;
            return ok(String::new());
        }
        if command == crate::backup::close_store_command() {
            self.store_open = false;
            return ok(String::new());
        }
        for m in self.stores.keys().cloned().collect::<Vec<_>>() {
            if m == STORE_DIR && !self.store_open && command.contains(STORE_DIR) {
                return Ok((Some(1), b"No such file or directory".to_vec()));
            }
            let files = self.stores[&m].clone();
            if command == tar_command(&m) {
                return Ok((Some(0), tar_of(&files)));
            }
            if command == list_command(&m) {
                return ok(files.keys().map(|p| format!("./{p}\n")).collect());
            }
            if command == sums_command(&m) {
                return ok(files.iter().map(|(p, d)| format!("{}  ./{p}\n", md5_of(d))).collect());
            }
            if let Some(args) = command.strip_prefix(&format!("cd {m} && rm -f -- ")) {
                for p in quoted(args) {
                    self.stores.get_mut(&m).unwrap().remove(&p);
                }
                self.change()?;
                return ok(String::new());
            }
            if command == untar_command(&m) {
                for e in crate::tar::read(input.unwrap()).unwrap() {
                    if e.kind == crate::tar::Kind::File {
                        self.stores.get_mut(&m).unwrap().insert(e.path, e.data);
                    }
                }
                self.change()?;
                return ok(String::new());
            }
        }
        if let Some(rest) = command.strip_prefix(&format!("{UBI}/ubimkvol /dev/ubi0 -N ")) {
            let (name, bytes) = rest.split_once(" -s ").unwrap();
            let bytes: usize = bytes.parse().unwrap();
            if blocks(bytes) > self.avail() || self.id(name).is_some() {
                return Ok((Some(1), b"no room".to_vec()));
            }
            let id = (0..).find(|i| !self.vols.contains_key(i)).unwrap();
            self.vols.insert(id, (name.to_string(), vec![0xff; bytes]));
            self.change()?;
            return ok(String::new());
        }
        if let Some(rest) = command.strip_prefix("read mm < /sys/class/ubi/ubi0_") {
            let id: u32 = rest.split('/').next().unwrap().parse().unwrap();
            let data = input.unwrap().to_vec();
            assert_eq!(data.len(), self.vols[&id].1.len(), "a volume is written at its own size");
            self.vols.get_mut(&id).unwrap().1 = data;
            self.change()?;
            return ok(String::new());
        }
        if let Some(rest) = command.strip_prefix(&format!("{UBI}/ubirename /dev/ubi0 ")) {
            let w: Vec<&str> = rest.split_whitespace().collect();
            let ids: Vec<(u32, String)> = w.chunks(2).map(|p| (self.id(p[0]).unwrap(), p[1].to_string())).collect();
            for (id, to) in ids {
                self.vols.get_mut(&id).unwrap().0 = to;
            }
            self.change()?;
            return ok(String::new());
        }
        if let Some(name) = command.strip_prefix(&format!("{UBI}/ubirmvol /dev/ubi0 -N ")) {
            let id = self.id(name).unwrap();
            if id == self.running_cramfs {
                return Ok((Some(1), b"Device or resource busy".to_vec()));
            }
            if self.refuse_rmvol > 0 && self.restarts > 0 {
                self.refuse_rmvol -= 1;
                return Ok((Some(1), b"Device or resource busy".to_vec()));
            }
            self.vols.remove(&id);
            self.change()?;
            return ok(String::new());
        }
        if command == clear_command("") {
            if !self.updating {
                self.vols.retain(|_, (n, _)| !n.ends_with("_upg"));
            }
            return ok(String::new());
        }
        panic!("a command the fake radio does not know: {command}");
    }
}

impl Radio for Fake {
    fn root(&self) -> String {
        String::new()
    }
    async fn exec(&mut self, command: &str, input: Option<&[u8]>, _seconds: u64, _progress: &dyn Fn(usize) -> bool) -> Result<(Option<u32>, Vec<u8>), LinkError> {
        if self.lost {
            return Err(LinkError::Other("not connected".to_string()));
        }
        self.answer(command, input)
    }
    async fn reconnect(&mut self) -> Result<(), LinkError> {
        self.lost = false;
        Ok(())
    }
    async fn restart(&mut self, _step: &dyn Fn(&str, f32)) -> Result<(), LinkError> {
        self.running_cramfs = self.id("cramfs").unwrap();
        self.restarts += 1;
        self.store_open = false;
        self.apps_off = false;
        if std::mem::take(&mut self.away) {
            return Err(LinkError::Other("no answer".to_string()));
        }
        // the radio writes its log again as it starts
        if let Some(s) = self.stores.get_mut(STORE_DIR) {
            if s.contains_key("var/log") {
                s.insert("var/log".to_string(), b"started again".to_vec());
            }
        }
        Ok(())
    }
}

/// The radio as the backup has it.
fn backed_up() -> Fake {
    let mut vols = BTreeMap::new();
    vols.insert(0, ("kernel".to_string(), vec![1u8; 3 * LEB as usize]));
    vols.insert(1, ("cramfs".to_string(), vec![2u8; 10 * LEB as usize]));
    vols.insert(2, ("ubifs".to_string(), vec![3u8; 4 * LEB as usize]));
    vols.insert(3, ("kernel_bak".to_string(), vec![4u8; 3 * LEB as usize]));
    vols.insert(4, ("cramfs_bak".to_string(), vec![5u8; 9 * LEB as usize]));
    vols.insert(5, ("sbdata".to_string(), vec![6u8; 8 * LEB as usize]));
    let mut storage = BTreeMap::new();
    storage.insert("etc/ar6000/VERSION".to_string(), b"2.2.1.380_hf\n".to_vec());
    storage.insert("etc/name with 'quote'".to_string(), b"Radio-2".to_vec());
    storage.insert("var/log".to_string(), b"log".to_vec());
    let mut sbdata = BTreeMap::new();
    sbdata.insert("applets/AirPlay/AirPlayApplet.lua".to_string(), b"airplay".to_vec());
    let mut stores = BTreeMap::new();
    // the real layer (reached through the second mount) and the union's view of /mnt/storage, whose changes stay apart
    stores.insert("/mnt/storage".to_string(), storage.clone());
    stores.insert(STORE_DIR.to_string(), storage);
    stores.insert("/mnt/sbdata".to_string(), sbdata);
    Fake { vols, capacity: 60, running_cramfs: 1, stores, firmware: FW.to_string(), cut_at: None, changes: 0, lost: false, restarts: 0, store_open: false, refuse_rmvol: 0, away: false, updating: false, apps_off: false, no_mount: false }
}

fn work(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("radiolink_restore_{}_{}", name, std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

/// Writes the backup of `radio` as the Backup row does: its volumes, the two stores as tar files, radio.txt and the
/// list. `hw` is the hardware address it records.
fn write_backup(radio: &Fake, dir: &Path, hw: &str) -> PathBuf {
    let b = dir.join("Full Backup").join(hw.replace(':', "")).join("2026-12-04 1012");
    std::fs::create_dir_all(b.join("flash")).unwrap();
    std::fs::create_dir_all(b.join("files")).unwrap();
    let mut list: Vec<(String, Vec<u8>)> = vec![("flash/mtd0_redboot.bin".to_string(), vec![9u8; 100]), ("flash/mtd1_ubi.bin".to_string(), vec![8u8; 100])];
    for (i, (n, d)) in &radio.vols {
        list.push((format!("flash/vol_{i}_{n}.bin"), d.clone()));
    }
    list.push(("files/storage.tar".to_string(), tar_of(&radio.stores[STORE_DIR])));
    list.push(("files/sbdata.tar".to_string(), tar_of(&radio.stores["/mnt/sbdata"])));
    let mut table = String::from("file\tbytes\tmd5\treads\tcommand\n");
    for (f, d) in &list {
        std::fs::write(b.join(f.replace('/', std::path::MAIN_SEPARATOR_STR)), d).unwrap();
        table.push_str(&format!("{f}\t{}\t{}\t1\tcmd\n", d.len(), md5_of(d)));
    }
    std::fs::write(b.join("BACKUP.tsv"), table).unwrap();
    std::fs::write(b.join("radio.txt"), format!("backup\t2026-12-04 1012\nhardware_address\t{hw}\nfirmware\t{FW}\nkernel\t2.6.26.8-rt16 #1 PREEMPT RT\nname\tRadio-2\nwifi_package\t2.2.1.380_hf\napps_package\t\napps\tAirPlay\n")).unwrap();
    b
}

/// The radio after the backup: another kernel and system, a setting changed, files added, a kernel package's volume.
fn changed_since(radio: &Fake) -> Fake {
    let mut r = Fake { vols: radio.vols.clone(), stores: radio.stores.clone(), firmware: radio.firmware.clone(), ..backed_up() };
    r.vols.get_mut(&0).unwrap().1 = vec![7u8; 3 * LEB as usize];
    r.vols.get_mut(&1).unwrap().1 = vec![8u8; 10 * LEB as usize];
    r.vols.insert(6, ("kernel_prev".to_string(), vec![1u8; 3 * LEB as usize]));
    let s = r.stores.get_mut(STORE_DIR).unwrap();
    s.insert("etc/ar6000/VERSION".to_string(), b"2.2.1.381_hf\n".to_vec());
    s.insert("etc/new setting".to_string(), b"new".to_vec());
    r.stores.get_mut("/mnt/sbdata").unwrap().insert("applets/Other/OtherApplet.lua".to_string(), b"other".to_vec());
    // what the radio's view of /mnt/storage shows to start with: the layer
    let layer = r.stores[STORE_DIR].clone();
    r.stores.insert("/mnt/storage".to_string(), layer);
    r
}

fn go(radio: &mut Fake, backup: &Path, parts: Parts, pc: &Path) -> Result<String, String> {
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    runtime.block_on(restore_on(radio, backup, HW, parts, pc, &|_, _| {}))
}

/// The radio holds what the backup holds: the kernel, the system, both stores (the log aside); the backup firmware
/// untouched; the previous kernel gone; nothing of Restore's own left.
fn same_as(radio: &Fake, was: &Fake) {
    assert_eq!(radio.vol("kernel"), was.vol("kernel"));
    assert_eq!(radio.vol("cramfs"), was.vol("cramfs"));
    assert_eq!(radio.vol("kernel_bak"), was.vol("kernel_bak"));
    assert_eq!(radio.vol("cramfs_bak"), was.vol("cramfs_bak"));
    assert_eq!(radio.names(), ["cramfs", "cramfs_bak", "kernel", "kernel_bak", "sbdata", "ubifs"]);
    let mut storage = radio.stores[STORE_DIR].clone();
    storage.insert("var/log".to_string(), b"log".to_vec());
    assert_eq!(storage, was.stores[STORE_DIR]);
    assert_eq!(radio.stores["/mnt/sbdata"], was.stores["/mnt/sbdata"]);
}

#[test]
fn everything_goes_back() {
    let dir = work("all");
    let was = backed_up();
    let backup = write_backup(&was, &dir, HW);
    let mut radio = changed_since(&was);
    let pc = dir.join("Changes").join("Restore").join("one");
    let report = go(&mut radio, &backup, Parts::ALL, &pc).unwrap();
    same_as(&radio, &was);
    assert_eq!(radio.restarts, 1);
    assert!(report.starts_with("Put back: kernel, system, settings, apps."), "{report}");
    assert!(report.contains("2 files the backup did not have were removed") && report.contains("1 file changed again as the radio started"), "{report}");
    // what the radio had before is on this PC
    let before = crate::tar::read(&std::fs::read(pc.join("storage.tar")).unwrap()).unwrap();
    assert!(before.iter().any(|e| e.path == "etc/new setting"));
    assert!(pc.join("sbdata.tar").is_file());
    // a second Restore finds nothing to write in the firmware
    let again = go(&mut radio, &backup, Parts::ALL, &dir.join("two")).unwrap();
    assert!(again.contains("The firmware was already the backup's."), "{again}");
    same_as(&radio, &was);
    let _ = std::fs::remove_dir_all(&dir);
}

/// What the row hears during a restore of everything: each part by its number, copied first and sent after, the bytes of
/// all parts together, and a bar that never goes back.
#[test]
fn the_row_hears_of_every_part() {
    let dir = work("heard");
    let was = backed_up();
    let backup = write_backup(&was, &dir, HW);
    let mut radio = changed_since(&was);
    let said = std::cell::RefCell::new(Vec::<(String, f32)>::new());
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    runtime.block_on(restore_on(&mut radio, &backup, HW, Parts::ALL, &dir.join("one"), &|words, part| said.borrow_mut().push((words.to_string(), part)))).unwrap();
    let said = said.into_inner();
    let mut firsts: Vec<&str> = said.iter().map(|(w, _)| w.lines().next().unwrap()).collect();
    firsts.dedup();
    assert_eq!(
        firsts[firsts.iter().position(|f| f.starts_with("Copying")).unwrap()..],
        [
            "Copying the radio's settings to this PC first",
            "Verifying the settings",
            "Copying the radio's apps to this PC first",
            "Verifying the apps",
            "Writing the kernel (part 1 of 4)",
            "Verifying the kernel (part 1 of 4)",
            "Writing the system (part 2 of 4)",
            "Verifying the system (part 2 of 4)",
            "Writing the settings (part 3 of 4)",
            "Writing the apps (part 4 of 4)",
            "The radio is restarting.",
            "Comparing the radio with the backup.",
        ]
    );
    // the counted lines have four lines, a step's sentence the time gone under it
    for (words, _) in &said {
        let lines: Vec<&str> = words.lines().collect();
        if lines[0].ends_with('.') {
            assert!(lines.len() == 2 && lines[1].starts_with("elapsed: "), "{words}");
        } else {
            assert!(lines.len() == 4 && (lines[1].starts_with("sent ") || lines[1].starts_with("received ")) && lines[3].contains("remaining: "), "{words}");
        }
    }
    assert!(said.windows(2).all(|w| w[0].1 <= w[1].1), "the bar went back");
    // with the settings alone there is one part
    let mut radio = changed_since(&was);
    let said = std::cell::RefCell::new(Vec::<String>::new());
    runtime.block_on(restore_on(&mut radio, &backup, HW, Parts { firmware: false, settings: true, apps: false }, &dir.join("two"), &|words, _| said.borrow_mut().push(words.to_string()))).unwrap();
    assert!(said.borrow().iter().any(|w| w.starts_with("Writing the settings (part 1 of 1)")) && !said.borrow().iter().any(|w| w.contains("apps")));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_cut_at_any_change_is_finished_by_pressing_again() {
    let dir = work("cut");
    let was = backed_up();
    let backup = write_backup(&was, &dir, HW);
    let mut whole = changed_since(&was);
    go(&mut whole, &backup, Parts::ALL, &dir.join("whole")).unwrap();
    let changes = whole.changes;
    assert!(changes >= 10, "{changes}");
    for k in 1..=changes {
        let mut radio = changed_since(&was);
        radio.cut_at = Some(k);
        let why = go(&mut radio, &backup, Parts::ALL, &dir.join(format!("cut{k}"))).unwrap_err();
        assert!(why.contains("Press Restore again") || why.contains("lost"), "cut {k}: {why}");
        // the radio still starts: a volume named kernel and one named cramfs are always there
        assert!(radio.id("kernel").is_some() && radio.id("cramfs").is_some(), "cut {k}");
        radio.cut_at = None;
        radio.lost = false;
        go(&mut radio, &backup, Parts::ALL, &dir.join(format!("again{k}"))).unwrap_or_else(|e| panic!("cut {k}, again: {e}"));
        same_as(&radio, &was);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// The replaced system is gone after the restart also when the flash refuses twice, and a Restore that lost the radio at
/// its restart leaves it: the command that runs before an install names it, and nothing else on the flash.
#[test]
fn the_replaced_system_does_not_stay() {
    let dir = work("stays");
    let was = backed_up();
    let backup = write_backup(&was, &dir, HW);
    let mut radio = changed_since(&was);
    radio.refuse_rmvol = 2;
    go(&mut radio, &backup, Parts::ALL, &dir.join("one")).unwrap();
    assert_eq!(radio.refuse_rmvol, 0);
    same_as(&radio, &was);
    let mut radio = changed_since(&was);
    radio.away = true;
    let why = go(&mut radio, &backup, Parts::ALL, &dir.join("two")).unwrap_err();
    assert!(why.contains("did not come back after its restart"), "{why}");
    let left: Vec<String> = radio.names().into_iter().filter(|n| LEFTOVERS.contains(&n.as_str())).collect();
    assert_eq!(left, ["cramfs_was"]);
    assert!(was.names().iter().all(|n| !LEFTOVERS.contains(&n.as_str())));
    let _ = std::fs::remove_dir_all(&dir);
}

/// A firmware update that was cut off does not keep a Restore from running; one that is under way does.
#[test]
fn a_cut_off_firmware_update_goes_first() {
    let dir = work("upg");
    let was = backed_up();
    let backup = write_backup(&was, &dir, HW);
    for updating in [false, true] {
        let mut radio = changed_since(&was);
        radio.vols.insert(7, ("kernel_upg".to_string(), vec![7u8; LEB as usize]));
        radio.vols.insert(8, ("cramfs_upg".to_string(), vec![7u8; 2 * LEB as usize]));
        radio.updating = updating;
        let end = go(&mut radio, &backup, Parts::ALL, &dir.join(format!("{updating}")));
        if updating {
            assert!(end.unwrap_err().contains("a firmware update is under way"));
            assert_eq!(radio.changes, 0);
        } else {
            end.unwrap();
            same_as(&radio, &was);
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// The command itself, run by a shell on a made-up flash: Restore's own volumes are removed, by their numbers, no other;
/// those of a cut-off update when nothing works on the flash.
#[cfg(unix)]
#[test]
fn an_install_removes_what_a_restore_left() {
    let dir = work("clear");
    for (n, name) in ["kernel", "cramfs", "ubifs", "cramfs_was", "kernel_bak", "cramfs_bak", "sbdata", "kernel_prev", "my_was", "kernel_rst", "cramfs_rst_2", "kernel_upg", "cramfs_upg"].iter().enumerate() {
        let d = dir.join(format!("sys/class/ubi/ubi0_{n}"));
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("name"), format!("{name}\n")).unwrap();
    }
    let calls = dir.join("calls");
    let stub = dir.join("ubirmvol");
    std::fs::write(&stub, format!("echo \"$*\" >> {}\n", calls.display())).unwrap();
    let command = clear_command(&dir.display().to_string());
    assert!(command.contains("/usr/sbin/ubirmvol"));
    // "ps" shows an update at work, then none
    let ps = dir.join("ps");
    let command = command.replace("/usr/sbin/ubirmvol", &format!("sh {}", stub.display())).replace("! ps |", &format!("! cat {} |", ps.display())).replace("sleep 3", "sleep 0");
    for (seen, removed) in [("  812 root  2100 S /usr/sbin/ubiupdatevol /dev/ubi/cramfs_upg/vol -s 14 -\n", ""), ("  812 root  2100 S /usr/bin/jive\n", "/dev/ubi0 -n 11\n/dev/ubi0 -n 12\n")] {
        std::fs::write(&ps, seen).unwrap();
        let _ = std::fs::remove_file(&calls);
        assert!(std::process::Command::new("sh").arg("-c").arg(&command).status().unwrap().success());
        assert_eq!(std::fs::read_to_string(&calls).unwrap(), format!("/dev/ubi0 -n 3\n/dev/ubi0 -n 9\n{removed}"));
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn another_radios_backup_is_refused() {
    let dir = work("other");
    let was = backed_up();
    let backup = write_backup(&was, &dir, "00:04:20:AA:BB:CC");
    let mut radio = changed_since(&was);
    let why = go(&mut radio, &backup, Parts::ALL, &dir.join("pc")).unwrap_err();
    assert!(why.contains("another radio") && why.contains("Nothing was changed"), "{why}");
    assert_eq!(radio.changes, 0);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_damaged_backup_is_refused() {
    let dir = work("damaged");
    let was = backed_up();
    let backup = write_backup(&was, &dir, HW);
    std::fs::write(backup.join("flash").join("vol_1_cramfs.bin"), b"x").unwrap();
    let mut radio = changed_since(&was);
    let why = go(&mut radio, &backup, Parts::ALL, &dir.join("pc")).unwrap_err();
    assert!(why.contains("not what was read") && why.contains("Nothing was changed"), "{why}");
    assert_eq!(radio.changes, 0);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn no_room_on_the_flash_changes_nothing() {
    let dir = work("room");
    let was = backed_up();
    let backup = write_backup(&was, &dir, HW);
    let mut radio = changed_since(&was);
    // the volumes take 40 blocks; 6 left and 3 of the previous kernel: the kernel (3) would fit, the system (10) does not
    radio.capacity = 46;
    let why = go(&mut radio, &backup, Parts::ALL, &dir.join("pc")).unwrap_err();
    assert!(why.contains("room for 9 blocks") && why.contains("Nothing was changed"), "{why}");
    assert_eq!(radio.changes, 0);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The previous kernel makes the room the system needs, also in the smallest room that is enough; it goes with every
/// Restore of the firmware, and stays with one of the settings or apps alone.
#[test]
fn the_previous_kernel_makes_room() {
    let dir = work("prev");
    let was = backed_up();
    let backup = write_backup(&was, &dir, HW);
    // 7 blocks left and 3 of the previous kernel: the system needs 10
    let mut radio = changed_since(&was);
    radio.capacity = 47;
    go(&mut radio, &backup, Parts::ALL, &dir.join("one")).unwrap();
    same_as(&radio, &was);
    // the firmware is the backup's already: nothing to write, and the previous kernel still goes
    let mut radio = changed_since(&was);
    radio.vols.get_mut(&0).unwrap().1 = was.vol("kernel");
    radio.vols.get_mut(&1).unwrap().1 = was.vol("cramfs");
    go(&mut radio, &backup, Parts { firmware: true, settings: false, apps: false }, &dir.join("two")).unwrap();
    assert!(radio.id("kernel_prev").is_none());
    let mut radio = changed_since(&was);
    go(&mut radio, &backup, Parts { firmware: false, settings: true, apps: true }, &dir.join("three")).unwrap();
    assert!(radio.id("kernel_prev").is_some());
    let _ = std::fs::remove_dir_all(&dir);
}

/// After a change of the firmware the apps volume is not mounted: Restore mounts it, and lets go of it when it ends
/// before the restart; a radio whose firmware cannot mount it is left as it is.
#[test]
fn an_apps_volume_not_mounted_is_mounted() {
    let dir = work("mount");
    let was = backed_up();
    let backup = write_backup(&was, &dir, HW);
    let mut radio = changed_since(&was);
    radio.apps_off = true;
    go(&mut radio, &backup, Parts::ALL, &dir.join("one")).unwrap();
    same_as(&radio, &was);
    assert!(!radio.apps_off);
    // refused for the room: let go of again
    let mut radio = changed_since(&was);
    (radio.apps_off, radio.capacity) = (true, 46);
    let why = go(&mut radio, &backup, Parts::ALL, &dir.join("two")).unwrap_err();
    assert!(why.contains("Nothing was changed") && radio.apps_off, "{why}");
    let mut radio = changed_since(&was);
    (radio.apps_off, radio.no_mount) = (true, true);
    let why = go(&mut radio, &backup, Parts::ALL, &dir.join("three")).unwrap_err();
    assert!(why.contains("apps store is not there. Nothing was changed"), "{why}");
    assert_eq!(radio.changes, 0);
    // the settings and the firmware alone do not need it
    go(&mut radio, &backup, Parts { firmware: true, settings: true, apps: false }, &dir.join("four")).unwrap();
    // cut off in the middle, then again
    let mut radio = changed_since(&was);
    (radio.apps_off, radio.cut_at) = (true, Some(4));
    go(&mut radio, &backup, Parts::ALL, &dir.join("five")).unwrap_err();
    (radio.cut_at, radio.lost) = (None, false);
    go(&mut radio, &backup, Parts::ALL, &dir.join("six")).unwrap();
    same_as(&radio, &was);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn parts_can_be_left_out() {
    let dir = work("parts");
    let was = backed_up();
    let backup = write_backup(&was, &dir, HW);
    // the firmware alone: the stores keep what the radio has
    let mut radio = changed_since(&was);
    let stores = radio.stores.clone();
    go(&mut radio, &backup, Parts { firmware: true, settings: false, apps: false }, &dir.join("fw")).unwrap();
    assert_eq!(radio.vol("kernel"), was.vol("kernel"));
    assert_eq!(radio.stores["/mnt/sbdata"], stores["/mnt/sbdata"]);
    assert!(!dir.join("fw").join("storage.tar").exists());
    // the settings alone: the firmware keeps what the radio has
    let mut radio = changed_since(&was);
    let kernel = radio.vol("kernel");
    go(&mut radio, &backup, Parts { firmware: false, settings: true, apps: false }, &dir.join("set")).unwrap();
    assert_eq!(radio.vol("kernel"), kernel);
    assert_eq!(radio.stores[STORE_DIR]["etc/ar6000/VERSION"], b"2.2.1.380_hf\n");
    assert!(radio.stores["/mnt/sbdata"].contains_key("applets/Other/OtherApplet.lua"));
    // settings without the firmware, on a radio with other firmware: refused
    let mut radio = changed_since(&was);
    radio.firmware = "8.5.0 r17000".to_string();
    let why = go(&mut radio, &backup, Parts { firmware: false, settings: true, apps: true }, &dir.join("other")).unwrap_err();
    assert!(why.contains("Put the firmware back too"), "{why}");
    assert_eq!(radio.changes, 0);
    assert!(go(&mut changed_since(&was), &backup, Parts { firmware: false, settings: false, apps: false }, &dir.join("none")).is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

/// The list read from a real radio's backup folder, named by RADIOLINK_BACKUPS; run by hand.
#[test]
#[ignore]
fn a_real_list_of_backups() {
    let folder = PathBuf::from(std::env::var("RADIOLINK_BACKUPS").unwrap());
    for s in crate::backup::list(&folder) {
        println!("{} | {} | {} | {} {} | wifi {} | apps {} | {:?} | {:?} | {} MB", s.when_words(), s.name, s.firmware, s.kernel, s.kernel_build, s.wifi_package, s.apps_package, s.apps, s.volumes, s.bytes >> 20);
    }
}

#[test]
fn the_list_of_backups() {
    let dir = work("list");
    let was = backed_up();
    let backup = write_backup(&was, &dir, HW);
    let folder = backup.parent().unwrap();
    // an older backup: no Wi-Fi or apps lines, read from its tar files
    let old = folder.join("2026-12-03 2041");
    std::fs::create_dir_all(&old).unwrap();
    for f in ["BACKUP.tsv"] {
        std::fs::copy(backup.join(f), old.join(f)).unwrap();
    }
    std::fs::create_dir_all(old.join("files")).unwrap();
    std::fs::copy(backup.join("files").join("storage.tar"), old.join("files").join("storage.tar")).unwrap();
    std::fs::write(old.join("files").join("sbdata.tar"), crate::tar::write(&["applets/AirPlay", "applets/Pandora", "applets/Clock"], &[])).unwrap();
    std::fs::write(old.join("radio.txt"), format!("backup\t2026-12-03 2041\nhardware_address\t{HW}\nfirmware\t{FW}\nkernel\t2.6.26.8-rt16 #1 PREEMPT RT\nname\tRadio #2\n")).unwrap();
    std::fs::create_dir_all(folder.join("2026-12-04 1100.partial")).unwrap();
    let list = crate::backup::list(folder);
    assert_eq!(list.len(), 2);
    assert_eq!(list[0].when, "2026-12-04 1012");
    assert_eq!(list[0].when_words(), "4 December 2026 at 10:12");
    assert_eq!((list[0].name.as_str(), list[0].wifi_package.as_str(), list[0].apps.clone()), ("Radio-2", "2.2.1.380_hf", vec!["AirPlay".to_string()]));
    assert_eq!(list[0].volumes, ["kernel", "cramfs", "ubifs", "kernel_bak", "cramfs_bak", "sbdata"]);
    assert_eq!(list[0].kernel_build, "#1 PREEMPT RT");
    assert!(list[0].bytes > 30 * LEB);
    assert_eq!((list[1].name.as_str(), list[1].wifi_package.as_str()), ("Radio #2", "2.2.1.380_hf"));
    assert_eq!(list[1].apps, ["AirPlay", "Pandora"]);
    let _ = std::fs::remove_dir_all(&dir);
}
