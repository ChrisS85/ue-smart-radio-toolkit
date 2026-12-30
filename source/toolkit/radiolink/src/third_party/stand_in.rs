// third_party/stand_in.rs - for the tests: a folder that stands for a radio (stand_in.sh), as a Radio the Toolkit's commands run on, with the ways a connection or the power can fail. On Linux in this computer's own shell, on Windows in WSL; with UESR_TEST_BB (a command that runs the radio's BusyBox) under the radio's own shell and programs.
use crate::apps::Radio;
use crate::LinkError;
use russh::server::{self, Auth, ChannelOpenHandle, Msg};
use russh::{Channel, ChannelId};
use std::collections::{HashMap, VecDeque};
use std::io::{Read, Write};
use std::net::Ipv4Addr;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;
use std::time::Duration;

const SCRIPT: &str = include_str!("stand_in.sh");
pub const HARDWARE: &str = "00:04:20:AA:BB:CC";

/// Runs a program where the stand-in radios are: here, or in WSL.
fn there(args: &[&str]) -> Command {
    let mut c = Command::new(if cfg!(windows) { "wsl" } else { args[0] });
    c.args(if cfg!(windows) { &["-e"][..] } else { &[] }).args(if cfg!(windows) { args } else { &args[1..] });
    c.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(if std::env::var_os("UESR_TEST_STDERR").is_some() { Stdio::inherit() } else { Stdio::null() });
    c
}

/// Runs it with `input`: its exit and what it printed.
pub fn output(args: &[&str], input: &[u8]) -> (u32, Vec<u8>) {
    let mut child = there(args).spawn().expect("a shell for the stand-in radio");
    let (mut to, mut from) = (child.stdin.take().unwrap(), child.stdout.take().unwrap());
    let mut out = Vec::new();
    std::thread::scope(|s| {
        // a command that ends early does not take the rest
        s.spawn(move || {
            let _ = to.write_all(input);
        });
        from.read_to_end(&mut out).unwrap();
    });
    (child.wait().unwrap().code().unwrap_or(255) as u32, out)
}

/// What happens on the radio when it is asked how long it is up (`since`).
#[derive(Clone, Debug)]
pub enum Event {
    /// So many seconds.
    Up(u32),
    /// The connection breaks: the radio starts again, in this way and with so many seconds behind it.
    Restarts(&'static str, u32),
}

pub struct StandIn {
    /// The work folder; the radio's / is `r` in it.
    pub w: String,
    bb: String,
    /// The Toolkit does not get through any more: after a cut-off it was closed, or the PC went off.
    pub away: bool,
    /// After a cut-off the Toolkit connects again, and the radio has gone on (or has started again).
    pub comes_back: Option<&'static str>,
    pub restarts: usize,
    /// One byte of the copy of this app is changed on the way.
    pub spoil: Option<String>,
    /// The answer to the first command with these words does not arrive, although it was carried out.
    pub unheard: Option<String>,
    /// So many commands with these words do not get to the radio.
    pub lost: Option<(String, usize)>,
    /// So many restarts that are asked for do not get to it.
    pub restarts_lost: usize,
    /// The radio restarts, but the Toolkit does not hear of it.
    pub restart_unheard: bool,
    /// Done once, before the first command with these words: a line for the shell.
    pub before: Option<(String, String)>,
    pub events: VecDeque<Event>,
    /// Every command sent.
    pub sent: Vec<String>,
}

impl StandIn {
    pub fn new() -> StandIn {
        static N: AtomicU32 = AtomicU32::new(0);
        let w = format!("/var/tmp/uesr_3rd_{}_{}", std::process::id(), N.fetch_add(1, Ordering::SeqCst));
        let s = StandIn { w, bb: std::env::var("UESR_TEST_BB").unwrap_or_default(), away: false, comes_back: None, restarts: 0, spoil: None, unheard: None, lost: None, restarts_lost: 0, restart_unheard: false, before: None, events: VecDeque::new(), sent: Vec::new() };
        // as a file of its own: a checkout can have given this one Windows line ends
        let file = format!("{}.sh", s.w);
        assert_eq!(output(&["sh", "-c", &format!("cat > {file}")], SCRIPT.replace('\r', "").as_bytes()).0, 0);
        s.host(&["make"]);
        s
    }

    /// One of stand_in.sh's own verbs.
    pub fn host(&self, words: &[&str]) -> String {
        let file = format!("{}.sh", self.w);
        let mut args = vec!["sh", &file, words[0], &self.w, &self.bb];
        args.extend(&words[1..]);
        let (code, out) = output(&args, b"");
        assert_eq!(code, 0, "{words:?}");
        String::from_utf8_lossy(&out).trim().to_string()
    }

    /// A line for this computer's shell, with R, V and U as the radio's folders.
    pub fn sh(&self, line: &str) -> String {
        self.host(&["do", line])
    }

    /// The files the radio's interface sees of these apps: "path=content" each.
    pub fn files(&self) -> Vec<String> {
        self.host(&["show"]).lines().map(str::to_string).collect()
    }
}

/// Plays the radio of a stand-in over SSH: a login, and each command run in its folder, where a radio has its /. A restart
/// breaks the connection.
#[derive(Clone)]
pub struct Played {
    pub w: String,
    pub bb: String,
    commands: HashMap<ChannelId, (String, Vec<u8>)>,
}

impl Played {
    fn answer(&self, command: &str, input: Vec<u8>) -> Option<(u32, Vec<u8>)> {
        let root = format!("{}/r", self.w);
        let file = format!("{}.sh", self.w);
        let host = |line: &str| String::from_utf8_lossy(&output(&["sh", &file, "do", &self.w, &self.bb, line], b"").1).trim().to_string();
        let said = |text: String| Some((0, text.into_bytes()));
        if command == "sh" && String::from_utf8_lossy(&input).contains("hardware_address=") {
            // the reading of the radio itself has no folder to look in: what it would find
            let apps = host("sed -n 1p $R/etc/standaloneradioapps/VERSION");
            return said(format!(
                "model= Logitech MX25 Baby Board\nrevision= 0005\nfirmware=9.0.2 r17164\nkernel=2.6.26.8-rt16\nkernel_build=#2 PREEMPT RT hf Fri Dec 25 12:00 EST 2026\nname=Radio-1\nhardware_address={HARDWARE}\nboot_id={}\napps_package={apps}\napps_on=yes\napps_laid=yes\napps_running={apps}\nflash_bad=0\nflash_spare=10\napplets=AirPlay StandaloneBase StandaloneRadio\nfree_storage_kb=5120\nfree_applets_kb=40000\nnetwork=Home\nsignal_dbm=-55\n",
                host("cat $R/proc/sys/kernel/random/boot_id")
            ));
        }
        if command.contains("/standaloneradioapps/state.sh") {
            return said("fits=yes\ninstalled=1.0.21\n".to_string());
        }
        if command.contains("/ar6000/state.sh") {
            return said("fits=yes\ninstalled=2.2.1.385_hf\n".to_string());
        }
        if command == "sync; reboot" {
            output(&["sh", &file, "start", &self.w, &self.bb, "normal"], b"");
            return None;
        }
        // the Toolkit names the paths of a radio
        let command = ["/tmp/", "/proc/uptime", "/mnt/sbdata/"].iter().fold(command.to_string(), |c, p| c.replace(p, &format!("{root}{p}")));
        let input = match input.strip_prefix(b"R=\n") {
            Some(rest) => [format!("R='{root}'\n").as_bytes(), rest].concat(),
            None => input,
        };
        Some(output(&["sh", &file, "run", &self.w, &self.bb, &command], &input))
    }
}

impl server::Handler for Played {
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
        session.data(channel, out)?;
        session.exit_status_request(channel, code)?;
        session.close(channel)?;
        Ok(())
    }
}

impl StandIn {
    /// The radio on the network, at an address of this PC and `port` (0: any free one), from `after` on; it answers for as
    /// long as the test's process runs.
    pub fn play(&self, last: u8, port: u16, after: Duration) -> Ipv4Addr {
        let address = Ipv4Addr::new(127, 77, 1, last);
        let played = Played { w: self.w.clone(), bb: self.bb.clone(), commands: HashMap::new() };
        // below the ports the system gives to connections that go out: one of those that asks for a port nobody listens on yet
        // can be given that very port, and then it is connected to itself
        let free = |p: &u16| std::net::TcpListener::bind((address, *p)).is_ok();
        let port = if port != 0 { port } else { (20_000..30_000).cycle().skip(std::process::id() as usize % 10_000).take(10_000).find(free).expect("a free port") };
        let (ready, up) = std::sync::mpsc::channel();
        crate::update_tests::PORTS.lock().unwrap().insert(address, port);
        std::thread::spawn(move || {
            std::thread::sleep(after);
            tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap().block_on(async move {
                let key = russh::keys::PrivateKey::from(russh::keys::ssh_key::private::Ed25519Keypair::from_seed(&[7; 32]));
                let config = Arc::new(server::Config { keys: vec![key], ..Default::default() });
                let listener = tokio::net::TcpListener::bind((address, port)).await.expect("the port that was free");
                let _ = ready.send(());
                loop {
                    let (stream, _) = listener.accept().await.unwrap();
                    let (config, handler) = (config.clone(), played.clone());
                    tokio::spawn(async move {
                        if let Ok(running) = server::run_stream(config, stream, handler).await {
                            let _ = running.await;
                        }
                    });
                }
            })
        });
        if after.is_zero() {
            up.recv().expect("the port could not be opened");
        }
        address
    }
}

impl Drop for StandIn {
    fn drop(&mut self) {
        output(&["sh", "-c", &format!("rm -rf {} {}.sh", self.w, self.w)], b"");
    }
}

impl Radio for StandIn {
    fn root(&self) -> String {
        format!("{}/r", self.w)
    }

    async fn exec(&mut self, command: &str, input: Option<&[u8]>, _: u64, _: &dyn Fn(usize) -> bool) -> Result<(Option<u32>, Vec<u8>), LinkError> {
        let lost = || LinkError::Other("lost (test)".to_string());
        if self.away {
            return Err(lost());
        }
        self.sent.push(command.to_string());
        if let Some((_, left)) = self.lost.as_mut().filter(|(words, left)| *left > 0 && command.contains(words.as_str())) {
            *left -= 1;
            return Err(lost());
        }
        if let Some((_, line)) = self.before.take_if(|(words, _)| command.contains(words.as_str())) {
            self.sh(&line);
        }
        if command.ends_with(" since") {
            match self.events.pop_front() {
                Some(Event::Up(n)) => drop(self.sh(&format!("echo {n}.50 1.00 > $R/proc/uptime"))),
                Some(Event::Restarts(how, up)) => {
                    self.host(&["start", how, &up.to_string()]);
                    return Err(lost());
                }
                None => {}
            }
        }
        let mut input = input.unwrap_or_default().to_vec();
        if self.spoil.as_ref().is_some_and(|f| command.ends_with(&format!("take {f}"))) {
            let at = input.windows(8).position(|w| w == b"-- meta\n").expect("the content of its Meta file");
            input[at] ^= 1;
        }
        let file = format!("{}.sh", self.w);
        let (code, out) = output(&["sh", &file, "run", &self.w, &self.bb, command], &input);
        if code == 200 {
            self.host(&["disarm"]);
            match self.comes_back {
                Some("") => {}
                Some(how) => drop(self.host(&["start", how])),
                None => self.away = true,
            }
            return Err(lost());
        }
        if self.unheard.take_if(|words| command.contains(words.as_str())).is_some() {
            return Err(lost());
        }
        Ok((Some(code), out))
    }

    async fn reconnect(&mut self) -> Result<(), LinkError> {
        if self.away { Err(LinkError::NoAnswer("away (test)".to_string())) } else { Ok(()) }
    }

    async fn restart(&mut self, _: &dyn Fn(&str, f32)) -> Result<(), LinkError> {
        let lost = || Err(LinkError::Other("lost (test)".to_string()));
        if self.away {
            return lost();
        }
        if self.restarts_lost > 0 {
            self.restarts_lost -= 1;
            return lost();
        }
        self.restarts += 1;
        self.host(&["start", "normal"]);
        if std::mem::take(&mut self.restart_unheard) { lost() } else { Ok(()) }
    }
}
