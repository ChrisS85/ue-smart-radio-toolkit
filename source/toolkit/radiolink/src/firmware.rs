// firmware.rs - radiolink's part for a radio firmware file the user opens: reads the image as it is published (a zip holding jive.version, board.version, upgrade.md5, a kernel and root.cramfs), checks it the way the radio's own updater does (the members there, board.version first, every member's CRC, the kernel and root image against upgrade.md5) and says what it is and whether it is made for a given radio; sends it to the radio; and installs it with nobody at the radio, through the ToolkitAgent applet and the radio's own updater.
use crate::{close, exec, login, read_identity, Identity, LinkError, Session};
use russh::ChannelMsg;
use std::io::Read;
use std::net::Ipv4Addr;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

/// Where a firmware file goes on the radio: the apps volume, which has the room and keeps it over a restart.
const DIR: &str = "/mnt/sbdata/.toolkit_firmware";
/// `Identity::firmware_file` when the link is there but no whole file shows behind it.
pub const LEFT: &str = "left";
/// The folder the radio's own Software Update menu looks in (every folder under /media): a link to DIR.
const LINK: &str = "/media/toolkit";

const NOT_FIRMWARE: &str = "This is not a firmware file for the radio.";
const DAMAGED: &str = "This file is damaged. Download it again.";

/// A firmware image that passed every check.
#[derive(Clone)]
pub struct Image {
    pub file_name: String,
    /// The hardware name the image is for ("baby" is the UE Smart Radio and Squeezebox Radio).
    pub machine: String,
    /// The first line of jive.version, for example "9.0.2 r17160".
    pub version: String,
    /// The hardware revisions board.version lists for that machine.
    pub revisions: Vec<u32>,
    pub size: u64,
    /// The unpacked sizes of the kernel and the root image: what the radio's updater writes to its flash.
    pub kernel_size: u64,
    pub root_size: u64,
    /// The image itself (taken out of its outer zip when it came in one), as it is sent to a radio.
    pub data: Arc<Vec<u8>>,
}

impl Image {
    /// "Community Firmware 9.0.2 r17164", "Logitech firmware 7.7.3 r16676" (Logitech's last Squeezebox release) or "UE Smart Radio
    /// firmware 10.0.0" (Logitech's own UE line, 10.x, built 2012 to 2014).
    pub fn name(&self) -> String {
        name_of(&self.version)
    }

    /// Whether the radio's flash can take this firmware, and if not, why, as a whole plain sentence. The radio's own
    /// updater does not ask: it finds out after the download, when the second firmware is gone already.
    pub fn room_on(&self, flash: &Flash) -> Result<(), String> {
        if flash.new_numbers().iter().any(|n| *n > LAST_NUMBER && !flash.files.contains(n)) {
            return Err("The radio contains too many flash partitions for a firmware update. Nothing was changed.".to_string());
        }
        if let (Some(free), Some(block)) = (flash.free, flash.block.filter(|b| *b > 0)) {
            let need = self.kernel_size.div_ceil(block) + self.root_size.div_ceil(block);
            let free = free + flash.volumes.iter().filter(|(n, _)| flash.replaced(n)).map(|(_, b)| b).sum::<u64>();
            if need > free {
                let mb = |blocks: u64| blocks * block / 1_048_576;
                return Err(format!("The radio does not have enough free space. {} MB is required, {} MB is free.", (need * block).div_ceil(1_048_576), mb(free)));
            }
        }
        Ok(())
    }

    /// Whether the image is made for this radio, and if not, why, as a whole plain sentence.
    pub fn fits(&self, id: &Identity) -> Result<(), String> {
        if self.machine != "baby" || !id.model.contains("Baby") {
            return Err("This firmware is for a different device.".to_string());
        }
        match id.hardware_revision {
            Some(r) if self.revisions.contains(&r) => Ok(()),
            _ => Err("This firmware is not made for this version of the radio.".to_string()),
        }
    }
}

/// The name of a firmware version, with its build: "Community Firmware 9.0.2 r17164" for "9.0.2 r17164".
pub fn name_of(version: &str) -> String {
    let version = version.trim();
    let major: u32 = version.split('.').next().and_then(|m| m.parse().ok()).unwrap_or(0);
    match major {
        10.. => format!("UE Smart Radio firmware {}", version),
        8 | 9 => format!("Community Firmware {}", version),
        _ => format!("Logitech firmware {}", version),
    }
}

/// What is said of an update the radio did not take; `before` is the firmware it has.
fn not_installed(before: &str) -> String {
    format!("The firmware was not installed. The radio still has {}.", name_of(before))
}

const NO_FIRMWARE: &str = "No new firmware after 15 minutes. Check the radio's screen. If it shows an error, it kept its old firmware.";

/// The highest partition number the radio's updater can open: the radio's rules for device files (85-mtd.rules) make
/// /dev/mtd/N for one digit only.
const LAST_NUMBER: u32 = 9;

/// A radio's flash as a firmware update finds it, read from the radio: nothing is taken for granted about which
/// partitions there are. What could not be read is empty, and is then not judged.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Flash {
    /// Every partition: its number and its name.
    pub partitions: Vec<(u32, String)>,
    /// The numbers that have a device file.
    pub files: Vec<u32>,
    /// The volume the radio started from: "cramfs", or "cramfs_bak" when it runs its second firmware.
    pub started_from: String,
    pub free: Option<u64>,
    pub block: Option<u64>,
    /// Each volume's blocks.
    pub volumes: Vec<(String, u64)>,
}

impl Flash {
    pub(crate) fn from_lines(get: &dyn Fn(&str) -> String) -> Flash {
        let list = |key: &str| get(key).split(',').filter_map(|e| e.split_once(':')).map(|(a, b)| (a.trim().to_string(), b.trim().trim_matches('"').to_string())).collect::<Vec<_>>();
        Flash {
            partitions: list("mtd").into_iter().filter_map(|(d, n)| Some((d.strip_prefix("mtd")?.parse().ok()?, n))).collect(),
            files: get("mtd_files").split_whitespace().filter_map(|f| f.parse().ok()).collect(),
            started_from: get("started_from"),
            free: get("flash_free").parse().ok(),
            block: get("flash_block").parse().ok(),
            volumes: list("volumes").into_iter().filter_map(|(n, b)| Some((n, b.parse().ok()?))).collect(),
        }
    }

    /// Whether the radio's updater removes this volume before it makes its own: the firmware the radio did not start
    /// from, and what an update that failed left. What a Restore left is removed by the Toolkit before the update.
    fn replaced(&self, name: &str) -> bool {
        let second = if self.started_from == "cramfs_bak" { ["kernel", "cramfs"] } else { ["kernel_bak", "cramfs_bak"] };
        second.contains(&name) || ["kernel_upg", "cramfs_upg"].contains(&name) || crate::restore::LEFTOVERS.contains(&name)
    }

    /// The numbers the new firmware's two volumes get: the lowest that are free then, as the radio's kernel gives them.
    fn new_numbers(&self) -> Vec<u32> {
        if self.partitions.is_empty() {
            return Vec::new();
        }
        let kept: Vec<u32> = self.partitions.iter().filter(|(_, n)| !self.replaced(n)).map(|(i, _)| *i).collect();
        (0..).filter(|n| !kept.contains(n)).take(2).collect()
    }
}

pub(crate) struct Member {
    pub(crate) name: String,
    pub(crate) method: usize,
    crc: u32,
    packed: usize,
    pub(crate) size: usize,
    /// Where the member's local header begins: the order of the members in the file.
    pub(crate) at: usize,
    /// For the packages of other makers (third_party.rs): the general flags, the file attributes as the zip's maker wrote
    /// them (a link shows only there), the extra field (sizes in the 64-bit form).
    pub(crate) flags: usize,
    pub(crate) attributes: usize,
    pub(crate) extra: Vec<u8>,
}

pub(crate) fn le(data: &[u8], at: usize, bytes: usize) -> Option<usize> {
    let part = data.get(at..at + bytes)?;
    Some(part.iter().rev().fold(0usize, |v, b| (v << 8) | *b as usize))
}

/// The members of a zip archive, from its central directory; none when the file is not a zip.
pub(crate) fn members(data: &[u8]) -> Option<Vec<Member>> {
    let from = data.len().saturating_sub(65_557);
    let end = (from..data.len().saturating_sub(21)).rev().find(|&i| data[i..i + 4] == [0x50, 0x4b, 0x05, 0x06])?;
    let (count, mut at) = (le(data, end + 10, 2)?, le(data, end + 16, 4)?);
    let mut list = Vec::new();
    for _ in 0..count {
        if data.get(at..at + 4)? != [0x50, 0x4b, 0x01, 0x02] {
            return None;
        }
        let (name_len, extra_len, comment_len) = (le(data, at + 28, 2)?, le(data, at + 30, 2)?, le(data, at + 32, 2)?);
        list.push(Member {
            name: String::from_utf8_lossy(data.get(at + 46..at + 46 + name_len)?).to_string(),
            method: le(data, at + 10, 2)?,
            crc: le(data, at + 16, 4)? as u32,
            packed: le(data, at + 20, 4)?,
            size: le(data, at + 24, 4)?,
            at: le(data, at + 42, 4)?,
            flags: le(data, at + 8, 2)?,
            attributes: le(data, at + 38, 4)?,
            extra: data.get(at + 46 + name_len..at + 46 + name_len + extra_len).unwrap_or_default().to_vec(),
        });
        at += 46 + name_len + extra_len + comment_len;
    }
    Some(list)
}

/// A member's content, unpacked and checked against its CRC; none when it cannot be read or does not match.
pub(crate) fn content(data: &[u8], m: &Member) -> Option<Vec<u8>> {
    if data.get(m.at..m.at + 4)? != [0x50, 0x4b, 0x03, 0x04] || m.size > 64 << 20 {
        return None;
    }
    let begin = m.at + 30 + le(data, m.at + 26, 2)? + le(data, m.at + 28, 2)?;
    let packed = data.get(begin..begin + m.packed)?;
    let out = match m.method {
        0 => packed.to_vec(),
        8 => {
            let mut out = Vec::with_capacity(m.size);
            flate2::read::DeflateDecoder::new(packed).take(m.size as u64 + 1).read_to_end(&mut out).ok()?;
            out
        }
        _ => return None,
    };
    (out.len() == m.size && crc32fast::hash(&out) == m.crc).then_some(out)
}

/// Opens a firmware file and checks it. The error is a whole plain sentence for the user.
pub fn open(path: &Path) -> Result<Image, String> {
    let mut data = std::fs::read(path).map_err(|_| "The file could not be read.".to_string())?;
    // a file that begins as a zip but has lost its end was cut off on the way
    let whole = |data: &[u8]| members(data).ok_or(if data.starts_with(b"PK\x03\x04") { DAMAGED } else { NOT_FIRMWARE });
    let mut list = whole(&data)?;
    // the image is often downloaded inside one more zip: the image in it is opened without the user unpacking it
    let inner: Vec<&Member> = list.iter().filter(|m| m.name.to_lowercase().ends_with(".bin")).collect();
    if inner.len() == 1 && !list.iter().any(|m| m.name == "root.cramfs") {
        data = content(&data, inner[0]).ok_or(DAMAGED)?;
        list = whole(&data)?;
    }
    let find = |name: &str| list.iter().find(|m| m.name == name);
    let kernel = list.iter().find(|m| m.name.starts_with("zImage") || m.name.starts_with("Image")).ok_or(NOT_FIRMWARE)?;
    let (board, sums, root) = (find("board.version").ok_or(NOT_FIRMWARE)?, find("upgrade.md5").ok_or(NOT_FIRMWARE)?, find("root.cramfs").ok_or(NOT_FIRMWARE)?);
    // the radio's updater checks the board when the kernel or the root image begins, so board.version comes first
    if board.at > kernel.at.min(root.at) {
        return Err("This firmware file is put together in a way the radio's updater does not accept.".to_string());
    }
    let text = |m: &Member| content(&data, m).map(|b| String::from_utf8_lossy(&b).to_string()).ok_or(DAMAGED);
    let boards = text(board)?;
    let machine = boards.lines().find_map(|l| l.trim().split_once(':').map(|(m, _)| m.to_string())).ok_or(NOT_FIRMWARE)?;
    let revisions = boards.lines().filter_map(|l| l.trim().split_once(':')).filter(|(m, _)| *m == machine).filter_map(|(_, r)| r.parse().ok()).collect();
    let stated = text(sums)?;
    for member in [kernel, root] {
        let want = stated.lines().find_map(|l| {
            let mut parts = l.split_whitespace();
            match (parts.next(), parts.next()) {
                (Some(sum), Some(name)) if name == member.name => Some(sum.to_lowercase()),
                _ => None,
            }
        });
        let bytes = content(&data, member).ok_or(DAMAGED)?;
        if want.as_deref() != Some(format!("{:x}", md5::compute(&bytes)).as_str()) {
            return Err(DAMAGED.to_string());
        }
    }
    let version = match find("jive.version") {
        Some(m) => text(m)?.lines().next().unwrap_or("").trim().to_string(),
        None => String::new(),
    };
    if version.is_empty() {
        return Err(NOT_FIRMWARE.to_string());
    }
    Ok(Image {
        file_name: path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(),
        machine,
        version,
        revisions,
        size: data.len() as u64,
        kernel_size: kernel.size as u64,
        root_size: root.size as u64,
        data: Arc::new(data),
    })
}

/// A firmware file found in the packages folder: what the list shows. The file is opened whole when it is selected.
#[derive(Clone, Debug)]
pub struct Found {
    pub path: std::path::PathBuf,
    /// "Community Firmware 9.0.2 r17164", as `Image::name` gives it.
    pub name: String,
    /// The first line of jive.version, for example "9.0.2 r17160".
    pub version: String,
    pub machine: String,
    pub revisions: Vec<u32>,
}

impl Found {
    /// Whether the image is made for this radio.
    pub fn fits(&self, id: &Identity) -> bool {
        self.machine == "baby" && id.model.contains("Baby") && id.hardware_revision.is_some_and(|r| self.revisions.contains(&r))
    }
}

/// The firmware files in `folder` (`.bin`, or one inside a `.zip`) that pass every check of `open`, newest first.
pub fn list_folder(folder: &Path) -> Vec<Found> {
    let mut found = Vec::new();
    let Ok(entries) = std::fs::read_dir(folder) else { return found };
    for path in entries.flatten().map(|e| e.path()) {
        if !path.extension().is_some_and(|e| e.eq_ignore_ascii_case("bin") || e.eq_ignore_ascii_case("zip")) {
            continue;
        }
        if let Ok(image) = open(&path) {
            found.push(Found { path, name: image.name(), version: image.version.clone(), machine: image.machine.clone(), revisions: image.revisions.clone() });
        }
    }
    found.sort_by(|a, b| crate::package::version_numbers(&b.version).cmp(&crate::package::version_numbers(&a.version)));
    found
}

impl Image {
    /// The name the radio's updater wants: <machine>_<version>_r<revision>.bin; none when the version has no revision.
    pub fn radio_name(&self) -> Option<String> {
        let (number, rev) = self.version.split_once(" r")?;
        let rev: String = rev.chars().take_while(|c| c.is_ascii_digit()).collect();
        (!number.contains(char::is_whitespace) && !rev.is_empty()).then(|| format!("{}_{}_r{}.bin", self.machine, number, rev))
    }
}

/// "9.0.2 r17164" from the name of a file on the radio, "baby_9.0.2_r17164.bin"; none for another name.
pub fn version_of(file: &str) -> Option<String> {
    let mut parts = file.strip_suffix(".bin")?.split('_').skip(1);
    let (number, build) = (parts.next()?, parts.next()?);
    (parts.next().is_none() && number.starts_with(|c: char| c.is_ascii_digit()) && build.starts_with('r')).then(|| format!("{number} {build}"))
}

// ---- The commands for the file on the radio. `root` is empty; the tests give a folder that stands for the radio's /.

/// Makes the folder and the link, an earlier file taken off, and prints the KB free there; 3 when the apps volume is
/// not mounted (the folder would then be made in the small writable layer).
fn ready_command(root: &str) -> String {
    format!("grep -q ' {root}/mnt/sbdata ' {root}/proc/mounts || exit 3; mkdir -p {root}{DIR} {root}/media && rm -f {root}{DIR}/* {root}{LINK} && ln -s {root}{DIR} {root}{LINK} && df -k {root}{DIR} | tail -n 1 | awk '{{print $4}}'")
}

/// Takes the file, its folder and the link off. After a firmware update the apps volume is not mounted: it is mounted
/// for this and unmounted again, only on firmware whose own driver may do that (the sign the apps' start looks for
/// too). The link goes last: while it is there, a later reading of the radio still finds what was left.
fn clean_command(root: &str) -> String {
    format!(
        "V={root}/mnt/sbdata; ON=; if ! grep -q \" $V \" {root}/proc/mounts && cat {root}/sys/class/ubi/ubi0_*/name 2>/dev/null | grep -q '^sbdata$'; then \
         [ -d {root}/sys/class/bdi/ubifs_0_2 ] || exit 4; mkdir -p $V; mount -t ubifs ubi0:sbdata $V || exit 4; ON=1; fi; \
         rm -f {root}{DIR}/*; [ ! -d {root}{DIR} ] || rmdir {root}{DIR}; C=$?; sync; [ -z \"$ON\" ] || umount $V; \
         [ $C = 0 ] || exit 5; rm -f {root}{LINK}; sync; exit 0"
    )
}

/// What the watching asks of the radio every few seconds: who it is, what it runs, and the volumes of an install.
fn poll_command(root: &str) -> String {
    format!(
        "echo \"hw=`cat {root}/sys/class/net/eth1/address 2>/dev/null`\"; echo \"firmware=`head -n 1 {root}/etc/squeezeos.version`\"; \
         echo \"boot=`cat {root}/proc/sys/kernel/random/boot_id 2>/dev/null`\"; \
         echo \"upg=`cat {root}/sys/class/ubi/ubi0_*/name 2>/dev/null | grep _upg | sort | tr '\\n' ' '`\"; \
         echo \"failed=`grep 'Upgrade failed' {root}/var/log/messages 2>/dev/null | tail -n 1`\"; \
         echo \"up=`cut -d. -f1 {root}/proc/uptime 2>/dev/null`\"; \
         W=; [ -e {root}/etc/ar6000.custom ] && W=old && grep -q restart_once {root}/etc/ar6000/guard.sh 2>/dev/null && W=once; echo \"wifi=$W\"; \
         echo \"guard=`head -n 1 {root}/tmp/ar6000.guard 2>/dev/null`\""
    )
}

#[derive(Debug, Default, Clone, PartialEq)]
struct Poll {
    hw: String,
    firmware: String,
    /// Changes at every start of the radio.
    boot: String,
    /// The spare volumes the radio's updater writes to; an update that failed leaves them.
    upg: String,
    /// The last line of the radio's log that says an update failed, with its time; empty when there is none.
    failed: String,
    /// The seconds since the radio's start.
    up: u64,
    /// The Wi-Fi package: "once" when it restarts the radio by itself after a firmware update, "old" when it waits for
    /// a restart, empty when there is none (or it is switched off).
    wifi: String,
    /// What that package found at this start (/tmp/ar6000.guard).
    guard: String,
}

/// What is still to come once the radio runs the new firmware.
#[derive(Debug, Clone, Copy, PartialEq)]
enum After {
    Nothing,
    /// The radio is still starting, or restarts once more by itself.
    Wait,
    /// The Wi-Fi package is used again after a restart, which nobody makes by itself.
    Restart,
}

/// How long after its start a radio is taken as started: its interface is up by then.
const STARTED: u64 = 60;

fn after(p: &Poll) -> After {
    let next = p.guard.starts_with("returns at the next restart") || p.guard.contains("shows after the next restart");
    match p.wifi.as_str() {
        "once" if next || p.guard.is_empty() => After::Wait,
        _ if p.up < STARTED => After::Wait,
        "old" if next => After::Restart,
        _ => After::Nothing,
    }
}

/// Reads what `poll_command` prints; none when it is not that.
fn poll_of(text: &str) -> Option<Poll> {
    let get = |key: &str| text.lines().find_map(|l| l.strip_prefix(key)).map(|v| v.trim().to_string());
    let p = Poll { hw: get("hw=")?, firmware: get("firmware=")?, boot: get("boot=")?, upg: get("upg=")?, failed: get("failed=").unwrap_or_default(), up: get("up=").and_then(|u| u.parse().ok()).unwrap_or(STARTED), wifi: get("wifi=").unwrap_or_default(), guard: get("guard=").unwrap_or_default() };
    (!p.hw.is_empty() && !p.firmware.is_empty()).then_some(p)
}

/// Whether the updater has begun since the last look: it first removes what an earlier update left, then makes its
/// volumes. Volumes that were there at the first look and have not changed are an earlier update's.
fn begun(last: Option<&Poll>, now: &Poll) -> bool {
    last.is_some_and(|l| l.upg != now.upg && !now.upg.is_empty())
}

/// Whether the radio has given up on an update since `first`: its log has a new line about it.
fn refused(first: &Poll, now: &Poll) -> bool {
    !now.failed.is_empty() && now.failed != first.failed
}

/// Whether the radio now runs `version` through this install. Installing the version it already had shows only by the
/// restart after the writing (`began` holds the start it was written in).
fn installed(before: &str, version: &str, began: Option<&str>, now: &Poll) -> bool {
    now.firmware == version.trim() && (before.trim() != version.trim() || began.is_some_and(|b| b != now.boot))
}

/// Between two questions whether the watching goes on; every fourth time the radio is looked at.
const PACE: Duration = if cfg!(test) { Duration::from_millis(20) } else { Duration::from_secs(1) };

/// How a firmware file on the radio gets on.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Watched {
    /// The radio lists it; nobody has started it.
    Ready,
    /// The radio's own updater is writing it.
    Installing,
    /// The radio runs it, and is still starting or restarts once more.
    Finishing,
    /// The radio has not been on the network for longer than its restarts take.
    Lost,
}

/// Contact with the radio during an update. A Wi-Fi package before 2.2.1.384_hf leaves the radio on the firmware's own
/// driver after an update, until somebody restarts it; that driver does not join every network.
struct Contact {
    lost: Option<std::time::Instant>,
    told: bool,
    /// How long the whole update may take.
    limit: Duration,
}

/// How long a radio is away before that is told: it is on the network while it writes the firmware, so it is restarting
/// by then. The first for a Wi-Fi package that waits for a restart, the second for a radio that comes back by itself.
const AWAY: [Duration; 2] = if cfg!(test) { [Duration::from_millis(300), Duration::from_secs(8)] } else { [Duration::from_secs(20), Duration::from_secs(8 * 60)] };

impl Contact {
    fn new() -> Contact {
        Contact { lost: None, told: false, limit: Duration::from_secs(15 * 60) }
    }

    /// No answer; `installing`: the update has begun. True when it is to be told, once.
    fn none(&mut self, first: Option<&Poll>, installing: bool) -> bool {
        let from = *self.lost.get_or_insert_with(std::time::Instant::now);
        let away = AWAY[if first.is_some_and(|p| p.wifi == "old") { 0 } else { 1 }];
        let now = installing && !self.told && from.elapsed() > away;
        if now {
            self.told = true;
            // the user may be away from the radio
            self.limit = Duration::from_secs(60 * 60);
        }
        now
    }

    /// An answer. True when the radio had been told of as lost.
    fn back(&mut self) -> bool {
        self.lost = None;
        std::mem::take(&mut self.told)
    }
}

/// How the following of a firmware ended.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Ended {
    /// `go` said no.
    Stopped,
    /// The radio runs the new firmware and has made its last restart.
    Installed,
    /// The radio runs the new firmware; its Wi-Fi package is used again after one more restart.
    RestartNeeded,
}

/// How long the last restart is waited for after the radio was first seen with the new firmware.
const LAST_RESTART: Duration = Duration::from_secs(6 * 60);

/// The end of an update once the radio runs the new firmware: none while there is something to wait for. `seen` holds
/// when it was first seen.
fn finished(poll: &Poll, seen: &mut Option<std::time::Instant>) -> Option<Ended> {
    let first = *seen.get_or_insert_with(std::time::Instant::now);
    match after(poll) {
        After::Nothing => Some(Ended::Installed),
        After::Restart => Some(Ended::RestartNeeded),
        After::Wait if first.elapsed() > LAST_RESTART => Some(Ended::Installed),
        After::Wait => None,
    }
}

/// Follows a firmware file that was copied to the radio until the radio runs it, and then takes the file off. `before`
/// is the firmware the radio had. `tell` hears each change; `go` is asked about once a second and its false ends the watching. Over once the radio
/// runs `version`, has made its last restart and the file is off. No time limit until the install has begun, then 15 minutes. Blocks; call it from a
/// worker thread.
pub fn watch(address: Ipv4Addr, password: &str, hardware: &str, before: &str, version: &str, tell: &dyn Fn(Watched), go: &dyn Fn() -> bool) -> Result<Ended, String> {
    block(async {
        let mut session: Option<Session> = None;
        let mut last: Option<Poll> = None;
        let mut first: Option<Poll> = None;
        let mut since: Option<std::time::Instant> = None;
        let mut began: Option<String> = None;
        // the file is off, or the radio has run the new firmware for a while and it could not be taken off
        let mut tries = 0;
        let mut seen = None;
        let mut contact = Contact::new();
        loop {
            for _ in 0..4 {
                if !go() {
                    if let Some(s) = session {
                        close(s).await;
                    }
                    return Ok(Ended::Stopped);
                }
                tokio::time::sleep(PACE).await;
            }
            if since.is_some_and(|s| s.elapsed() > contact.limit) {
                return Err(NO_FIRMWARE.to_string());
            }
            if session.is_none() {
                session = tokio::time::timeout(Duration::from_secs(40), login(address, password)).await.ok().and_then(|s| s.ok());
            }
            let Some(s) = &session else {
                if contact.none(first.as_ref(), since.is_some()) {
                    tell(Watched::Lost);
                }
                continue;
            };
            let poll = match exec(s, &poll_command(""), None, 15, &|_| false).await {
                Ok((_, out)) => poll_of(&String::from_utf8_lossy(&out)),
                Err(_) => {
                    session = None;
                    if contact.none(first.as_ref(), since.is_some()) {
                        tell(Watched::Lost);
                    }
                    continue;
                }
            };
            // another radio at this address, or an answer cut short: nothing is done on it
            let Some(poll) = poll.filter(|p| p.hw.eq_ignore_ascii_case(hardware)) else { continue };
            if contact.back() {
                tell(Watched::Installing);
            }
            if installed(before, version, began.as_deref(), &poll) {
                // the file stays until the last restart: nothing is mounted for it while the radio goes down
                let Some(end) = finished(&poll, &mut seen) else {
                    tell(Watched::Finishing);
                    continue;
                };
                let done = matches!(exec(s, &clean_command(""), None, 60, &|_| false).await, Ok((Some(0), _)));
                tries += 1;
                if done || tries >= 20 {
                    if let Some(s) = session {
                        close(s).await;
                    }
                    return Ok(end);
                }
                if !done {
                    session = None;
                }
                continue;
            }
            // the radio gave the update up: the file goes, so that nobody starts it again without looking here
            if refused(first.get_or_insert_with(|| poll.clone()), &poll) {
                let _ = exec(s, &clean_command(""), None, 60, &|_| false).await;
                if let Some(s) = session {
                    close(s).await;
                }
                return Err(not_installed(&poll.firmware));
            }
            if since.is_none() && begun(last.as_ref(), &poll) {
                since = Some(std::time::Instant::now());
                began = Some(poll.boot.clone());
                tell(Watched::Installing);
            } else if last.is_none() && since.is_none() {
                tell(Watched::Ready);
            }
            last = Some(poll);
        }
    })
}

/// Writes `data` to the standard input of one command on the radio, telling `progress` how far it is (0 to 1); when
/// that answers false the sending ends (`LinkError::Stopped`).
async fn put(session: &Session, command: &str, data: &[u8], progress: &dyn Fn(f32) -> bool) -> Result<bool, LinkError> {
    let other = |e: russh::Error| LinkError::Other(e.to_string());
    let mut channel = session.channel_open_session().await.map_err(other)?;
    channel.exec(true, command).await.map_err(other)?;
    let mut sent = 0usize;
    for chunk in data.chunks(32 * 1024) {
        let step = tokio::time::timeout(Duration::from_secs(60), channel.data(chunk)).await;
        step.map_err(|_| LinkError::Other("the radio stopped answering".to_string()))?.map_err(other)?;
        sent += chunk.len();
        if !progress(sent as f32 / data.len() as f32) {
            let _ = channel.close().await;
            return Err(LinkError::Stopped);
        }
    }
    channel.eof().await.map_err(other)?;
    let mut code = None;
    while let Ok(Some(msg)) = tokio::time::timeout(Duration::from_secs(120), channel.wait()).await {
        if let ChannelMsg::ExitStatus { exit_status } = msg {
            code = Some(exit_status);
        }
    }
    Ok(code == Some(0))
}

async fn send_async(address: Ipv4Addr, password: &str, expected: &Identity, image: &Image, progress: &dyn Fn(f32) -> bool) -> Result<Identity, String> {
    let plain = |e: LinkError| format!("That did not work: {}.", e);
    image.fits(expected)?;
    let name = image.radio_name().ok_or("This firmware file has no build number and can't be installed.")?;
    let session = login(address, password).await.map_err(plain)?;
    let now = read_identity(&session).await.map_err(plain)?;
    if now.hardware_address.is_empty() || now.hardware_address != expected.hardware_address {
        return Err("Another radio answers at this address now. Search again.".to_string());
    }
    // what a Restore left on the flash goes first: the radio's updater needs the room (Flash::replaced counts it as free)
    exec(&session, &crate::restore::clear_command(""), None, 120, &|_| false).await.map_err(plain)?;
    // an earlier file goes first; then the room is read
    let (code, out) = exec(&session, &ready_command(""), None, 30, &|_| false).await.map_err(plain)?;
    if code == Some(3) {
        return Err("The apps are not running on this radio. Restart the radio and try again.".to_string());
    }
    let free_kb: u64 = String::from_utf8_lossy(&out).trim().parse().unwrap_or(0);
    let need_kb = image.size / 1024 + 4096;
    if code != Some(0) || free_kb < need_kb {
        let _ = exec(&session, &clean_command(""), None, 60, &|_| false).await;
        return Err(format!("The radio does not have enough free space. {} MB is required, {} MB is free.", need_kb / 1024 + 1, free_kb / 1024));
    }
    let sent = match put(&session, &format!("cat > {DIR}/{name}.part"), &image.data, progress).await {
        Ok(sent) => sent,
        Err(e) => {
            // stopped, or the connection broke: what arrived goes, when the radio still answers
            let _ = exec(&session, &clean_command(""), None, 60, &|_| false).await;
            return Err(plain(e));
        }
    };
    let (_, out) = exec(&session, &format!("md5sum {DIR}/{name}.part | cut -c1-32"), None, 120, &|_| false).await.map_err(plain)?;
    let same = String::from_utf8_lossy(&out).trim() == format!("{:x}", md5::compute(&image.data[..]));
    if !sent || !same {
        let _ = exec(&session, &clean_command(""), None, 60, &|_| false).await;
        return Err("The file was not copied correctly. Try again.".to_string());
    }
    exec(&session, &format!("mv {DIR}/{name}.part {DIR}/{name} && sync"), None, 60, &|_| false).await.map_err(plain)?;
    let after = read_identity(&session).await.map_err(plain)?;
    close(session).await;
    Ok(after)
}

async fn take_off_async(address: Ipv4Addr, password: &str) -> Result<Identity, String> {
    let plain = |e: LinkError| format!("That did not work: {}.", e);
    let session = login(address, password).await.map_err(plain)?;
    let (code, _) = exec(&session, &clean_command(""), None, 60, &|_| false).await.map_err(plain)?;
    if code != Some(0) {
        close(session).await;
        return Err("The firmware file could not be removed from the radio. Try again.".to_string());
    }
    let after = read_identity(&session).await.map_err(plain)?;
    close(session).await;
    Ok(after)
}

fn block<T>(work: impl std::future::Future<Output = Result<T, String>>) -> Result<T, String> {
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|e| e.to_string())?;
    runtime.block_on(work)
}

/// Follows a firmware the radio downloads from this PC until the radio runs `version` and has made its last restart; the
/// error is a whole plain sentence, also when the radio gave the update up. `downloaded` says whether the radio has the whole file; until then
/// the radio is asked only once, for how it was before, and is left alone while it downloads. `go` as in `watch`.
/// Blocks; call it from a worker thread.
pub fn watch_served(address: Ipv4Addr, password: &str, hardware: &str, before: &str, version: &str, downloaded: &dyn Fn() -> bool, tell: &dyn Fn(Watched), go: &dyn Fn() -> bool) -> Result<Ended, String> {
    block(async {
        let mut session: Option<Session> = None;
        let mut first: Option<Poll> = None;
        let mut since: Option<std::time::Instant> = None;
        let mut seen = None;
        let mut contact = Contact::new();
        loop {
            for _ in 0..if since.is_some() { 6 } else { 1 } {
                if !go() {
                    if let Some(s) = session {
                        close(s).await;
                    }
                    return Ok(Ended::Stopped);
                }
                tokio::time::sleep(PACE).await;
            }
            if downloaded() {
                let begin = *since.get_or_insert_with(std::time::Instant::now);
                if begin.elapsed() > contact.limit {
                    return Err(NO_FIRMWARE.to_string());
                }
            } else if first.is_some() {
                if let Some(s) = session.take() {
                    close(s).await;
                }
                continue;
            }
            if session.is_none() {
                session = tokio::time::timeout(Duration::from_secs(40), login(address, password)).await.ok().and_then(|s| s.ok());
            }
            let Some(s) = &session else {
                if contact.none(first.as_ref(), since.is_some()) {
                    tell(Watched::Lost);
                }
                continue;
            };
            let Ok((_, out)) = exec(s, &poll_command(""), None, 15, &|_| false).await else {
                session = None;
                if contact.none(first.as_ref(), since.is_some()) {
                    tell(Watched::Lost);
                }
                continue;
            };
            let Some(poll) = poll_of(&String::from_utf8_lossy(&out)).filter(|p| p.hw.eq_ignore_ascii_case(hardware)) else { continue };
            if contact.back() {
                tell(Watched::Installing);
            }
            if first.is_none() && since.is_none() {
                // before the radio has the file: what a Restore left on the flash goes, as in `send`
                let _ = exec(s, &crate::restore::clear_command(""), None, 120, &|_| false).await;
            }
            let first = first.get_or_insert_with(|| poll.clone());
            let result = if installed(before, version, Some(&first.boot), &poll) {
                let Some(end) = finished(&poll, &mut seen) else {
                    tell(Watched::Finishing);
                    continue;
                };
                Ok(end)
            } else if refused(first, &poll) {
                Err(not_installed(&poll.firmware))
            } else {
                continue;
            };
            if let Some(s) = session {
                close(s).await;
            }
            return result;
        }
    })
}

/// Puts a checked firmware file on the radio, where the radio's own Software Update menu lists it, and reads the copy
/// back by its checksum. Nothing is installed: a person starts that on the radio. Returns the radio read afterward.
/// `progress` hears how far it is (0 to 1); its false ends the copying, and what arrived is taken off. The error is a
/// whole plain sentence. Blocks for about a minute; call it from a worker thread.
pub fn send(address: Ipv4Addr, password: &str, expected: &Identity, image: &Image, progress: &dyn Fn(f32) -> bool) -> Result<Identity, String> {
    block(send_async(address, password, expected, image, progress))
}

/// Takes the firmware file the Toolkit put on the radio off again.
pub fn take_off(address: Ipv4Addr, password: &str) -> Result<Identity, String> {
    block(take_off_async(address, password))
}

// ---- The install with nobody at the radio ----
// A small applet on the radio, ToolkitAgent, takes a command from a file on the radio's RAM disk every 2 s and hands
// the file to the radio's own updater (SetupFirmwareUpgrade), which does every step of the flash work as it does from
// its menu: the board check, the write to spare volumes, the checksum, the switch in one rename, the restart.

/// The folder on the radio that holds the agent's files.
const AGENT_DIR: &str = "/usr/share/jive/applets/ToolkitAgent";
const AGENT_FILES: [(&str, &[u8]); 2] = [
    ("ToolkitAgentMeta.lua", include_bytes!("../../radio_agent/ToolkitAgentMeta.lua")),
    ("ToolkitAgentApplet.lua", include_bytes!("../../radio_agent/ToolkitAgentApplet.lua")),
];
const AGENT_CMD: &str = "/tmp/toolkit_agent.cmd";
const AGENT_STATUS: &str = "/tmp/toolkit_agent.status";

/// The flash as the radio's UBI tool reports it: the size of one block, the blocks free, and each volume's blocks.
#[derive(Debug, Default, PartialEq)]
pub struct Ubi {
    pub block: u64,
    pub free: u64,
    pub volumes: std::collections::BTreeMap<String, u64>,
}

/// Reads the output of `ubinfo /dev/ubi0 -a`; none when it is not that.
pub fn ubi_layout(text: &str) -> Option<Ubi> {
    let first_number = |s: &str| s.split_whitespace().next().and_then(|n| n.parse::<u64>().ok());
    let mut ubi = Ubi::default();
    let mut size = None;
    for line in text.lines() {
        let Some((key, value)) = line.split_once(':') else { continue };
        match key.trim() {
            "Logical eraseblock size" => ubi.block = first_number(value)?,
            "Amount of available logical eraseblocks" => ubi.free = first_number(value)?,
            "Size" => size = first_number(value),
            "Name" => {
                if let (Some(blocks), Some(name)) = (size.take(), value.split_whitespace().next()) {
                    ubi.volumes.insert(name.to_string(), blocks);
                }
            }
            _ => {}
        }
    }
    (ubi.block > 0 && ubi.volumes.contains_key("kernel") && ubi.volumes.contains_key("cramfs")).then_some(ubi)
}

impl Ubi {
    /// Whether the radio's updater has room for an image whose kernel and root image unpack to these sizes. The
    /// updater first removes the backup slot (kernel_bak, cramfs_bak) and any spare volumes a failed install left
    /// (kernel_upg, cramfs_upg); their blocks count as free.
    pub fn has_room(&self, kernel: u64, root: u64) -> bool {
        let freed: u64 = ["kernel_bak", "cramfs_bak", "kernel_upg", "cramfs_upg"].iter().filter_map(|v| self.volumes.get(*v)).sum();
        let need = kernel.div_ceil(self.block) + root.div_ceil(self.block);
        self.free + freed >= need
    }
}

/// What the agent said, in a whole plain sentence for the user.
fn agent_refusal(line: &str) -> String {
    match line.split_whitespace().nth(1).unwrap_or("") {
        "battery-low" => "The radio's battery is low. Plug the radio in and try again.".to_string(),
        "running-from-backup-slot" => "The radio is running its backup firmware, and an install now would leave it with no way back. Start the radio normally first.".to_string(),
        "already-updating" => "The radio is already installing firmware.".to_string(),
        "no-such-file" | "not-an-image-path" => "The radio could not find the firmware file the Toolkit sent. Try once more.".to_string(),
        _ => format!("The radio did not start the install ({}).", line.trim()),
    }
}

async fn agent_status(session: &Session) -> Result<String, LinkError> {
    let (_, out) = exec(session, &format!("cat {AGENT_STATUS} 2>/dev/null"), None, 15, &|_| false).await?;
    Ok(String::from_utf8_lossy(&out).trim().to_string())
}

/// Leaves one command for the agent and waits up to `seconds` for its first answer.
async fn agent_say(session: &Session, command: &str, seconds: u64) -> Result<String, LinkError> {
    exec(session, &format!("rm -f {AGENT_STATUS}; echo '{command}' > {AGENT_CMD}"), None, 15, &|_| false).await?;
    let begin = std::time::Instant::now();
    while begin.elapsed() < Duration::from_secs(seconds) {
        tokio::time::sleep(Duration::from_millis(700)).await;
        let line = agent_status(session).await?;
        if !line.is_empty() {
            return Ok(line);
        }
    }
    let _ = exec(session, &format!("rm -f {AGENT_CMD}"), None, 15, &|_| false).await;
    Ok(String::new())
}

/// The percent in an agent line such as "installing UPDATE_DOWNLOAD 45".
fn percent(line: &str) -> Option<f32> {
    line.split_whitespace().nth(2).and_then(|p| p.trim_end_matches('%').parse().ok())
}

/// Puts the agent on the radio when it is missing or another build (then one restart, since the radio's interface
/// reads its applets when it starts) and waits for its answer. Writes nothing to the flash's firmware volumes.
async fn ready_agent(address: Ipv4Addr, password: &str, now: &Identity, step: &dyn Fn(&str, f32)) -> Result<(), String> {
    let plain = |e: LinkError| format!("That did not work: {}.", e);
    let mut session = login(address, password).await.map_err(plain)?;
    let (_, out) = exec(&session, &format!("md5sum {AGENT_DIR}/{} 2>/dev/null | cut -c1-32", AGENT_FILES[0].0), None, 20, &|_| false).await.map_err(plain)?;
    if String::from_utf8_lossy(&out).trim() != format!("{:x}", md5::compute(AGENT_FILES[0].1)) {
        step("Putting the Toolkit's helper on the radio", 0.2);
        exec(&session, &format!("mkdir -p {AGENT_DIR}"), None, 15, &|_| false).await.map_err(plain)?;
        for (file, bytes) in AGENT_FILES {
            let (code, _) = exec(&session, &format!("cat > {AGENT_DIR}/{file}.part && mv {AGENT_DIR}/{file}.part {AGENT_DIR}/{file}"), Some(bytes), 30, &|_| false).await.map_err(plain)?;
            if code != Some(0) {
                return Err("The Toolkit's helper could not be put on the radio.".to_string());
            }
        }
        exec(&session, "sync", None, 30, &|_| false).await.map_err(plain)?;
        close(session).await;
        crate::wifi::reboot_async(address, password, now, &|s: &str| step(s, 0.5)).await.map_err(plain)?;
        session = login(address, password).await.map_err(plain)?;
    }
    step("Checking the Toolkit's helper on the radio", 0.9);
    let answer = agent_say(&session, "ping", 20).await.map_err(plain)?;
    close(session).await;
    if !answer.starts_with("pong") {
        return Err("The Toolkit's helper on the radio did not answer. Restart the radio and try again.".to_string());
    }
    Ok(())
}

/// Puts the Toolkit's helper on the radio if needed and checks that it answers. Installs no firmware.
pub fn agent_check(address: Ipv4Addr, password: &str, expected: &Identity, step: &dyn Fn(&str, f32)) -> Result<(), String> {
    block(ready_agent(address, password, expected, step))
}

async fn install_async(address: Ipv4Addr, password: &str, expected: &Identity, image: &Image, step: &dyn Fn(&str, f32)) -> Result<Identity, String> {
    let plain = |e: LinkError| format!("That did not work: {}.", e);
    image.fits(expected)?;
    let name = image.radio_name().ok_or("This firmware file does not say which build it is, so the radio's updater would not take it.")?;
    step("Checking the radio", 0.02);
    let session = login(address, password).await.map_err(plain)?;
    let now = read_identity(&session).await.map_err(plain)?;
    if now.hardware_address.is_empty() || now.hardware_address != expected.hardware_address {
        return Err("Another radio answers at this address now. Search again.".to_string());
    }
    let _ = exec(&session, &crate::restore::clear_command(""), None, 120, &|_| false).await.map_err(plain)?;
    let look = "cat /proc/cmdline; echo '#ubi'; /usr/sbin/ubinfo /dev/ubi0 -a";
    let (_, out) = exec(&session, look, None, 30, &|_| false).await.map_err(plain)?;
    close(session).await;
    let out = String::from_utf8_lossy(&out).to_string();
    let (cmdline, ubinfo) = out.split_once("#ubi").unwrap_or((&out, ""));
    if cmdline.contains("cramfs_bak") {
        return Err(agent_refusal("refused running-from-backup-slot"));
    }
    let ubi = ubi_layout(ubinfo).ok_or("This radio's flash is laid out in a way the Toolkit does not know, so it installs nothing on it.")?;
    if !ubi.has_room(image.kernel_size, image.root_size) {
        return Err("The radio's flash does not have room for this firmware.".to_string());
    }
    ready_agent(address, password, &now, &|s: &str, p: f32| step(s, 0.02 + 0.08 * p)).await?;
    send_async(address, password, expected, image, &|p| {
        step("Sending the firmware to the radio", 0.1 + 0.25 * p);
        true
    })
    .await?;
    let session = login(address, password).await.map_err(plain)?;
    let before = read_identity(&session).await.map_err(plain)?;
    let answer = agent_say(&session, &format!("install {LINK}/{name}"), 30).await.map_err(plain)?;
    if !answer.starts_with("started") {
        let _ = exec(&session, &clean_command(""), None, 60, &|_| false).await;
        close(session).await;
        return Err(if answer.is_empty() { "The radio did not start the install. Nothing was changed.".to_string() } else { agent_refusal(&answer) });
    }
    // follow the radio's own updater until it restarts the radio; a lost connection is the restart beginning
    let begin = std::time::Instant::now();
    loop {
        if begin.elapsed() > Duration::from_secs(15 * 60) {
            return Err("The install has not finished in 15 minutes. Leave the radio switched on and look at its screen.".to_string());
        }
        tokio::time::sleep(Duration::from_secs(2)).await;
        let Ok(line) = agent_status(&session).await else { break };
        if line.starts_with("failed") || line.starts_with("error") {
            close(session).await;
            return Err("The radio could not install this firmware and kept the one it had. Its screen says what went wrong.".to_string());
        }
        if line.starts_with("restarting") {
            break;
        }
        if line.contains("UPDATE_VERIFY") {
            step("The radio is checking what it wrote", 0.8);
        } else if let Some(p) = percent(&line) {
            step(&format!("The radio is installing the firmware ({:.0}%). Leave it switched on.", p), 0.35 + 0.43 * p.min(100.0) / 100.0);
        } else {
            step("The radio is installing the firmware. Leave it switched on.", 0.36);
        }
    }
    close(session).await;
    let begin = std::time::Instant::now();
    while begin.elapsed() < Duration::from_secs(6 * 60) {
        step(&format!("The radio is restarting with its new firmware ({} seconds so far)", begin.elapsed().as_secs()), 0.85);
        tokio::time::sleep(Duration::from_secs(4)).await;
        let attempt = async {
            let s = login(address, password).await?;
            let id = read_identity(&s).await;
            if let Ok(ref id) = id {
                if id.boot_id != before.boot_id {
                    // the file has done its work: its room on the apps volume is given back
                    let _ = exec(&s, &clean_command(""), None, 60, &|_| false).await;
                }
            }
            close(s).await;
            id
        };
        if let Ok(Ok(id)) = tokio::time::timeout(Duration::from_secs(60), attempt).await {
            if id.hardware_address == expected.hardware_address && id.boot_id != before.boot_id {
                if id.firmware.trim() == image.version {
                    return Ok(id);
                }
                return Err(format!("The radio restarted but still has {}.", id.firmware.trim()));
            }
        }
    }
    Err("The radio has not come back in 6 minutes. It may have a new address, so search again.".to_string())
}

/// Installs a checked firmware file on the radio with nobody at it: puts the Toolkit's helper on the radio when it is
/// missing (one restart), sends the file, has the radio's own updater install it, and waits for the radio to come back
/// with the new version. `step` is told what is going on and how far along it is (0 to 1). The error is a whole plain
/// sentence. Blocks for several minutes; call it from a background thread.
pub fn install(address: Ipv4Addr, password: &str, expected: &Identity, image: &Image, step: &dyn Fn(&str, f32)) -> Result<Identity, String> {
    block(install_async(address, password, expected, image, step))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The output of a radio's own UBI state command.
    const RADIO1: &str = "ubi0:\nVolumes count:                           6\nLogical eraseblock size:                 129024\nAmount of available logical eraseblocks: 129 (16644096 bytes, 15.9 MiB)\n\nVolume ID:   0 (on ubi0)\nSize:        23 LEBs (2967552 bytes, 2.8 MiB)\nName:        kernel_bak\nVolume ID:   1 (on ubi0)\nSize:        106 LEBs (13676544 bytes, 13.0 MiB)\nName:        cramfs_bak\nVolume ID:   3 (on ubi0)\nSize:        25 LEBs (3225600 bytes, 3.1 MiB)\nName:        kernel\nVolume ID:   4 (on ubi0)\nSize:        114 LEBs (14708736 bytes, 14.0 MiB)\nName:        cramfs\nVolume ID:   5 (on ubi0)\nSize:        521 LEBs (67221504 bytes, 64.1 MiB)\nName:        sbdata\n";

    #[test]
    fn reads_the_radio_layout() {
        let ubi = ubi_layout(RADIO1).unwrap();
        assert_eq!((ubi.block, ubi.free), (129024, 129));
        assert_eq!(ubi.volumes["cramfs_bak"], 106);
        assert_eq!(ubi.volumes["sbdata"], 521);
    }

    #[test]
    fn room_counts_the_backup_slot() {
        let ubi = ubi_layout(RADIO1).unwrap();
        // 129 free + 129 in the backup slot = 258 blocks: a 3 MB kernel and a 14 MB root fit (139 blocks)
        assert!(ubi.has_room(3_225_600, 14_708_736));
        // 258 blocks hold at most 33,288,192 bytes
        assert!(!ubi.has_room(3_000_000, 31_000_000));
    }

    #[test]
    fn refuses_what_is_not_ubinfo() {
        assert_eq!(ubi_layout("ubinfo: error!"), None);
        assert_eq!(ubi_layout("Logical eraseblock size: 129024\nSize: 3 LEBs\nName: sbdata\n"), None);
    }

    /// A radio's flash from the lines of a reading: `names` in the order of their numbers, "-" for a number not in use.
    fn flash(names: &str, more: &str) -> Flash {
        let mtd: String = names.split_whitespace().enumerate().filter(|(_, n)| *n != "-").map(|(i, n)| format!("mtd{i}:\"{n}\",")).collect();
        let text = format!("mtd={mtd}\nmtd_files=0 0ro 1 1ro 2 3 4 5 6 7 8 9 9ro\nstarted_from=cramfs\n{more}");
        Flash::from_lines(&|k| text.lines().filter_map(|l| l.split_once('=')).filter(|(a, _)| *a == k).last().map(|(_, v)| v.to_string()).unwrap_or_default())
    }

    fn image_of(kernel: u64, root: u64) -> Image {
        Image { file_name: String::new(), machine: "baby".into(), version: "9.0.2 r17164".into(), revisions: vec![5], size: 0, kernel_size: kernel, root_size: root, data: Arc::new(Vec::new()) }
    }

    /// The partitions of a radio are what they are: only the numbers count, not which ones the Toolkit knows.
    #[test]
    fn an_update_that_the_radio_cannot_open_is_not_offered() {
        let numbers = |names: &str| flash(names, "").new_numbers();
        let fits = |f: &Flash| image_of(3_000_000, 14_000_000).room_on(f).is_ok();
        let base = "redboot ubi kernel cramfs ubifs";
        // as it left the factory; with the apps; with the apps and a kept kernel
        assert_eq!(numbers(&format!("{base} kernel_bak cramfs_bak")), [5, 6]);
        assert_eq!(numbers(&format!("{base} kernel_bak cramfs_bak sbdata")), [5, 6]);
        assert_eq!(numbers(&format!("{base} sbdata kernel_prev kernel_bak cramfs_bak")), [7, 8]);
        assert!(fits(&flash(&format!("{base} sbdata kernel_prev kernel_bak cramfs_bak"), "")));
        // one more of someone's own still fits, whatever it is called; a second does not
        assert_eq!(numbers(&format!("{base} sbdata kernel_prev music kernel_bak cramfs_bak")), [8, 9]);
        assert!(fits(&flash(&format!("{base} sbdata kernel_prev music kernel_bak cramfs_bak"), "")));
        assert!(!fits(&flash(&format!("{base} sbdata kernel_prev music x1 kernel_bak cramfs_bak"), "")));
        // the radio this was found on, before the first try and after it (what a failed update left goes first)
        let seen = "redboot ubi kernel cramfs ubifs kernel_stock902 kernel_bak sbdata kernel_p1v3 kernel_prev cramfs_bak";
        assert_eq!(numbers(seen), [6, 10]);
        assert_eq!(image_of(1, 1).room_on(&flash(seen, "")).unwrap_err(), "The radio contains too many flash partitions for a firmware update. Nothing was changed.");
        assert_eq!(numbers(&seen.replace("_bak", "_upg")), [6, 10]);
        // what a Restore left goes before the update too
        assert_eq!(numbers(&seen.replace("kernel_bak", "kernel_rst").replace("cramfs_bak", "cramfs_was")), [6, 10]);
        // a device file for that number, however it came there, is all the updater needs
        assert!(fits(&flash(seen, "mtd_files=0 1 2 3 4 5 6 7 8 9 10")));
        // a gap is filled first; many partitions with gaps low down are no obstacle
        assert_eq!(numbers("redboot ubi kernel cramfs ubifs - - a b c d e"), [5, 6]);
        // a radio that runs its second firmware: the first one is replaced
        let second = flash("redboot ubi kernel cramfs ubifs a b c d kernel_bak cramfs_bak", "started_from=cramfs_bak");
        assert_eq!(second.new_numbers(), [2, 3]);
        // nothing could be read: not judged
        assert!(fits(&Flash::default()));
    }

    #[test]
    fn an_update_without_room_is_not_offered() {
        let names = "redboot ubi kernel cramfs ubifs kernel_bak cramfs_bak";
        let with = |free: u64| flash(names, &format!("flash_free={free}\nflash_block=129024\nvolumes=kernel:25,cramfs:114,kernel_bak:25,cramfs_bak:114,ubifs:82,"));
        // 24 and 109 blocks are needed; the second firmware's 139 are free for it
        let image = image_of(3_000_000, 14_000_000);
        assert_eq!(image.room_on(&with(0)), Ok(()));
        // a smaller second firmware
        let small = |free: u64| Flash { volumes: vec![("kernel_bak".into(), 20), ("cramfs_bak".into(), 60)], ..with(free) };
        assert_eq!(image.room_on(&small(53)), Ok(()));
        assert_eq!(image.room_on(&small(0)).unwrap_err(), "The radio does not have enough free space. 17 MB is required, 9 MB is free.");
        assert!(image.room_on(&small(52)).is_err());
    }

    /// The radio answers with the new firmware before its last restart: that is not the end yet.
    #[test]
    fn an_update_ends_with_the_last_restart() {
        let poll = |up: u64, wifi: &str, guard: &str| poll_of(&format!("hw=00:04:20:aa:bb:cc\nfirmware=9.0.2 r17164\nboot=b\nupg=\nfailed=\nup={up}\nwifi={wifi}\nguard={guard}\n")).unwrap();
        let returns = "returns at the next restart (firmware 9.0.2 r17164)";
        let shows = "waiting: the start script of firmware 9.0.2 r17164 shows after the next restart; the package looks at it then";
        // the package restarts the radio by itself: before that, whatever the time since the start
        for guard in [returns, shows, ""] {
            assert_eq!(after(&poll(200, "once", guard)), After::Wait, "{guard}");
        }
        assert_eq!(after(&poll(20, "once", "in place")), After::Wait);
        assert_eq!(after(&poll(60, "once", "in place")), After::Nothing);
        // the package stays off on this firmware: nothing more comes
        assert_eq!(after(&poll(90, "once", "waiting: not for this radio: the kernel is another")), After::Nothing);
        // a package that waits for somebody to restart the radio
        assert_eq!((after(&poll(30, "old", returns)), after(&poll(90, "old", returns)), after(&poll(90, "old", "in place"))), (After::Wait, After::Restart, After::Nothing));
        // no package: the radio's start alone
        assert_eq!((after(&poll(59, "", "")), after(&poll(60, "", ""))), (After::Wait, After::Nothing));
        // a restart that never comes is not waited for without end
        let mut seen = Some(std::time::Instant::now() - LAST_RESTART - Duration::from_secs(1));
        assert_eq!(finished(&poll(300, "once", returns), &mut seen), Some(Ended::Installed));
        assert_eq!(finished(&poll(300, "once", returns), &mut None), None);
    }

    #[test]
    fn an_update_the_radio_gave_up_is_told_by_its_log() {
        let poll = |failed: &str| poll_of(&format!("hw=00:04:20:aa:bb:cc\nfirmware=9.0.2 r17164\nboot=b1\nupg=\nfailed={failed}\n")).unwrap();
        let old = "Dec 25 18:30:44 squeezeplay: ERROR Upgrade failed: a=b";
        assert_eq!(poll(old).failed, old);
        assert!(!refused(&poll(""), &poll("")) && !refused(&poll(old), &poll(old)) && !refused(&poll(old), &poll("")));
        assert!(refused(&poll(""), &poll(old)) && refused(&poll(old), &poll("Dec 25 18:36:45 squeezeplay: ERROR Upgrade failed: a=b")));
        assert_eq!(not_installed("9.0.2 r17164"), "The firmware was not installed. The radio still has Community Firmware 9.0.2 r17164.");
    }

    #[test]
    fn reads_the_version_in_a_file_name() {
        assert_eq!(version_of("baby_9.0.2_r17164.bin").as_deref(), Some("9.0.2 r17164"));
        for other in ["baby.bin", "left", "", "baby_9.0.2_r17164.bin.part", "baby_x_r1.bin", "baby_9.0.2_r1_2.bin"] {
            assert_eq!(version_of(other), None, "{other}");
        }
    }

    #[test]
    fn an_install_is_told_from_what_an_earlier_one_left() {
        let poll = |upg: &str| poll_of(&format!("hw=00:04:20:aa:bb:cc\nfirmware=9.0.2 r17160\nboot=a\nupg={upg}\n")).unwrap();
        // the first look decides nothing, whatever is there
        assert!(!begun(None, &poll("cramfs_upg kernel_upg")));
        // an earlier update's volumes stay as they are: no install
        assert!(!begun(Some(&poll("cramfs_upg kernel_upg")), &poll("cramfs_upg kernel_upg ")));
        // the updater removes them first; that alone is not yet the writing
        assert!(!begun(Some(&poll("cramfs_upg kernel_upg")), &poll("")));
        assert!(begun(Some(&poll("")), &poll("kernel_upg")));
        assert!(begun(Some(&poll("cramfs_upg kernel_upg")), &poll("kernel_upg")));
        // the volumes renamed at the end
        assert!(!begun(Some(&poll("cramfs_upg kernel_upg")), &poll("")));
        // an answer cut short is no answer
        assert_eq!(poll_of("hw=00:04:20:aa:bb:cc\nfirmware=\nboot=a\nupg=\n"), None);
        assert_eq!(poll_of("hw=00:04:20:aa:bb:cc\n"), None);
    }

    #[test]
    fn a_new_firmware_and_the_same_one_again() {
        let now = |firmware: &str, boot: &str| Poll { hw: "x".into(), firmware: firmware.into(), boot: boot.into(), ..Poll::default() };
        assert!(installed("9.0.2 r17160", "9.0.2 r17164", None, &now("9.0.2 r17164", "b")));
        assert!(!installed("9.0.2 r17160", "9.0.2 r17164", Some("a"), &now("9.0.2 r17160", "b")));
        // the version the radio already has: not before it was written and the radio restarted
        assert!(!installed("9.0.2 r17164", "9.0.2 r17164", None, &now("9.0.2 r17164", "a")));
        assert!(!installed("9.0.2 r17164", "9.0.2 r17164", Some("a"), &now("9.0.2 r17164", "a")));
        assert!(installed("9.0.2 r17164", "9.0.2 r17164", Some("a"), &now("9.0.2 r17164", "b")));
    }

    /// The commands as they go to the radio, for a test that runs them in the radio's shell.
    #[test]
    #[ignore]
    fn print_the_commands() {
        let root = std::env::var("UESR_ROOT").expect("UESR_ROOT");
        let out = std::env::var("UESR_OUT").expect("UESR_OUT");
        for (name, c) in [("ready", ready_command(&root)), ("clean", clean_command(&root)), ("poll", poll_command(&root))] {
            std::fs::write(Path::new(&out).join(name), c).unwrap();
        }
        let flash = &crate::IDENTIFY[crate::IDENTIFY.find("M=; while read").unwrap()..crate::IDENTIFY.find("KO=;").unwrap()];
        let flash = ["/proc/", "/dev/mtd", "/sys/class"].iter().fold(flash.to_string(), |t, p| t.replace(&format!(" {p}"), &format!(" {root}{p}")));
        std::fs::write(Path::new(&out).join("flash"), flash).unwrap();
        let f = crate::IDENTIFY.lines().find(|l| l.contains("firmware_file=")).unwrap_or(crate::IDENTIFY);
        let f = &f[f.find("F=`ls /media").unwrap()..];
        std::fs::write(Path::new(&out).join("file"), f[..f.find("$F\\\"; ").or(f.find("$F\"; ")).unwrap() + 3].replace("/media", &format!("{root}/media"))).unwrap();
    }

    #[test]
    fn reads_the_agent_lines() {
        assert_eq!(percent("installing UPDATE_DOWNLOAD 45"), Some(45.0));
        assert_eq!(percent("installing UPDATE_VERIFY "), None);
        assert!(agent_refusal("refused battery-low").contains("battery"));
    }
}
