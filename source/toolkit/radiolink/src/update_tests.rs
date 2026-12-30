// update_tests.rs - a whole firmware update by a copied file, over real SSH connections on this PC: a small server plays the radio (its answers to the Toolkit's commands, the updater's volumes, the restart, the new firmware), and firmware::send, watch and take_off run against it
// The tests' radios listen on a free port: port 22 can be taken or refused.
use super::*;
use crate::firmware::{self, Ended, Watched};
use russh::server::{self, Auth, ChannelOpenHandle, Msg};
use russh::{Channel, ChannelId};
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap};
use std::sync::Mutex;

/// The ports of the stand-in radios, by their addresses.
pub static PORTS: Mutex<BTreeMap<Ipv4Addr, u16>> = Mutex::new(BTreeMap::new());

pub fn ssh_port(address: Ipv4Addr) -> u16 {
    PORTS.lock().unwrap().get(&address).copied().unwrap_or(22)
}

/// The radio's side: what it holds and has been asked.
#[derive(Default)]
struct State {
    firmware: String,
    boot: u32,
    file: Vec<u8>,
    /// The file stands under its name (not only the part being copied).
    whole: bool,
    /// The apps volume is mounted.
    mounted: bool,
    free_kb: u64,
    /// What each look of the watching finds, in order; the last one stays.
    looks: Vec<Look>,
    looked: usize,
    /// This many cleanings fail before one works.
    clean_fails: usize,
    cleaned: usize,
    /// The bytes arrive changed.
    garble: bool,
    /// The last line of its log about an update that failed.
    failed: String,
    /// Its Wi-Fi package, as the watching reads it.
    wifi: &'static str,
}

#[derive(Clone)]
enum Look {
    Volumes(&'static str),
    /// The connection breaks: the radio restarts, with this firmware.
    Restart(&'static str),
    /// The new firmware runs, so many seconds after the start, and its Wi-Fi package has found this.
    Started(u32, &'static str),
    /// No answer: the radio is not on the network.
    Away,
    /// The updater gives up: a new line in the radio's log.
    Refuse(&'static str),
}

struct Radio {
    state: Arc<Mutex<State>>,
    commands: HashMap<ChannelId, (String, Vec<u8>)>,
}

const HW: &str = "00:04:20:aa:bb:cc";

impl Radio {
    /// The answer to one command, with what came on its standard input; none: the connection breaks.
    fn answer(&self, command: &str, input: Vec<u8>) -> Option<(u32, String)> {
        let mut s = self.state.lock().unwrap();
        let name = if s.whole { "baby_9.0.2_r17164.bin" } else if !s.file.is_empty() { "left" } else { "" };
        Some(if command == "sh" && String::from_utf8_lossy(&input).contains("hardware_address=") {
            (0, format!("model= Logitech MX25 Baby Board\nrevision= 0005\nfirmware={}\nhardware_address={HW}\nboot_id=b{}\nfirmware_file={name}\napps_laid={}\n", s.firmware, s.boot, if s.mounted { "yes" } else { "no" }))
        } else if command.starts_with("grep -q ' /mnt/sbdata '") {
            if !s.mounted {
                return Some((3, String::new()));
            }
            s.file.clear();
            s.whole = false;
            (0, format!("{}\n", s.free_kb))
        } else if command.starts_with("cat > ") {
            s.file = input;
            if s.garble {
                s.file[1000] ^= 1;
            }
            (0, String::new())
        } else if command.starts_with("md5sum ") {
            (0, format!("{:x}\n", md5::compute(&s.file)))
        } else if command.starts_with("mv ") {
            s.whole = true;
            (0, String::new())
        } else if command.starts_with("V=/mnt/sbdata") {
            if s.clean_fails > 0 {
                s.clean_fails -= 1;
                return Some((4, String::new()));
            }
            s.file.clear();
            s.whole = false;
            s.cleaned += 1;
            (0, String::new())
        } else if command.contains("echo \"upg=") {
            let look = s.looks[s.looked.min(s.looks.len() - 1)].clone();
            s.looked += 1;
            match look {
                Look::Volumes(v) => (0, format!("hw={HW}\nfirmware={}\nboot=b{}\nupg={v}\nfailed={}\nwifi={}\n", s.firmware, s.boot, s.failed, s.wifi)),
                Look::Away => return None,
                Look::Started(up, guard) => (0, format!("hw={HW}\nfirmware={}\nboot=b{}\nupg=\nfailed=\nup={up}\nwifi=once\nguard={guard}\n", s.firmware, s.boot)),
                Look::Refuse(line) => {
                    s.failed = line.to_string();
                    (0, format!("hw={HW}\nfirmware={}\nboot=b{}\nupg=cramfs_upg kernel_upg \nfailed={}\n", s.firmware, s.boot, s.failed))
                }
                Look::Restart(f) => {
                    s.firmware = f.to_string();
                    s.failed.clear();
                    s.boot += 1;
                    s.mounted = false;
                    return None;
                }
            }
        } else {
            (0, String::new())
        })
    }
}

impl server::Handler for Radio {
    type Error = russh::Error;

    async fn auth_password(&mut self, _: &str, _: &str) -> Result<Auth, Self::Error> {
        Ok(Auth::Accept)
    }

    async fn channel_open_session(&mut self, _: Channel<Msg>, reply: ChannelOpenHandle, _: &mut server::Session) -> Result<(), Self::Error> {
        reply.accept().await;
        Ok(())
    }

    async fn exec_request(&mut self, channel: ChannelId, data: &[u8], session: &mut server::Session) -> Result<(), Self::Error> {
        self.commands.insert(channel, (String::from_utf8_lossy(data).to_string(), Vec::new()));
        session.channel_success(channel)?;
        Ok(())
    }

    async fn data(&mut self, channel: ChannelId, data: &[u8], _: &mut server::Session) -> Result<(), Self::Error> {
        if let Some(c) = self.commands.get_mut(&channel) {
            c.1.extend_from_slice(data);
        }
        Ok(())
    }

    async fn channel_eof(&mut self, channel: ChannelId, session: &mut server::Session) -> Result<(), Self::Error> {
        let Some((command, input)) = self.commands.remove(&channel) else { return Ok(()) };
        let Some((code, out)) = self.answer(&command, input) else { return Err(russh::Error::Disconnect) };
        session.data(channel, out.into_bytes())?;
        session.exit_status_request(channel, code)?;
        session.close(channel)?;
        Ok(())
    }
}

/// A radio at an address of this PC that nothing else uses; it answers for as long as the test's process runs.
fn radio(last: u8, state: State) -> (Ipv4Addr, Arc<Mutex<State>>) {
    radio_on(0, last, state)
}

/// The same on a port of its own; 0: any free one.
fn radio_on(port: u16, last: u8, state: State) -> (Ipv4Addr, Arc<Mutex<State>>) {
    let address = Ipv4Addr::new(127, 77, 0, last);
    let state = Arc::new(Mutex::new(state));
    let (theirs, (ready, up)) = (state.clone(), std::sync::mpsc::channel());
    std::thread::spawn(move || {
        tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(async move {
            let key = russh::keys::PrivateKey::from(russh::keys::ssh_key::private::Ed25519Keypair::from_seed(&[7; 32]));
            let config = Arc::new(server::Config { keys: vec![key], ..Default::default() });
            let listener = tokio::net::TcpListener::bind((address, port)).await.expect("a port of a loopback address");
            PORTS.lock().unwrap().insert(address, listener.local_addr().unwrap().port());
            ready.send(()).unwrap();
            loop {
                let (stream, _) = listener.accept().await.unwrap();
                let (config, handler) = (config.clone(), Radio { state: theirs.clone(), commands: HashMap::new() });
                tokio::spawn(async move {
                    if let Ok(running) = server::run_stream(config, stream, handler).await {
                        let _ = running.await;
                    }
                });
            }
        })
    });
    up.recv().unwrap();
    (address, state)
}

fn image() -> firmware::Image {
    let data: Vec<u8> = (0..1_500_000u32).map(|i| (i.wrapping_mul(2_654_435_761) >> 13) as u8).collect();
    firmware::Image {
        file_name: "baby_9.0.2_r17164.bin".into(),
        machine: "baby".into(),
        version: "9.0.2 r17164".into(),
        revisions: vec![5, 7],
        size: data.len() as u64,
        kernel_size: 1,
        root_size: 1,
        data: Arc::new(data),
    }
}

fn running(firmware: &str, looks: Vec<Look>) -> State {
    State { firmware: firmware.into(), boot: 1, mounted: true, free_kb: 40_000, looks, ..State::default() }
}

/// Goes on for about 15 seconds: a following that does not end by itself fails its test then.
fn limit() -> impl Fn() -> bool {
    let end = std::time::Instant::now() + std::time::Duration::from_secs(15);
    move || std::time::Instant::now() < end
}

fn expected() -> Identity {
    Identity { model: "Logitech MX25 Baby Board".into(), hardware_revision: Some(5), hardware_address: HW.to_uppercase(), ..Identity::default() }
}

#[test]
fn a_whole_update_by_a_copied_file() {
    use Look::*;
    // an earlier update that failed left its volumes; the updater removes them, writes its own, renames, restarts
    let left = "cramfs_upg kernel_upg ";
    let looks = vec![Volumes(left), Volumes(left), Volumes(""), Volumes("kernel_upg "), Volumes(left), Volumes(""), Restart("9.0.2 r17164"), Started(25, "returns at the next restart (firmware 9.0.2 r17164)"), Restart("9.0.2 r17164"), Started(20, "in place"), Started(61, "in place")];
    let (address, state) = radio(1, State { clean_fails: 2, ..running("9.0.2 r17160", looks) });
    let image = image();
    let parts = RefCell::new(Vec::new());
    let now = firmware::send(address, "x", &expected(), &image, &|p| {
        parts.borrow_mut().push(p);
        true
    })
    .unwrap();
    assert_eq!((now.firmware_file.as_str(), state.lock().unwrap().file == *image.data), ("baby_9.0.2_r17164.bin", true));
    assert!(parts.borrow().windows(2).all(|w| w[0] <= w[1]) && *parts.borrow().last().unwrap() == 1.0);

    let told = RefCell::new(Vec::new());
    let done = firmware::watch(address, "x", HW, "9.0.2 r17160", "9.0.2 r17164", &|w| told.borrow_mut().push(w), &limit());
    assert_eq!(done, Ok(Ended::Installed));
    // the file stays where it is until the last restart is over
    assert_eq!(*told.borrow(), [Watched::Ready, Watched::Installing, Watched::Finishing, Watched::Finishing]);
    assert_eq!(state.lock().unwrap().boot, 3);
    // the volume could not be mounted twice; the third time the file went
    let s = state.lock().unwrap();
    assert_eq!((s.file.len(), s.whole, s.cleaned, s.clean_fails), (0, false, 1, 0));
}

#[test]
fn a_stop_and_a_radio_without_room() {
    let image = image();
    // Stop halfway: said so, and the part that arrived is taken off
    let (address, state) = radio(2, running("9.0.2 r17160", vec![Look::Volumes("")]));
    let why = firmware::send(address, "x", &expected(), &image, &|p| p < 0.5).unwrap_err();
    assert!(why.contains("stopped"), "{why}");
    assert_eq!(state.lock().unwrap().cleaned, 1);
    // Stop while the radio lists it: the watching ends, and the file is taken off by the caller
    firmware::send(address, "x", &expected(), &image, &|_| true).unwrap();
    let asked = Cell::new(0);
    let go = || {
        asked.set(asked.get() + 1);
        asked.get() < 12
    };
    assert_eq!(firmware::watch(address, "x", HW, "9.0.2 r17160", "9.0.2 r17164", &|_| {}, &go), Ok(Ended::Stopped));
    assert_eq!(firmware::take_off(address, "x").unwrap().firmware_file, "");
    assert_eq!(state.lock().unwrap().cleaned, 2);

    let (address, state) = radio(3, State { free_kb: 3000, ..running("9.0.2 r17160", vec![Look::Volumes("")]) });
    let why = firmware::send(address, "x", &expected(), &image, &|_| true).unwrap_err();
    assert_eq!(why, "The radio does not have enough free space. 6 MB is required, 2 MB is free.");
    assert_eq!(state.lock().unwrap().cleaned, 1);
    state.lock().unwrap().free_kb = 40_000;
    state.lock().unwrap().garble = true;
    let why = firmware::send(address, "x", &expected(), &image, &|_| true).unwrap_err();
    assert_eq!((why.as_str(), state.lock().unwrap().cleaned), ("The file was not copied correctly. Try again.", 2));
    state.lock().unwrap().mounted = false;
    let why = firmware::send(address, "x", &expected(), &image, &|_| true).unwrap_err();
    assert_eq!(why, "The apps are not running on this radio. Restart the radio and try again.");
}

const NOT: &str = "The firmware was not installed. The radio still has Community Firmware 9.0.2 r17160.";

/// The radio's updater gives a copied file up: said at once, and the file is taken off. A line of an earlier update is none.
#[test]
fn a_copied_file_the_radio_refuses() {
    use Look::*;
    let looks = vec![Volumes(""), Volumes("kernel_upg "), Volumes("cramfs_upg kernel_upg "), Refuse("Dec 25 18:36:45 Upgrade failed: x"), Volumes("")];
    let (address, state) = radio(5, State { failed: "Dec 25 18:30:44 Upgrade failed: x".into(), ..running("9.0.2 r17160", looks) });
    firmware::send(address, "x", &expected(), &image(), &|_| true).unwrap();
    let told = RefCell::new(Vec::new());
    let done = firmware::watch(address, "x", HW, "9.0.2 r17160", "9.0.2 r17164", &|w| told.borrow_mut().push(w), &limit());
    assert_eq!(done, Err(NOT.to_string()));
    assert_eq!(*told.borrow(), [Watched::Ready, Watched::Installing]);
    let s = state.lock().unwrap();
    assert_eq!((s.file.len(), s.cleaned), (0, 1));
}

/// The radio stays off the network after its restart: told once with a Wi-Fi package that waits for a restart, and the
/// following goes on until the user has restarted the radio. With one that restarts the radio by itself it is not told
/// that soon.
#[test]
fn a_radio_that_does_not_come_back_to_the_network() {
    use Look::*;
    let run = |last: u8, wifi: &'static str| {
        let mut looks = vec![Volumes(""), Volumes("kernel_upg "), Restart("9.0.2 r17164")];
        looks.extend(vec![Away; 12]);
        looks.push(Started(70, "in place"));
        let (address, _) = radio(last, State { wifi, ..running("9.0.2 r17160", looks) });
        firmware::send(address, "x", &expected(), &image(), &|_| true).unwrap();
        let told = RefCell::new(Vec::new());
        let done = firmware::watch(address, "x", HW, "9.0.2 r17160", "9.0.2 r17164", &|w| told.borrow_mut().push(w), &limit());
        assert_eq!(done, Ok(Ended::Installed));
        told.into_inner()
    };
    assert_eq!(run(9, "old"), [Watched::Ready, Watched::Installing, Watched::Lost, Watched::Installing]);
    assert_eq!(run(10, "once"), [Watched::Ready, Watched::Installing]);
}

/// A firmware the radio downloads: taken, refused, and stopped by the user.
#[test]
fn a_served_firmware_is_followed_to_its_end() {
    use Look::*;
    let old = "Dec 25 18:30:44 Upgrade failed: x";
    let served = |last: u8, looks: Vec<Look>, stop_after: u32| {
        let (address, state) = radio(last, State { failed: old.into(), ..running("9.0.2 r17160", looks) });
        let asked = Cell::new(0);
        let go = || {
            asked.set(asked.get() + 1);
            asked.get() < stop_after
        };
        // the download takes a while; the radio is asked once before it and not again until it is over
        let before = Cell::new(0);
        let downloaded = || {
            let over = asked.get() > 20;
            if !over {
                before.set(state.lock().unwrap().looked);
            }
            over
        };
        let done = firmware::watch_served(address, "x", HW, "9.0.2 r17160", "9.0.2 r17164", &downloaded, &|w| assert_eq!(w, Watched::Finishing), &go);
        assert_eq!(before.get(), 1);
        done
    };
    assert_eq!(served(6, vec![Volumes(""), Volumes("cramfs_upg kernel_upg "), Restart("9.0.2 r17164"), Started(30, "returns at the next restart (firmware 9.0.2 r17164)"), Restart("9.0.2 r17164"), Started(70, "in place")], 600), Ok(Ended::Installed));
    assert_eq!(served(7, vec![Volumes(""), Volumes("cramfs_upg kernel_upg "), Refuse("Dec 25 18:36:45 Upgrade failed: x"), Volumes("")], 600), Err(NOT.to_string()));
    assert_eq!(served(8, vec![Volumes(""), Volumes("cramfs_upg kernel_upg ")], 60), Ok(Ended::Stopped));
}

/// Not a test: two radios that answer for UESR_PLAY_SECONDS, for trying the finished program on them. 127.77.0.11 takes
/// an update and restarts; 127.77.0.12 lists it and nobody starts it. The program looks for them on port 22. At the end it prints what each was left with.
#[test]
#[ignore]
fn play_two_radios() {
    use Look::*;
    let both = "cramfs_upg kernel_upg ";
    let mut looks = vec![Volumes(""); 6];
    looks.extend([Volumes("kernel_upg "), Volumes(both), Volumes(both), Volumes(""), Restart("9.0.2 r17164"), Started(25, "returns at the next restart (firmware 9.0.2 r17164)"), Started(29, "returns at the next restart (firmware 9.0.2 r17164)"), Restart("9.0.2 r17164"), Started(30, "in place"), Started(70, "in place")]);
    let radios = [radio_on(22, 11, running("9.0.2 r17160", looks)), radio_on(22, 12, running("9.0.2 r17160", vec![Volumes("")]))];
    let seconds = std::env::var("UESR_PLAY_SECONDS").ok().and_then(|s| s.parse().ok()).unwrap_or(30);
    std::thread::sleep(std::time::Duration::from_secs(seconds));
    for (address, state) in radios {
        let s = state.lock().unwrap();
        println!("{address}: {}, starts {}, file {} bytes, taken off {} times", s.firmware, s.boot, s.file.len(), s.cleaned);
    }
}

/// Another radio answers at the address: nothing is taken off it, whatever it runs.
#[test]
fn another_radio_at_the_address_is_left_alone() {
    let (address, state) = radio(4, running("9.0.2 r17164", vec![Look::Volumes("")]));
    let asked = Cell::new(0);
    let go = || {
        asked.set(asked.get() + 1);
        asked.get() < 30
    };
    assert_eq!(firmware::watch(address, "x", "00:04:20:11:22:33", "9.0.2 r17160", "9.0.2 r17164", &|_| {}, &go), Ok(Ended::Stopped));
    assert_eq!(state.lock().unwrap().cleaned, 0);
}
