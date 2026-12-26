// restore/board.rs - where a Restore is, for the lines under the row's title: what is being done, the bytes copied to this PC or sent to the radio, the speed, the time gone and the time the rest is expected to take
use crate::backup::{format_bytes, format_speed, format_time};
use std::cell::{Cell, RefCell};
use std::time::{Duration, Instant};

/// What the radio does in a second until it has been measured, or where it says nothing of how far it is: bytes read
/// and sent to this PC, bytes received and written, and bytes read for a checksum (from restores of a radio with
/// 21 MB of settings and apps, about four and a half minutes each).
const READS: f64 = 600_000.0;
const WRITES: f64 = 500_000.0;
const CHECKS: f64 = 1_100_000.0;
/// How long a radio takes to restart and answer again.
const RESTART: f64 = 110.0;
/// The time left is said once the Restore has run this long.
const TELL_AFTER: Duration = Duration::from_secs(20);
/// The row is told of new bytes at most this often.
const SHOW_EVERY: Duration = Duration::from_millis(250);

/// What is being done.
#[derive(Clone, Debug, PartialEq)]
enum Doing {
    /// A step without a counter: its sentence.
    Step(String),
    /// Copied to this PC, or checked there: the first line, without a full stop.
    Copy(String),
    /// Sent to the radio, or checked there.
    Send(String),
}

/// Bytes that move one way, and the time they took.
#[derive(Default)]
struct Meter {
    total: Cell<u64>,
    moved: Cell<u64>,
    time: Cell<Duration>,
    since: Cell<Option<Instant>>,
    /// The bytes whose checksum has been taken.
    checked: Cell<u64>,
}

impl Meter {
    fn begins(&self, now: Instant) {
        self.since.set(Some(now));
    }

    fn ends(&self, now: Instant) {
        if let Some(since) = self.since.take() {
            self.time.set(self.time.get() + now.duration_since(since));
        }
    }

    fn speed(&self, now: Instant) -> Option<f64> {
        let time = (self.time.get() + self.since.get().map(|s| now.duration_since(s)).unwrap_or_default()).as_secs_f64();
        (time >= 0.5 && self.moved.get() > 0).then(|| self.moved.get() as f64 / time)
    }

    fn left(&self) -> f64 {
        self.total.get().saturating_sub(self.moved.get()) as f64
    }
}

pub(super) struct Board<'a> {
    step: &'a dyn Fn(&str, f32),
    began: Instant,
    doing: RefCell<Doing>,
    /// When what is being done began: a checksum, a restart and the last comparison say nothing of how far they are.
    since: Cell<Instant>,
    copied: Meter,
    sent: Meter,
    /// The bytes of the kernel and the system that are checked after they are written.
    to_check: Cell<u64>,
    /// The bytes compared after the restart; none when that is over.
    to_compare: Cell<u64>,
    /// The restart: to come, under way since, over.
    restart: Cell<Restart>,
    bar: Cell<f32>,
    shown: Cell<Option<Instant>>,
}

#[derive(Clone, Copy, PartialEq)]
enum Restart {
    ToCome,
    Since(Instant),
    Over,
}

impl<'a> Board<'a> {
    pub fn new(step: &'a dyn Fn(&str, f32)) -> Board<'a> {
        let now = Instant::now();
        Board {
            step,
            began: now,
            doing: RefCell::new(Doing::Step(String::new())),
            since: Cell::new(now),
            copied: Meter::default(),
            sent: Meter::default(),
            to_check: Cell::new(0),
            to_compare: Cell::new(0),
            restart: Cell::new(Restart::ToCome),
            bar: Cell::new(0.0),
            shown: Cell::new(None),
        }
    }

    /// What there is to do, known once the radio and the backup have been compared: the bytes to copy to this PC (as
    /// many as the backup has, since the radio does not say), the kernel and system to write, the stores to write.
    pub fn plan(&self, copy: u64, firmware: u64, stores: u64) {
        self.copied.total.set(copy);
        self.sent.total.set(firmware + stores);
        self.to_check.set(firmware);
        self.to_compare.set(firmware + stores);
    }

    fn does(&self, doing: Doing) {
        self.since.set(Instant::now());
        *self.doing.borrow_mut() = doing;
        self.tell();
    }

    /// A step without a counter.
    pub fn step(&self, words: &str) {
        if *self.doing.borrow() != Doing::Step(words.to_string()) {
            self.does(Doing::Step(words.to_string()));
        }
    }

    pub fn copy_begins(&self, part: &str) {
        self.copied.begins(Instant::now());
        self.does(Doing::Copy(format!("Copying the radio's {part} to this PC first")));
    }

    pub fn copy_moved(&self, bytes: usize) {
        self.copied.moved.set(self.copied.moved.get() + bytes as u64);
        self.tell_sometimes();
    }

    pub fn copy_checks(&self, part: &str) {
        let doing = Doing::Copy(format!("Verifying the {part}"));
        if *self.doing.borrow() != doing {
            self.copied.ends(Instant::now());
            self.does(doing);
        }
    }

    /// One store is on this PC. `expected`: what it counted as before, in place of which its own size counts now.
    pub fn copy_ends(&self, expected: u64, bytes: u64) {
        self.copied.ends(Instant::now());
        self.copied.total.set(self.copied.total.get().saturating_sub(expected) + bytes);
        self.copied.checked.set(self.copied.checked.get() + bytes);
        // (a store read twice arrived twice)
        self.copied.moved.set(self.copied.checked.get());
    }

    pub fn send_begins(&self, part: &str, number: usize, of: usize) {
        self.sent.begins(Instant::now());
        self.does(Doing::Send(format!("Writing the {part} (part {number} of {of})")));
    }

    pub fn send_moved(&self, bytes: usize) {
        self.sent.moved.set(self.sent.moved.get() + bytes as u64);
        self.tell_sometimes();
    }

    pub fn send_ends(&self) {
        self.sent.ends(Instant::now());
    }

    pub fn send_checks(&self, part: &str, number: usize, of: usize) {
        self.does(Doing::Send(format!("Verifying the {part} (part {number} of {of})")));
    }

    pub fn send_checked(&self, bytes: u64) {
        self.sent.checked.set(self.sent.checked.get() + bytes);
        self.since.set(Instant::now());
    }

    pub fn restarts(&self) {
        self.restart.set(Restart::Since(Instant::now()));
        self.step("The radio is restarting.");
    }

    pub fn restarted(&self) {
        self.restart.set(Restart::Over);
    }

    /// The seconds the rest is expected to take: each thing still to do at the speed measured for it.
    fn left(&self, now: Instant) -> f64 {
        let here = now.duration_since(self.since.get()).as_secs_f64();
        let doing = self.doing.borrow();
        let checking = matches!(&*doing, Doing::Copy(w) | Doing::Send(w) if w.starts_with("Verifying"));
        // of a checksum under way, what the radio will have read by now
        let read = |on: bool, all: u64| all as f64 - if on { (here * CHECKS).min(all as f64) } else { 0.0 };
        let copy_unchecked = self.copied.total.get().saturating_sub(self.copied.checked.get());
        let sent_unchecked = self.to_check.get().saturating_sub(self.sent.checked.get());
        let restart = match self.restart.get() {
            Restart::ToCome => RESTART,
            Restart::Since(t) => (RESTART - now.duration_since(t).as_secs_f64()).max(5.0),
            Restart::Over => 0.0,
        };
        let comparing = self.restart.get() == Restart::Over;
        self.copied.left() / self.copied.speed(now).unwrap_or(READS)
            + read(checking && matches!(&*doing, Doing::Copy(_)), copy_unchecked) / CHECKS
            + self.sent.left() / self.sent.speed(now).unwrap_or(WRITES)
            + read(checking && matches!(&*doing, Doing::Send(_)), sent_unchecked) / CHECKS
            + restart
            + (read(comparing, self.to_compare.get()) / CHECKS).max(if comparing { 2.0 } else { 0.0 })
    }

    fn words(&self, now: Instant) -> String {
        let gone = now.duration_since(self.began);
        let counted = |line: &str, moved: String, meter: &Meter| {
            format!(
                "{}\n{}\naverage transfer speed {}\nelapsed: {}  remaining: {}",
                line,
                moved,
                meter.speed(now).map(format_speed).unwrap_or_else(|| "-- B/s".to_string()),
                format_time(gone),
                if gone >= TELL_AFTER { format_time(Duration::from_secs_f64(self.left(now))) } else { "--".to_string() }
            )
        };
        match &*self.doing.borrow() {
            Doing::Step(words) => format!("{}\nelapsed: {}", words, format_time(gone)),
            Doing::Copy(line) => counted(line, format!("received {} of about {}", format_bytes(self.copied.moved.get()), format_bytes(self.copied.total.get().max(self.copied.moved.get()))), &self.copied),
            Doing::Send(line) => counted(line, format!("sent {} of {}", format_bytes(self.sent.moved.get()), format_bytes(self.sent.total.get())), &self.sent),
        }
    }

    /// Tells the row where the Restore is. The bar never goes back when the rest turns out to take longer.
    pub fn tell(&self) {
        let now = Instant::now();
        self.shown.set(Some(now));
        let gone = now.duration_since(self.began).as_secs_f64();
        self.bar.set(self.bar.get().max((gone / (gone + self.left(now)).max(1.0)).min(0.99) as f32));
        (self.step)(&self.words(now), self.bar.get());
    }

    fn tell_sometimes(&self) {
        if self.shown.get().is_none_or(|t| t.elapsed() >= SHOW_EVERY) {
            self.tell();
        }
    }
}

/// Does `work` and calls `tick` every second meanwhile, so that the times go on while the radio says nothing.
pub(super) async fn with_ticks<T>(work: impl std::future::Future<Output = T>, tick: &dyn Fn()) -> T {
    let mut work = std::pin::pin!(work);
    let mut every = tokio::time::interval(Duration::from_secs(1));
    every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    std::future::poll_fn(|cx| {
        while every.poll_tick(cx).is_ready() {
            tick();
        }
        work.as_mut().poll(cx)
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The lines of each kind of step, and a time left that goes down as the parts are done.
    #[test]
    fn what_the_row_says() {
        let said = RefCell::new(Vec::<(String, f32)>::new());
        let step = |words: &str, part: f32| said.borrow_mut().push((words.to_string(), part));
        let mut b = Board::new(&step);
        b.step("Checking the backup on this PC.");
        assert_eq!(said.borrow().last().unwrap().0, "Checking the backup on this PC.\nelapsed: 0s");
        b.plan(20 << 20, 16 << 20, 20 << 20);
        b.copy_begins("settings");
        b.copy_moved(3 << 20);
        let now = b.began;
        assert_eq!(b.words(now), "Copying the radio's settings to this PC first\nreceived 3.0 MB of about 20.0 MB\naverage transfer speed -- B/s\nelapsed: 0s  remaining: --");
        let before = b.left(now);
        b.copy_checks("settings");
        assert!(b.words(now).starts_with("Verifying the settings\nreceived 3.0 MB of about 20.0 MB\n"));
        // the store was smaller than the backup's: the rest counts as before
        b.copy_ends(4 << 20, 3 << 20);
        assert_eq!((b.copied.total.get(), b.copied.moved.get()), (19 << 20, 3 << 20));
        assert!(b.left(now) < before);
        // a minute later, 6 MB sent in 10 seconds
        b.began = now.checked_sub(Duration::from_secs(72)).unwrap();
        b.copied.moved.set(19 << 20);
        b.copied.checked.set(19 << 20);
        b.send_begins("system", 2, 4);
        b.sent.moved.set(6 << 20);
        b.sent.since.set(None);
        b.sent.time.set(Duration::from_secs(10));
        // 30 MB at 0.6 MB/s, 16 MB and 36 MB of checksums, the restart: 50 + 15 + 34 + 110 seconds
        assert_eq!(b.words(now), "Writing the system (part 2 of 4)\nsent 6.0 MB of 36.0 MB\naverage transfer speed 614.4 kB/s\nelapsed: 1m 12s  remaining: 3m 29s");
        let before = b.left(now);
        b.send_checked(3 << 20);
        b.restarts();
        assert!(b.left(now) < before);
        assert!(said.borrow().last().unwrap().0.starts_with("The radio is restarting.\nelapsed: "));
        b.sent.moved.set(36 << 20);
        b.sent.checked.set(16 << 20);
        b.restarted();
        b.step("Comparing the radio with the backup.");
        let last = b.left(b.since.get());
        assert!((30.0..40.0).contains(&last), "{last}");
        // the bar never went back, and is not full before the end
        assert!(said.borrow().windows(2).all(|w| w[0].1 <= w[1].1) && said.borrow().last().unwrap().1 <= 0.99);
    }

    /// The tick goes on while the work waits, and the work's answer comes back.
    #[test]
    fn the_time_goes_on() {
        let n = Cell::new(0);
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let answer = runtime.block_on(with_ticks(
            async {
                tokio::time::sleep(Duration::from_millis(1300)).await;
                7
            },
            &|| n.set(n.get() + 1),
        ));
        assert_eq!((answer, n.get()), (7, 2));
    }
}
