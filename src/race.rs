//! A race over iroh: two diggers on the same LAN (or anywhere, by an invite
//! ticket the host pastes to the rival), the same cave from the same seed, side
//! by side. First out wins.
//!
//! - **Each side plays its own cave** and sends the commands it played, a byte a
//!   tick (`encode_cmd`), with a marker where it began the cave again after
//!   dying. The other side runs them on its own copy of the rival's cave, so
//!   the rival is drawn as it really played, not from snapshots; `Check`
//!   compares the two copies now and then and logs any difference.
//! - **The race clock is ticks**: every tick played counts, dead or alive, and a
//!   start again costs the time it took. Who got out first is decided from the
//!   two tick counts the same way on both sides, whatever either machine's clock
//!   or the network does: out at fewer ticks wins, the same count is a tie.
//! - **The verdict** comes as soon as it is certain: out, once the rival's copy
//!   has passed your count without getting out; beaten, once your own count
//!   passes the rival's. A rival who leaves before getting out forfeits.
//!
//! The race state lives here; `main.rs` drives the screens.

use crate::cave::Cave;
use crate::engine::{Cmd, Dir, Phase, World};
use crate::lan;
use crate::net::{self, Evt, Net};
use crate::proto::Msg;
use log::{info, warn};
use std::time::{Duration, Instant};

/// In the move stream: the cave began again (after dying or the clock).
pub const RESTART: u8 = 0xFF;
const MOVES_EVERY: Duration = Duration::from_millis(50);
const CHECK_EVERY: Duration = Duration::from_secs(1);
const PING_EVERY: Duration = Duration::from_secs(2);

/// A command as one byte: 0 nothing, 1 to 4 up, down, left, right, plus 8 to snap.
pub fn encode_cmd(c: Cmd) -> u8 {
    let d = match c.dir {
        None => 0,
        Some(Dir::Up) => 1,
        Some(Dir::Down) => 2,
        Some(Dir::Left) => 3,
        Some(Dir::Right) => 4,
    };
    d | if c.snap { 8 } else { 0 }
}

pub fn decode_cmd(b: u8) -> Cmd {
    let dir = match b & 7 {
        1 => Some(Dir::Up),
        2 => Some(Dir::Down),
        3 => Some(Dir::Left),
        4 => Some(Dir::Right),
        _ => None,
    };
    Cmd { dir, snap: b & 8 != 0 }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Stage {
    /// Host, join on the LAN, or join by ticket.
    Choose,
    /// Host, waiting for a rival.
    Hosting,
    /// Guest, picking a race from the LAN.
    Browsing,
    /// Guest, typing or pasting the host's invite ticket.
    Ticket,
    /// Guest, dialling the picked host.
    Joining,
    /// Connected, waiting for the host's cave.
    Waiting,
    /// In a race (the cave runs on the session's own screens).
    Racing,
    /// The connection is gone; `note` says why.
    Gone,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Verdict {
    Won,
    Lost,
    Tie,
}

/// Who got out first, from the two tick counts (`None`: not out). The same
/// answer from both sides, the other way round.
pub fn verdict(mine: Option<u64>, theirs: Option<u64>, my_ticks: u64, their_ticks: u64, rival_left: bool) -> Option<Verdict> {
    match (mine, theirs) {
        (Some(m), Some(t)) => Some(match m.cmp(&t) {
            std::cmp::Ordering::Less => Verdict::Won,
            std::cmp::Ordering::Greater => Verdict::Lost,
            std::cmp::Ordering::Equal => Verdict::Tie,
        }),
        // out: certain once the rival has played as long without getting out
        (Some(m), None) => (their_ticks >= m || rival_left).then_some(Verdict::Won),
        // not out: beaten once the rival's count is passed
        (None, Some(t)) => (my_ticks >= t).then_some(Verdict::Lost),
        (None, None) => rival_left.then_some(Verdict::Won),
    }
}

pub struct Race {
    pub net: Option<Net>,
    pub host: bool,
    pub me: String,
    pub rival: Option<String>,
    pub stage: Stage,
    pub note: String,
    /// On the choose screen: host, LAN, ticket.
    pub choice: usize,
    listener: Option<lan::Listener>,
    pub found: Vec<lan::Found>,
    pub pick: usize,
    /// Host: the invite ticket, once the network has one.
    pub ticket: Option<String>,
    /// Guest: the ticket typed or pasted so far.
    pub typed: String,
    /// This race: the cave (its place in the campaign), level and seed.
    pub round: u32,
    pub cave: usize,
    pub level: u32,
    pub seed: u64,
    /// Races won: mine, theirs.
    pub wins: [u32; 2],
    pub me_ready: bool,
    pub rival_ready: bool,
    /// The race clock is running.
    pub go: bool,
    /// Race ticks played, mine and (as far as their moves have come) theirs.
    pub my_ticks: u64,
    pub their_ticks: u64,
    /// Out after this many race ticks.
    pub mine: Option<u64>,
    pub theirs: Option<u64>,
    pub rival_left: bool,
    pub result: Option<Verdict>,
    /// The rival's cave, played from their moves.
    pub rival_world: Option<World>,
    rival_cave: Option<Cave>,
    /// Starts again, mine and theirs.
    pub restarts: [u32; 2],
    /// Their `Check`s that did not match our copy.
    pub mismatches: u32,
    outbox: Vec<u8>,
    last_moves: Instant,
    last_check: Instant,
    last_ping: Instant,
}

/// The name shown to the rival: the login name.
pub fn my_name() -> String {
    std::env::var("USER").or_else(|_| std::env::var("USERNAME")).ok().filter(|n| !n.is_empty()).unwrap_or_else(|| "digger".into())
}

impl Race {
    fn new(host: bool, stage: Stage) -> Race {
        let now = Instant::now();
        Race {
            net: None,
            host,
            me: my_name(),
            rival: None,
            stage,
            note: String::new(),
            choice: 0,
            listener: None,
            found: Vec::new(),
            pick: 0,
            ticket: None,
            typed: String::new(),
            round: 0,
            cave: 0,
            level: 1,
            seed: 0,
            wins: [0; 2],
            me_ready: false,
            rival_ready: false,
            go: false,
            my_ticks: 0,
            their_ticks: 0,
            mine: None,
            theirs: None,
            rival_left: false,
            result: None,
            rival_world: None,
            rival_cave: None,
            restarts: [0; 2],
            mismatches: 0,
            outbox: Vec::new(),
            last_moves: now,
            last_check: now,
            last_ping: now,
        }
    }

    /// The first screen: host, or join on the LAN or by ticket.
    pub fn choose() -> Race {
        info!("race: choosing");
        Race::new(false, Stage::Choose)
    }

    pub fn start_hosting(&mut self) {
        self.host = true;
        self.stage = Stage::Hosting;
        self.net = Some(Net::host(self.me.clone()));
        self.note = "opening the network...".into();
        info!("race: hosting as {}", self.me);
    }

    pub fn start_browsing(&mut self) {
        self.host = false;
        self.stage = Stage::Browsing;
        match lan::Listener::start(lan::PORT) {
            Ok(l) => self.listener = Some(l),
            Err(e) => self.note = format!("can't listen on the LAN: {e}"),
        }
        info!("race: browsing the LAN as {}", self.me);
    }

    pub fn start_ticket(&mut self) {
        self.host = false;
        self.stage = Stage::Ticket;
        self.typed.clear();
        self.note.clear();
        info!("race: typing a ticket");
    }

    /// Refresh the list of races on the LAN (guest, browsing).
    pub fn refresh(&mut self) {
        if let Some(l) = &self.listener {
            self.found = l.hosts();
            self.pick = self.pick.min(self.found.len().saturating_sub(1));
        }
    }

    /// Guest: dial a host by its invite ticket. A bad ticket leaves the stage
    /// alone and says why.
    pub fn join_ticket(&mut self, ticket: &str) -> bool {
        match net::decode_ticket(ticket) {
            Ok(addr) => {
                info!("race: joining by ticket, host {}", addr.id);
                self.net = Some(Net::join(addr, self.me.clone()));
                self.listener = None;
                self.stage = Stage::Joining;
                self.note = "dialling the host...".into();
                true
            }
            Err(why) => {
                info!("race: ticket refused: {why}");
                self.note = why;
                false
            }
        }
    }

    pub fn join_picked(&mut self) {
        let Some(f) = self.found.get(self.pick).cloned() else { return };
        info!("race: joining {} at {}", f.beacon.name, f.from);
        self.net = Some(Net::join(f.addr(), self.me.clone()));
        self.rival = Some(f.beacon.name.clone());
        self.listener = None;
        self.stage = Stage::Joining;
        self.note = format!("dialling {}...", f.beacon.name);
    }

    pub fn send(&mut self, m: Msg) {
        if let Some(n) = &self.net {
            n.send(net::Cmd::Broadcast(m));
        }
    }

    pub fn poll(&mut self) -> Option<Evt> {
        self.net.as_ref()?.poll()
    }

    pub fn rival_name(&self) -> &str {
        self.rival.as_deref().unwrap_or("rival")
    }

    /// A new race on `cave` (already loaded by the caller) at `level`, `seed`.
    pub fn begin(&mut self, round: u32, index: usize, cave: &Cave, level: u32, seed: u64) {
        info!("race: round {round}, cave {} ({:?}) level {level} seed {seed}", index + 1, cave.name);
        (self.round, self.cave, self.level, self.seed) = (round, index, level, seed);
        self.stage = Stage::Racing;
        self.me_ready = false;
        self.rival_ready = false;
        self.go = false;
        (self.my_ticks, self.their_ticks) = (0, 0);
        (self.mine, self.theirs, self.result) = (None, None, None);
        self.restarts = [0; 2];
        self.outbox.clear();
        self.rival_cave = Some(cave.clone());
        self.rival_world = Some(World::new(cave, level, seed));
        if let Some(n) = &self.net {
            n.send(net::Cmd::Beacon { players: 2, in_game: true });
        }
    }

    /// Host: the next race's settings, sent to the rival and begun here.
    pub fn host_start(&mut self, index: usize, cave: &Cave, level: u32, seed: u64) {
        let round = self.round + 1;
        self.send(Msg::Start { round, cave: index as u32, level, seed, wins: self.wins });
        self.begin(round, index, cave, level, seed);
    }

    /// The card is read: ready to dig. The host starts the clock once both are.
    pub fn ready(&mut self) {
        if self.me_ready {
            return;
        }
        self.me_ready = true;
        self.send(Msg::Ready);
        info!("race: ready");
        self.maybe_go();
    }

    fn maybe_go(&mut self) {
        if self.host && self.me_ready && self.rival_ready && !self.go {
            self.send(Msg::Go);
            self.go = true;
            info!("race: go");
        }
    }

    /// One tick of my cave was played with `cmd`; `out` if it took me out.
    pub fn played(&mut self, cmd: Cmd, world: &World) {
        self.outbox.push(encode_cmd(cmd));
        self.my_ticks += 1;
        if world.phase == Phase::Won && self.mine.is_none() {
            self.mine = Some(self.my_ticks);
            info!("race: out after {} ticks", self.my_ticks);
            self.flush(world, true);
            self.send(Msg::Out { ticks: self.my_ticks });
        }
        self.settle();
    }

    /// My cave began again.
    pub fn restarted(&mut self) {
        self.outbox.push(RESTART);
        self.restarts[0] += 1;
        info!("race: start again ({}), {} ticks in", self.restarts[0], self.my_ticks);
    }

    /// Send the moves played since the last time (now and then, or `now`),
    /// with a check of my cave after them once a second.
    pub fn flush(&mut self, world: &World, now: bool) {
        let t = Instant::now();
        if self.outbox.is_empty() || (!now && t.duration_since(self.last_moves) < MOVES_EVERY) {
            return;
        }
        let moves = std::mem::take(&mut self.outbox);
        self.send(Msg::Moves(moves));
        self.last_moves = t;
        self.last_ping = t;
        if t.duration_since(self.last_check) >= CHECK_EVERY {
            self.last_check = t;
            self.send(Msg::Check { tick: self.my_ticks, digest: world.digest() });
        }
    }

    /// Keep the link warm when nothing else is going.
    pub fn keep_up(&mut self) {
        let t = Instant::now();
        if t.duration_since(self.last_ping) >= PING_EVERY {
            self.last_ping = t;
            self.send(Msg::Ping);
        }
    }

    /// The rival's moves, played on our copy of their cave.
    pub fn their_moves(&mut self, moves: &[u8]) {
        let (Some(w), Some(cave)) = (&mut self.rival_world, &self.rival_cave) else { return };
        for &b in moves {
            if b == RESTART {
                *w = World::new(cave, self.level, self.seed);
                self.restarts[1] += 1;
                continue;
            }
            if w.phase == Phase::Won {
                continue;
            }
            w.tick(decode_cmd(b));
            self.their_ticks += 1;
            if w.phase == Phase::Won && self.theirs.is_none() {
                self.theirs = Some(self.their_ticks);
                info!("race: rival out after {} ticks (our copy)", self.their_ticks);
            }
        }
        self.settle();
    }

    /// Their check: our copy of their cave after `tick` ticks should match.
    pub fn their_check(&mut self, tick: u64, digest: u64) {
        let Some(w) = &self.rival_world else { return };
        if tick == self.their_ticks && w.digest() != digest {
            self.mismatches += 1;
            warn!("race: our copy of the rival's cave differs at tick {tick} ({} so far)", self.mismatches);
        }
    }

    /// Their word that they got out: it decides, whatever our copy says.
    pub fn their_out(&mut self, ticks: u64) {
        if self.theirs != Some(ticks) {
            if self.theirs.is_some() {
                warn!("race: rival says out at {ticks}, our copy said {:?}", self.theirs);
            }
            self.theirs = Some(ticks);
        }
        self.their_ticks = self.their_ticks.max(ticks);
        self.settle();
    }

    /// The rival is gone.
    pub fn rival_gone(&mut self) {
        self.rival_left = true;
        self.settle();
    }

    /// Decide the race once it is certain, and count it once.
    fn settle(&mut self) {
        if self.result.is_some() || self.stage != Stage::Racing || !self.go {
            return;
        }
        let Some(v) = verdict(self.mine, self.theirs, self.my_ticks, self.their_ticks, self.rival_left) else { return };
        self.result = Some(v);
        match v {
            Verdict::Won => self.wins[0] += 1,
            Verdict::Lost => self.wins[1] += 1,
            Verdict::Tie => {}
        }
        info!("race: round {} {:?} (mine {:?}, theirs {:?}), wins {:?}", self.round, v, self.mine, self.theirs, self.wins);
    }

    /// A message from the rival. Returns a race the host started, for the
    /// session to set up: (round, cave, level, seed).
    pub fn on_msg(&mut self, msg: Msg) -> Option<(u32, usize, u32, u64)> {
        match msg {
            Msg::Welcome { name } => {
                info!("race: in {name}'s race");
                self.rival = Some(name);
                self.stage = Stage::Waiting;
                self.note = String::new();
            }
            Msg::Reject { reason } => {
                info!("race: refused: {reason}");
                self.stage = Stage::Gone;
                self.note = reason;
            }
            Msg::Start { round, cave, level, seed, wins } if !self.host => {
                // the host's tally, seen from our side
                self.wins = [wins[1], wins[0]];
                return Some((round, cave as usize, level, seed));
            }
            Msg::Ready => {
                self.rival_ready = true;
                self.maybe_go();
            }
            Msg::Go if !self.host => {
                self.go = true;
                info!("race: go");
            }
            Msg::Moves(m) => self.their_moves(&m),
            Msg::Check { tick, digest } => self.their_check(tick, digest),
            Msg::Out { ticks } => self.their_out(ticks),
            _ => {}
        }
        None
    }

    /// A network event. Returns a race to set up, as `on_msg`.
    pub fn on_event(&mut self, e: Evt) -> Option<(u32, usize, u32, u64)> {
        match e {
            Evt::Hosting => self.note = "waiting for a rival to join...".into(),
            Evt::Ticket(t) => {
                info!("race: ticket ready");
                self.ticket = Some(t);
            }
            Evt::Connected => self.note = "connected, waiting for the host...".into(),
            Evt::Failed(why) => {
                info!("race: network failed: {why}");
                self.stage = Stage::Gone;
                self.note = why;
            }
            Evt::ClientJoined { name } => {
                info!("race: {name} joined");
                self.rival = Some(name);
                self.rival_left = false;
                let me = self.me.clone();
                self.send(Msg::Welcome { name: me });
                self.stage = Stage::Waiting;
            }
            Evt::ClientMsg { msg } | Evt::HostMsg(msg) => return self.on_msg(msg),
            Evt::ClientLeft | Evt::Disconnected => {
                info!("race: {} left", self.rival_name());
                self.rival_gone();
                if self.stage != Stage::Racing {
                    self.stage = Stage::Gone;
                }
                self.note = format!("{} left the race", self.rival_name());
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cave;
    use crate::engine::Rng;
    use crate::proto;

    #[test]
    fn commands_fit_a_byte() {
        for dir in [None, Some(Dir::Up), Some(Dir::Down), Some(Dir::Left), Some(Dir::Right)] {
            for snap in [false, true] {
                let c = Cmd { dir, snap };
                assert_eq!(decode_cmd(encode_cmd(c)), c);
                assert_ne!(encode_cmd(c), RESTART);
            }
        }
    }

    #[test]
    fn the_verdict_is_the_same_from_both_sides() {
        let flip = |v: Option<Verdict>| {
            v.map(|v| match v {
                Verdict::Won => Verdict::Lost,
                Verdict::Lost => Verdict::Won,
                Verdict::Tie => Verdict::Tie,
            })
        };
        for (m, t) in [(Some(100), Some(120)), (Some(130), Some(120)), (Some(50), Some(50))] {
            assert_eq!(verdict(m, t, 200, 200, false), flip(verdict(t, m, 200, 200, false)));
        }
        assert_eq!(verdict(Some(100), Some(120), 100, 120, false), Some(Verdict::Won));
        assert_eq!(verdict(Some(100), Some(100), 100, 100, false), Some(Verdict::Tie));
        // out first, but their copy has not caught up yet: not certain
        assert_eq!(verdict(Some(100), None, 100, 80, false), None);
        assert_eq!(verdict(Some(100), None, 100, 100, false), Some(Verdict::Won));
        // still digging when their count is passed: beaten
        assert_eq!(verdict(None, Some(90), 89, 90, false), None);
        assert_eq!(verdict(None, Some(90), 90, 90, false), Some(Verdict::Lost));
        // a rival leaving before getting out forfeits
        assert_eq!(verdict(None, None, 10, 5, true), Some(Verdict::Won));
    }

    /// Two machines simulated: each plays its own cave and sends its moves, as
    /// encoded on the wire, to the other, which plays them on its copy. The
    /// copies must match the real caves tick for tick, through a start again,
    /// and both sides must agree who got out first.
    #[test]
    fn two_machines_keep_the_same_caves_and_agree_who_won() {
        let index = 0;
        let c = cave::load(index);
        let (level, seed) = (2, 4242);
        let mut a = Race::new(true, Stage::Racing);
        let mut b = Race::new(false, Stage::Racing);
        for r in [&mut a, &mut b] {
            r.begin(1, index, &c, level, seed);
            r.go = true;
        }
        let (mut wa, mut wb) = (World::new(&c, level, seed), World::new(&c, level, seed));
        let mut ra = Rng::new(1);
        let mut rb = Rng::new(2);
        let wire = |moves: Vec<u8>| match proto::decode(&proto::encode(&Msg::Moves(moves))) {
            Some(Msg::Moves(m)) => m,
            other => panic!("{other:?}"),
        };
        let pick = |r: &mut Rng| {
            let d = [None, Some(Dir::Up), Some(Dir::Down), Some(Dir::Left), Some(Dir::Right)][(r.next() % 5) as usize];
            Cmd { dir: d, snap: r.next().is_multiple_of(11) }
        };
        for t in 0..3000u64 {
            let (ca, cb) = (pick(&mut ra), pick(&mut rb));
            wa.tick(ca);
            a.played(ca, &wa);
            wb.tick(cb);
            b.played(cb, &wb);
            // A starts again now and then, as after a death
            if t == 900 || wa.can_retry() {
                wa = World::new(&c, level, seed);
                a.restarted();
            }
            if wb.can_retry() {
                wb = World::new(&c, level, seed);
                b.restarted();
            }
            // every few ticks the moves cross the wire
            if t % 3 == 2 {
                let (ma, mb) = (std::mem::take(&mut a.outbox), std::mem::take(&mut b.outbox));
                b.their_moves(&wire(ma));
                a.their_moves(&wire(mb));
                assert_eq!(b.rival_world.as_ref().unwrap().digest(), wa.digest(), "B's copy of A at tick {t}");
                assert_eq!(a.rival_world.as_ref().unwrap().digest(), wb.digest(), "A's copy of B at tick {t}");
                let (da, db) = (wa.digest(), wb.digest());
                b.their_check(a.my_ticks, da);
                a.their_check(b.my_ticks, db);
            }
        }
        assert_eq!((a.mismatches, b.mismatches), (0, 0));
        assert!(a.restarts[0] >= 1 && b.restarts[1] == a.restarts[0], "the start again crossed: {:?} {:?}", a.restarts, b.restarts);
        // now A gets out at a made-up count, B is still digging: both agree
        a.mine = Some(a.my_ticks);
        b.their_out(a.my_ticks);
        a.their_ticks = a.my_ticks;
        a.settle();
        b.settle();
        assert_eq!(a.result, Some(Verdict::Won));
        assert_eq!(b.result, Some(Verdict::Lost));
        assert_eq!((a.wins, b.wins), ([1, 0], [0, 1]));
    }

    /// The whole way over the real network on this machine: host, ticket, join,
    /// the host's cave, ready, go, moves, out.
    #[test]
    fn a_race_over_the_network() {
        fn pump(r: &mut Race) -> Option<(u32, usize, u32, u64)> {
            let mut started = None;
            while let Some(e) = r.poll() {
                if let Some(s) = r.on_event(e) {
                    started = Some(s);
                }
            }
            started
        }
        let until = Instant::now() + Duration::from_secs(30);
        let mut host = Race::choose();
        host.start_hosting();
        while host.ticket.is_none() {
            assert!(Instant::now() < until, "no ticket");
            pump(&mut host);
            std::thread::sleep(Duration::from_millis(20));
        }
        let mut guest = Race::choose();
        assert!(guest.join_ticket(&host.ticket.clone().unwrap()));
        while guest.stage != Stage::Waiting || host.stage != Stage::Waiting {
            assert!(Instant::now() < until, "not connected: {:?} {:?}", host.stage, guest.stage);
            pump(&mut host);
            pump(&mut guest);
            std::thread::sleep(Duration::from_millis(20));
        }
        let c = cave::load(0);
        host.host_start(0, &c, 1, 77);
        let mut started = None;
        while started.is_none() {
            assert!(Instant::now() < until, "no start");
            started = pump(&mut guest);
            std::thread::sleep(Duration::from_millis(20));
        }
        let (round, index, level, seed) = started.unwrap();
        assert_eq!((round, index, level, seed), (1, 0, 1, 77));
        guest.begin(round, index, &c, level, seed);
        host.ready();
        guest.ready();
        while !(host.go && guest.go) {
            assert!(Instant::now() < until, "no go");
            pump(&mut host);
            pump(&mut guest);
            std::thread::sleep(Duration::from_millis(20));
        }
        // the guest digs for a while; the host's copy follows
        let mut w = World::new(&c, level, seed);
        for k in 0..120u32 {
            let cmd = Cmd { dir: [None, Some(Dir::Right), Some(Dir::Down)][(k / 7 % 3) as usize], snap: false };
            w.tick(cmd);
            guest.played(cmd, &w);
        }
        guest.flush(&w, true);
        while host.their_ticks < 120 {
            assert!(Instant::now() < until, "moves did not arrive: {}", host.their_ticks);
            pump(&mut host);
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(host.rival_world.as_ref().unwrap().digest(), w.digest());
        // the guest walks away: the host wins by forfeit
        drop(guest);
        while host.result.is_none() {
            assert!(Instant::now() < until, "the forfeit never came");
            pump(&mut host);
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(host.result, Some(Verdict::Won));
    }
}
