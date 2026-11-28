//! Moraen: dig through the till, collect the diamonds, get out before the cave
//! comes down on you. A spiritual successor to the 1984 cave-digging classic, with
//! its engine rebuilt faithfully and everything you see our own.
//!
//! Run: `cargo run --release [-- --cave 1-20] [--level 1-5] [--glyphs | --pixels]
//! [--zoom g|4|6|8|12|16|18|24]` (`RUST_LOG=debug cargo run --release 2>moraen.log`
//! for a session log). Graphics: `--glyphs` for characters, `--pixels` for
//! half-blocks (after uXo); without either, half-blocks when the whole cave fits and
//! characters when not. In the game `G` switches between the two, `+`/`-` change the
//! size, `0` goes back to automatic. Without a terminal: `cargo run -- --frame N
//! [--moves RRDD..] [--cave C] [--level L] [--size 80x24] [--zoom Z] [--ppm out.ppm]` plays N
//! ticks (moves `U D L R`, `.` to wait, lowercase to snap) and prints the screen as
//! text, or writes it as an image (one pixel per half-block).

mod audio;
#[cfg(test)]
mod bot;
mod browse;
mod cave;
mod editor;
mod engine;
mod font;
mod glyph;
mod import;
mod input;
mod lan;
mod music;
mod net;
mod pixel;
mod proto;
mod race;
mod save;

use audio::{Audio, Sfx};
use cave::Cave;
use engine::{Cmd, Dir, Event, Phase, World};
use glyph::Camera;
use input::Input;
use pixel::Zoom;
use race::{Race, Stage, Verdict};
use log::{debug, info};
use ratatui::buffer::Buffer;
use ratatui::crossterm::event::{self, Event as TermEvent, KeyboardEnhancementFlags, PopKeyboardEnhancementFlags, PushKeyboardEnhancementFlags};
use ratatui::crossterm::execute;
use ratatui::crossterm::terminal::supports_keyboard_enhancement;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use std::io;
use std::rc::Rc;
use std::time::{Duration, Instant};

const FRAME: Duration = Duration::from_millis(16);
const AMBER: Color = Color::Rgb(255, 176, 0);
const GREEN: Color = Color::Rgb(80, 255, 120);
const DIM: Color = Color::Rgb(120, 120, 130);
const LIVES: u32 = 3;
const MAX_LIVES: u32 = 9;
const LIFE_EVERY: u32 = 500;
/// Frames of the opening curtain before it lifts all at once (BD1: 69 rounds).
const CURTAIN_ROUNDS: u32 = 69;

fn main() -> io::Result<()> {
    env_logger::Builder::from_default_env().format_timestamp_millis().init();
    let args: Vec<String> = std::env::args().collect();
    let arg = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).map(String::as_str);
    let level = arg("--level").and_then(|v| v.parse().ok()).unwrap_or(1u32).clamp(1, 5);
    // a cave by its place in the campaign, from 1, counting intermissions
    let cave = arg("--cave").and_then(|v| v.parse::<usize>().ok()).map(|c| c.clamp(1, cave::FILES.len()) - 1);
    let flag = |name: &str| args.iter().any(|a| a == name);
    let mut gfx = if flag("--glyphs") {
        Gfx::Glyphs
    } else if flag("--pixels") {
        Gfx::Pixels
    } else {
        Gfx::Auto
    };
    let mut zoom = None;
    match arg("--zoom").and_then(Zoom::parse) {
        Some(Zoom::GLYPH) => gfx = Gfx::Glyphs,
        Some(z) => (gfx, zoom) = (Gfx::Pixels, Some(z)),
        None => {}
    }
    // cave files and folders to play: anything on the line that is not an option
    let with_value = ["--level", "--cave", "--zoom", "--frame", "--moves", "--size", "--ppm", "--list", "--join", "--seed"];
    if let Some(s) = arg("--seed").and_then(|v| v.parse().ok()) {
        let _ = SEED.set(s);
        info!("seed {s} for every cave");
    }
    let paths: Vec<std::path::PathBuf> = args.iter().enumerate().skip(1).filter(|(i, a)| !a.starts_with('-') && !with_value.contains(&args[i - 1].as_str())).map(|(_, a)| a.into()).collect();
    if let Some(p) = arg("--list") {
        return list_caves(std::path::Path::new(p));
    }
    let browse_first = !paths.is_empty();
    let _ = browse::PATHS.set(paths);
    if let Some(n) = arg("--frame") {
        let size = arg("--size").and_then(|s| s.split_once('x')).and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?)));
        return frame_dump(n.parse().unwrap_or(0), arg("--moves").unwrap_or(""), cave.unwrap_or(0), level, size.unwrap_or((80, 24)), (gfx, zoom), arg("--ppm"));
    }
    let audio = Audio::new(flag("--mute"), flag("--no-music"));
    // a race straight from the command line: host one, or join by ticket
    let begin = match arg("--join") {
        Some(t) => Begin::Join(t.to_string()),
        None if flag("--host") => Begin::Host,
        None => Begin::Menu,
    };
    run(cave, level, (gfx, zoom), audio, browse_first, begin)
}

/// `--list PATH`: what Moraen makes of the cave files there, without playing.
fn list_caves(path: &std::path::Path) -> io::Result<()> {
    for set in import::load(path) {
        match set {
            Ok(s) => {
                let by = if s.author.is_empty() { String::new() } else { format!(" by {}", s.author) };
                println!("{}{by} ({}): {} caves, {} not playable", s.name, s.source.display(), s.caves.len(), s.skipped.len());
                for c in &s.caves {
                    println!("  {:<32} {:>3}x{:<3} quota {:>3} time {:>3}{}", c.name, c.w, c.h, c.quotas[0], c.times[0], if c.intermission { "  intermission" } else { "" });
                }
                for (n, why) in &s.skipped {
                    println!("  {n:<32} not playable: {why}");
                }
            }
            Err((p, e)) => println!("{}: {e}", p.display()),
        }
    }
    Ok(())
}

/// `--seed N`: every cave starts from this seed, so a run can be played again
/// exactly (recordings, bug reports).
static SEED: std::sync::OnceLock<u64> = std::sync::OnceLock::new();

fn seed() -> u64 {
    if let Some(&s) = SEED.get() {
        return s;
    }
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.as_nanos() as u64)
}

/// Character or half-block graphics.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Gfx {
    /// Half-blocks when the whole cave fits, characters when not.
    Auto,
    Glyphs,
    Pixels,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum State {
    /// The start menu: where to begin and at which level.
    Menu,
    /// The cave's name card, for a number of frames.
    Card(u32),
    Playing,
    /// Leftover seconds counting into the score.
    Bonus,
    /// The cave's results, for a number of frames (a press goes on).
    Cleared(u32),
    /// Choosing among other caves.
    Browse,
    /// Drawing a cave in the editor.
    Edit,
    GameOver,
    /// Setting up a race: hosting, browsing the LAN, a ticket, waiting.
    Lobby,
    /// Out of the race (or beaten): the verdict, the next race.
    RaceOver,
}

/// Frames the results of a cleared cave stay up.
const CLEARED_FRAMES: u32 = 180;

/// The title screen's little cave: the hero idling at the inbox, a firefly
/// circling in its brick pen, a sleeping troll blinking on a ledge.
const TITLE_CAVE: &str = "name: title
value: 1 2
quota: 99 99 99 99 99
time: 999 999 999 999 999
seed: 0 0 0 0 0
trolls: 0
grid:
WWWWWWWWWWWWWWWWWWWWWWWW
W   d  wwwwww   r     XW
W P::  w f  w  rrr  t  W
W::: ::wwwwww:::::::::mW
W::::::::::::::::d:::::W
WWWWWWWWWWWWWWWWWWWWWWWW
";

/// The start menu's rows after the worlds' starts.
const MENU_MORE: [&str; 4] = ["OTHER CAVES", "MAKE A CAVE", "DIGGERS", "RACE A RIVAL"];

/// Frames a cave's name card stays up (a press skips it).
const CARD_FRAMES: u32 = 110;

/// A run through the caves: lives, score, difficulty level.
struct Session {
    /// Which cave of the world, 0 to 19.
    index: usize,
    cave: Cave,
    /// The menu's choices: a start from `cave::STARTS`, and the level.
    menu_start: usize,
    menu_level: u32,
    level: u32,
    lives: u32,
    score: u32,
    next_life: u32,
    world: World,
    state: State,
    cam: Camera,
    gfx: Gfx,
    /// A half-block size picked with `+`/`-`; `None` fits the whole cave.
    zoom: Option<Zoom>,
    /// Pixel mode's view, its top-left in cave pixels, eased toward the hero.
    pcam: (f32, f32),
    snap_cam: bool,
    frames: u64,
    curtain: Vec<bool>,
    curtain_round: u32,
    curtain_rng: engine::Rng,
    paused: bool,
    acc_ms: f32,
    toast: Option<(String, u32)>,
    /// Effects asked for since the frame loop last played them.
    sounds: Vec<Sfx>,
    /// The best score kept between runs, and whether this game beat it.
    best: u32,
    new_best: bool,
    /// Caves cleared this game.
    cleared: u32,
    /// The title screen's little cave, and its tick clock.
    title: Option<(World, f32)>,
    /// Other people's caves (or the player's own), when playing those
    /// instead of the first world.
    set: Option<Rc<import::Set>>,
    browser: Option<browse::Browser>,
    editor: Option<Box<editor::Editor>>,
    /// The editor waiting while its cave is test-played.
    testing: Option<Box<editor::Editor>>,
    /// Two diggers in each cave (co-op), and the menu's choice of it.
    coop: bool,
    menu_coop: bool,
    /// A race against a rival over the network, from its lobby on.
    race: Option<Box<Race>>,
    /// The view of the rival's cave.
    rival_cam: Camera,
    /// Text for the terminal's clipboard (the race ticket), for the frame loop.
    copy: Option<String>,
}

impl Session {
    /// A session at the start menu.
    fn menu(level: u32) -> Session {
        let mut s = Session::new(0, level, seed());
        s.state = State::Menu;
        s.menu_level = level;
        s.title = cave::parse(TITLE_CAVE).ok().map(|c| (World::new(&c, 1, seed()), 0.0));
        s
    }

    fn new(index: usize, level: u32, seed: u64) -> Session {
        Session::new_in(None, index, level, seed)
    }

    /// A game in a set of other caves (`None`: the first world), from cave `index`.
    fn new_in(set: Option<Rc<import::Set>>, index: usize, level: u32, seed: u64) -> Session {
        let cave = match &set {
            Some(s) => s.caves[index % s.caves.len()].clone(),
            None => cave::load(index),
        };
        let world = World::new(&cave, level, seed);
        let n = world.cells.len();
        let mut s = Session {
            index,
            cave,
            menu_start: 0,
            menu_level: level,
            level,
            lives: LIVES,
            score: 0,
            next_life: LIFE_EVERY,
            world,
            state: State::Playing,
            cam: Camera::default(),
            gfx: Gfx::Auto,
            zoom: None,
            pcam: (0.0, 0.0),
            snap_cam: true,
            frames: 0,
            curtain: vec![true; n],
            curtain_round: 0,
            curtain_rng: engine::Rng::new(seed ^ 0xC0FFEE),
            paused: false,
            acc_ms: 0.0,
            toast: None,
            sounds: Vec::new(),
            best: save::best(),
            new_best: false,
            cleared: 0,
            title: None,
            set,
            browser: None,
            editor: None,
            testing: None,
            coop: false,
            menu_coop: false,
            race: None,
            rival_cam: Camera::default(),
            copy: None,
        };
        s.start(seed);
        s.state = State::Card(CARD_FRAMES);
        s
    }

    /// Go to cave `index` (wrapping to the next level after the last one) and show
    /// its card. Entering an intermission is worth a life.
    fn enter(&mut self, index: usize) {
        if index >= self.count() {
            self.level = (self.level + 1).min(5);
            info!("round the world again, level {}", self.level);
        }
        self.index = index % self.count();
        self.cave = self.load(self.index);
        self.start(seed());
        self.state = State::Card(CARD_FRAMES);
        if self.cave.intermission && self.lives < MAX_LIVES {
            self.lives += 1;
            self.toast = Some(("BONUS LIFE".into(), 120));
            self.sounds.push(Sfx::ExtraLife);
            info!("bonus life for the intermission: {}", self.lives);
        }
    }

    /// Two diggers from the next start of a cave on (call before playing).
    fn set_coop(&mut self, coop: bool) {
        self.coop = coop;
        self.menu_coop = coop;
        self.world.set_heroes(if coop { 2 } else { 1 });
    }

    /// (Re)start the cave at the current level.
    fn start(&mut self, seed: u64) {
        self.world = World::new(&self.cave, self.level, seed);
        self.world.set_heroes(if self.coop { 2 } else { 1 });
        self.world.score = self.score;
        self.curtain = vec![true; self.world.cells.len()];
        self.curtain_round = 0;
        self.snap_cam = true;
        self.state = State::Playing;
        self.acc_ms = 0.0;
        info!("cave {:?} level {} start: lives {}, score {}, quota {}, time {}", self.cave.name, self.level, self.lives, self.score, self.world.quota, self.world.time_left);
    }

    fn lift_curtain(&mut self) {
        if self.curtain_round > CURTAIN_ROUNDS {
            return;
        }
        self.curtain_round += 1;
        if self.curtain_round > CURTAIN_ROUNDS {
            self.curtain.fill(false);
            return;
        }
        let w = self.world.w;
        for y in 0..self.world.h {
            let x = (self.curtain_rng.next() % w as u64) as usize;
            self.curtain[y * w + x] = false;
        }
    }

    fn tick(&mut self, cmd: Cmd) {
        self.tick_all([cmd, Cmd::default()]);
    }

    fn tick_all(&mut self, cmds: [Cmd; 2]) {
        let before = self.world.phase;
        self.world.tick_all(&cmds);
        let extra = self.world.diamonds > self.world.quota;
        self.sounds.extend(self.world.events.iter().filter_map(|&e| audio::sfx_for(e, extra)));
        for &e in &self.world.events {
            match e {
                Event::Push | Event::Dig | Event::BoulderLand | Event::DiamondLand | Event::MagicPass | Event::BoulderStart => {
                    debug!("event {e:?}")
                }
                _ => info!("event {e:?} at tick {}", self.world.ticks),
            }
            match e {
                Event::HeroOut => self.toast = Some(("ONE DIGGER OUT, ONE TO GO".into(), 150)),
                Event::HeroLost => self.toast = Some(("A DIGGER IS LOST: DIG ON".into(), 150)),
                _ => {}
            }
        }
        if self.world.phase != before {
            info!("phase {:?} -> {:?}", before, self.world.phase);
        }
        self.score_changed();
        if self.world.phase == Phase::Won && self.race.is_some() {
            self.state = State::RaceOver;
            info!("out of the race's cave");
        } else if self.world.phase == Phase::Won {
            self.state = State::Bonus;
            // in a game for two, a digger lost on the way costs a man
            let lost = self.world.lost();
            if lost > 0 {
                self.lives = self.lives.saturating_sub(lost);
                info!("{lost} digger(s) lost on the way: {} men", self.lives);
            }
            info!("cave complete with {} s left", self.world.time_left);
        }
    }

    fn score_changed(&mut self) {
        self.score = self.world.score;
        while self.score >= self.next_life {
            self.next_life += LIFE_EVERY;
            if self.lives < MAX_LIVES {
                self.lives += 1;
                self.toast = Some(("EXTRA LIFE".into(), 90));
                self.sounds.push(Sfx::ExtraLife);
                info!("extra life: {}", self.lives);
            }
        }
    }

    /// One frame of the bonus count: a second of leftover time into the score.
    fn bonus(&mut self) {
        if self.world.time_left > 0 {
            self.world.time_left -= 1;
            self.world.score += self.level;
            if self.world.time_left % 2 == 0 {
                self.sounds.push(Sfx::Bonus);
            }
            self.score_changed();
            return;
        }
        info!("cave {} done: score {}", self.index + 1, self.score);
        self.cleared += 1;
        if self.lives == 0 {
            return self.game_over();
        }
        self.state = State::Cleared(CLEARED_FRAMES);
    }

    /// A press after dying or running out of time. Failing an intermission costs
    /// nothing: play goes on to the next cave.
    fn retry(&mut self) {
        if self.cave.intermission {
            info!("intermission failed, on to the next cave");
            return self.enter(self.index + 1);
        }
        self.lives = self.lives.saturating_sub(1);
        if self.lives == 0 {
            self.game_over();
        } else {
            info!("retry, {} lives left", self.lives);
            self.start(seed());
        }
    }

    fn game_over(&mut self) {
        self.state = State::GameOver;
        self.sounds.push(Sfx::GameOver);
        self.new_best = save::offer_best(self.score);
        self.best = self.best.max(self.score);
        info!("game over, score {}", self.score);
    }

    fn frame(&mut self, dt: Duration, input: &mut Input) {
        input.coop = self.coop;
        self.race_poll();
        if let Some((_, n)) = &mut self.toast {
            *n = n.saturating_sub(1);
            if *n == 0 {
                self.toast = None;
            }
        }
        let pressed = std::mem::take(&mut input.pressed);
        match self.state {
            State::GameOver => {
                if pressed {
                    self.to_menu();
                    input.take_menu();
                }
                return;
            }
            State::Menu => {
                self.title_tick(dt);
                return self.menu_input(input);
            }
            State::Browse => {
                let (dir, go) = input.take_menu();
                if std::mem::take(&mut input.edit)
                    && let Some(c) = self.browser.as_ref().and_then(|b| b.chosen())
                {
                    self.browser = None;
                    return self.open_editor(c);
                }
                return self.browse_input(dir, go, false);
            }
            State::Edit => return,
            State::Cleared(n) => {
                if (n == 0 || pressed) && self.testing.is_some() {
                    input.take_menu();
                    return self.to_menu();
                }
                if n == 0 || pressed {
                    input.take_menu();
                    info!("on to the next cave");
                    self.enter(self.index + 1);
                } else {
                    self.state = State::Cleared(n - 1);
                }
                return;
            }
            State::Card(n) => {
                if n == 0 || pressed {
                    input.take_menu();
                    self.state = State::Playing;
                    self.acc_ms = 0.0;
                } else {
                    self.state = State::Card(n - 1);
                }
                return;
            }
            State::Bonus => return self.bonus(),
            State::Lobby => {
                let (dir, go) = input.take_menu();
                return self.lobby_nav(dir, go);
            }
            State::RaceOver => {
                if pressed {
                    input.take_menu();
                    self.next_race();
                }
                return;
            }
            State::Playing => {}
        }
        if let Some(r) = &self.race
            && !r.go
        {
            // the card is read; the clock waits for the rival
            if let Some(r) = &mut self.race {
                r.ready();
            }
            input.take_menu();
            return;
        }
        if self.paused {
            return;
        }
        self.lift_curtain();
        if self.world.can_retry() && pressed {
            if let Some(r) = &mut self.race {
                // a race never ends in death: the same cave again, the clock running
                r.restarted();
                let seed = r.seed;
                self.start(seed);
                self.curtain_round = CURTAIN_ROUNDS + 1;
                return;
            }
            return self.retry();
        }
        self.acc_ms += dt.as_secs_f32() * 1000.0;
        let tick = self.world.tick_ms as f32;
        // never more than a couple of ticks to catch up after a stall
        self.acc_ms = self.acc_ms.min(tick * 2.0);
        while self.acc_ms >= tick && self.state == State::Playing {
            self.acc_ms -= tick;
            let cmds = input.take_cmds(Instant::now());
            if cmds.iter().any(|c| c.dir.is_some()) {
                debug!("tick {} cmds {:?}", self.world.ticks, cmds);
            }
            self.tick_all(cmds);
            if let Some(r) = &mut self.race {
                r.played(cmds[0], &self.world);
                if r.result == Some(Verdict::Lost) && self.state == State::Playing {
                    info!("beaten to the exit");
                    self.state = State::RaceOver;
                }
            }
        }
        if let Some(r) = &mut self.race {
            r.flush(&self.world, false);
        }
    }

    // ------------------------------------------------------------------- race

    /// RACE A RIVAL on the menu: the race's first screen.
    fn open_race(&mut self) {
        self.race = Some(Box::new(Race::choose()));
        self.state = State::Lobby;
    }

    /// The cave the host races on first: the menu's start, at the menu's level.
    fn race_cave(&self) -> usize {
        cave::STARTS.get(self.menu_start).copied().unwrap_or(0)
    }

    /// Network events, every frame while there is a race; a race the host
    /// started is set up here.
    fn race_poll(&mut self) {
        let Some(r) = &mut self.race else { return };
        let mut started = None;
        while let Some(e) = r.poll() {
            if let Some(s) = r.on_event(e) {
                started = Some(s);
            }
        }
        r.refresh();
        if matches!(r.stage, Stage::Waiting | Stage::Racing) {
            r.keep_up();
        }
        // the host starts the first race as soon as the rival is in
        if r.host && r.stage == Stage::Waiting && r.round == 0 {
            let (index, level) = (self.race_cave(), self.menu_level);
            let c = cave::load(index);
            let seed = seed();
            if let Some(r) = &mut self.race {
                r.host_start(index, &c, level, seed);
            }
            return self.race_world(index, level, seed);
        }
        if let Some((round, index, level, seed)) = started {
            let index = index % cave::FILES.len();
            let c = cave::load(index);
            if let Some(r) = &mut self.race {
                r.begin(round, index, &c, level, seed);
            }
            self.race_world(index, level, seed);
        }
        // beaten while still digging
        if self.state == State::Playing && self.race.as_ref().is_some_and(|r| r.result.is_some() && r.mine.is_none()) {
            info!("beaten to the exit");
            self.state = State::RaceOver;
        }
    }

    /// Set up my cave for a race.
    fn race_world(&mut self, index: usize, level: u32, seed: u64) {
        self.set = None;
        self.coop = false;
        self.paused = false;
        self.index = index;
        self.cave = cave::load(index);
        self.level = level;
        // a race keeps no score between caves: each cave starts as the rival's copy does
        self.score = 0;
        self.start(seed);
        self.rival_cam = Camera::default();
        self.state = State::Card(CARD_FRAMES);
    }

    /// After a race: the host starts the next cave; the guest waits for it.
    fn next_race(&mut self) {
        let Some(r) = &mut self.race else { return };
        if r.result.is_none() || !r.host || r.rival_left {
            return;
        }
        let index = (r.cave + 1) % cave::FILES.len();
        let (level, seed) = (r.level, seed());
        let c = cave::load(index);
        r.host_start(index, &c, level, seed);
        self.race_world(index, level, seed);
    }

    /// Moving and choosing in the lobby (keys and pads alike).
    fn lobby_nav(&mut self, dir: Option<Dir>, go: bool) {
        let Some(r) = &mut self.race else { return };
        if dir.is_some() {
            self.sounds.push(Sfx::MenuMove);
        }
        match r.stage {
            Stage::Choose => {
                match dir {
                    Some(Dir::Up) => r.choice = (r.choice + 2) % 3,
                    Some(Dir::Down) => r.choice = (r.choice + 1) % 3,
                    _ => {}
                }
                if go {
                    self.sounds.push(Sfx::MenuGo);
                    match r.choice {
                        0 => r.start_hosting(),
                        1 => r.start_browsing(),
                        _ => r.start_ticket(),
                    }
                }
            }
            Stage::Browsing => {
                match dir {
                    Some(Dir::Up) => r.pick = r.pick.saturating_sub(1),
                    Some(Dir::Down) => r.pick = (r.pick + 1).min(r.found.len().saturating_sub(1)),
                    _ => {}
                }
                if go && !r.found.is_empty() {
                    self.sounds.push(Sfx::MenuGo);
                    r.join_picked();
                }
            }
            Stage::Gone if go => {
                **r = Race::choose();
            }
            _ => {}
        }
    }

    /// A key in the lobby, as typed: the ticket's text, `Y` to copy the
    /// host's ticket, `T` for a ticket from the LAN list. False when the key is
    /// for the ordinary controls.
    fn lobby_key(&mut self, k: event::KeyEvent) -> bool {
        use event::KeyCode;
        let Some(r) = &mut self.race else { return false };
        if k.kind == event::KeyEventKind::Release {
            return matches!(r.stage, Stage::Ticket);
        }
        match (r.stage, k.code) {
            (Stage::Ticket, KeyCode::Esc) => {
                r.stage = Stage::Choose;
                r.note.clear();
                true
            }
            (Stage::Ticket, KeyCode::Enter) => {
                let t = r.typed.clone();
                if r.join_ticket(&t) {
                    self.sounds.push(Sfx::MenuGo);
                }
                true
            }
            (Stage::Ticket, KeyCode::Backspace) => {
                r.typed.pop();
                true
            }
            (Stage::Ticket, KeyCode::Char(c)) if !k.modifiers.contains(event::KeyModifiers::CONTROL) => {
                if r.typed.len() < 2000 && !c.is_control() {
                    r.typed.push(c);
                }
                true
            }
            (Stage::Ticket, _) => true,
            (Stage::Hosting | Stage::Waiting, KeyCode::Char('y' | 'Y')) if r.ticket.is_some() => {
                self.copy = r.ticket.clone();
                self.toast = Some(("TICKET COPIED".into(), 90));
                info!("race: ticket copied to the clipboard");
                true
            }
            (Stage::Browsing, KeyCode::Char('t' | 'T')) => {
                r.start_ticket();
                true
            }
            _ => false,
        }
    }

    /// Pasted text (bracketed paste) into the ticket box.
    fn lobby_paste(&mut self, text: &str) {
        if let Some(r) = &mut self.race
            && r.stage == Stage::Ticket
        {
            r.typed.extend(text.chars().filter(|c| !c.is_control()));
            info!("race: {} characters pasted", text.len());
        }
    }

    /// Esc in the lobby: back a step, or out to the menu.
    fn lobby_back(&mut self) {
        match self.race.as_mut().map(|r| r.stage) {
            Some(Stage::Browsing | Stage::Gone) => {
                if let Some(r) = &mut self.race {
                    **r = Race::choose();
                }
            }
            _ => {
                info!("race: left");
                self.to_menu();
            }
        }
    }

    fn open_browser(&mut self) {
        info!("other caves");
        self.browser = Some(browse::Browser::load(self.menu_level));
        self.state = State::Browse;
    }

    /// The other caves' list: choose, open, play, or go back.
    fn browse_input(&mut self, dir: Option<Dir>, go: bool, back: bool) {
        let Some(b) = &mut self.browser else { return };
        if dir.is_some() {
            self.sounds.push(Sfx::MenuMove);
        }
        match b.input(dir, go, back) {
            browse::Pick::Stay => {}
            browse::Pick::Leave => {
                self.state = State::Menu;
                self.browser = None;
            }
            browse::Pick::Play(set, i, level) => {
                info!("new game in {:?} at cave {} ({:?}) level {level}", set.name, i + 1, set.caves[i].name);
                let (gfx, zoom, start, menu_level, coop) = (self.gfx, self.zoom, self.menu_start, self.menu_level, self.menu_coop);
                *self = Session::new_in(Some(set), i, level, seed());
                (self.gfx, self.zoom, self.menu_start, self.menu_level) = (gfx, zoom, start, menu_level);
                self.set_coop(coop);
                self.sounds.push(Sfx::MenuGo);
            }
        }
    }

    fn open_editor(&mut self, cave: Cave) {
        info!("editor on {:?}", cave.name);
        self.editor = Some(Box::new(editor::Editor::new(cave)));
        self.state = State::Edit;
    }

    /// A key in the editor: drawing, saving, test-playing or leaving.
    fn editor_key(&mut self, k: event::KeyEvent) {
        let Some(ed) = &mut self.editor else { return };
        match ed.key(k) {
            editor::Out::Stay => {}
            editor::Out::Leave => {
                info!("editor closed");
                self.editor = None;
                self.state = State::Menu;
            }
            editor::Out::Play(cave) => {
                info!("test-playing {:?}", cave.name);
                let ed = self.editor.take();
                let set = import::Set { name: "test".into(), author: String::new(), source: Default::default(), caves: vec![cave], skipped: Vec::new() };
                let (gfx, zoom, start, menu_level) = (self.gfx, self.zoom, self.menu_start, self.menu_level);
                *self = Session::new_in(Some(Rc::new(set)), 0, menu_level, seed());
                (self.gfx, self.zoom, self.menu_start, self.menu_level) = (gfx, zoom, start, menu_level);
                self.testing = ed;
            }
        }
    }

    /// How many caves this game goes through.
    fn count(&self) -> usize {
        self.set.as_ref().map_or(cave::FILES.len(), |s| s.caves.len())
    }

    fn load(&self, i: usize) -> Cave {
        match &self.set {
            Some(s) => s.caves[i % s.caves.len()].clone(),
            None => cave::load(i),
        }
    }

    /// "CAVE 7" or "INTERMISSION 2" in the first world; "CAVE 7/40" in a set.
    fn label(&self, i: usize) -> String {
        match &self.set {
            Some(s) => format!("CAVE {}/{}", i % s.caves.len() + 1, s.caves.len()),
            None => cave::label(i),
        }
    }

    /// Run the title screen's little cave in real time; start it again when
    /// its clock runs out.
    fn title_tick(&mut self, dt: Duration) {
        let Some((w, acc)) = &mut self.title else { return };
        *acc += dt.as_secs_f32() * 1000.0;
        *acc = acc.min(w.tick_ms as f32 * 2.0);
        while *acc >= w.tick_ms as f32 {
            *acc -= w.tick_ms as f32;
            w.tick(Cmd::default());
        }
        if !matches!(w.phase, Phase::Hatching | Phase::Playing) {
            self.title = cave::parse(TITLE_CAVE).ok().map(|c| (World::new(&c, 1, seed()), 0.0));
        }
    }

    /// Back to the start menu, keeping the graphics settings and the last choices.
    fn to_menu(&mut self) {
        if let Some(ed) = self.testing.take() {
            info!("test over, back to the editor");
            self.editor = Some(ed);
            self.state = State::Edit;
            self.paused = false;
            return;
        }
        let (gfx, zoom, start, level, coop) = (self.gfx, self.zoom, self.menu_start, self.menu_level, self.menu_coop);
        *self = Session::menu(level);
        (self.gfx, self.zoom, self.menu_start, self.menu_coop) = (gfx, zoom, start, coop);
        info!("start menu");
    }

    fn menu_input(&mut self, input: &mut Input) {
        let (dir, go) = input.take_menu();
        if dir.is_some() {
            self.sounds.push(Sfx::MenuMove);
        }
        // the worlds' starts, then OTHER CAVES, MAKE A CAVE, DIGGERS and RACE
        let rows = cave::STARTS.len() + MENU_MORE.len();
        match dir {
            Some(Dir::Up) => self.menu_start = (self.menu_start + rows - 1) % rows,
            Some(Dir::Down) => self.menu_start = (self.menu_start + 1) % rows,
            Some(Dir::Left) => self.menu_level = (self.menu_level - 1).max(1),
            Some(Dir::Right) => self.menu_level = (self.menu_level + 1).min(5),
            None => {}
        }
        if go && self.menu_start == cave::STARTS.len() {
            self.sounds.push(Sfx::MenuGo);
            return self.open_browser();
        }
        if go && self.menu_start == cave::STARTS.len() + 1 {
            self.sounds.push(Sfx::MenuGo);
            return self.open_editor(editor::blank());
        }
        if go && self.menu_start == cave::STARTS.len() + 2 {
            self.sounds.push(Sfx::MenuGo);
            self.menu_coop = !self.menu_coop;
            info!("diggers: {}", if self.menu_coop { 2 } else { 1 });
            return;
        }
        if go && self.menu_start == cave::STARTS.len() + 3 {
            self.sounds.push(Sfx::MenuGo);
            return self.open_race();
        }
        if go {
            let (gfx, zoom, start, level, coop) = (self.gfx, self.zoom, self.menu_start, self.menu_level, self.menu_coop);
            info!("new game at {} level {} with {} digger(s)", cave::label(cave::STARTS[start]), level, if coop { 2 } else { 1 });
            *self = Session::new(cave::STARTS[start], level, seed());
            (self.gfx, self.zoom, self.menu_start, self.menu_level) = (gfx, zoom, start, level);
            self.set_coop(coop);
            self.sounds.push(Sfx::MenuGo);
        }
    }

    /// The title screen: the name in big stone letters, the little cave under
    /// it, where to start and at which level, and the best score.
    fn draw_menu(&mut self, area: Rect, buf: &mut Buffer) {
        self.frames += 1;
        let amber = Style::new().fg(AMBER).add_modifier(Modifier::BOLD);
        let green = Style::new().fg(GREEN);
        let dim = Style::new().fg(DIM);
        let mid = |s: &str| area.x + area.width.saturating_sub(s.chars().count() as u16) / 2;
        let bottom = area.y + area.height;
        // the menu's rows; the logo and the little cave take what is left
        let n = cave::STARTS.len() as u16;
        let menu_rows = 8 + n + MENU_MORE.len() as u16;
        // and the tag line under the logo takes two
        let spare = area.height.saturating_sub(menu_rows + 3);
        let scale = (1..=4).rev().find(|&k| font::width("MORAEN", k) + 4 <= area.width as i32 && (font::H * k + k + 1) / 2 + 2 <= spare as i32).unwrap_or(0);
        let mut y = area.y + 1;
        if scale > 0 {
            let w = font::width("MORAEN", scale);
            let mut sheet = font::Sheet::new(w + scale, font::H * scale + scale);
            let f = self.frames;
            // a drop shadow, then the letters in stone, light at the top and
            // darker toward the bottom, with gems glinting in them now and then
            sheet.text(scale, scale, "MORAEN", scale, |_, _| [30, 26, 22]);
            let h = (font::H * scale) as f32;
            sheet.text(0, 0, "MORAEN", scale, |px, py| {
                let k = py as f32 / h;
                let base = [(200.0 - 110.0 * k) as u8, (190.0 - 112.0 * k) as u8, (170.0 - 110.0 * k) as u8];
                let n = (px as u64 * 7919 + py as u64 * 104_729 + f / 6) % 211;
                if n == 0 { [120, 240, 255] } else { base }
            });
            sheet.blit(mid(&" ".repeat((w + scale) as usize)), y, area, buf);
            y += ((font::H * scale + scale + 1) / 2) as u16 + 1;
        } else {
            buf.set_string(mid("M O R A E N"), y, "M O R A E N", amber);
            y += 2;
        }
        let tag = "the ice is gone; the trolls are stirring";
        if y < bottom {
            buf.set_string(mid(tag), y, tag, dim);
        }
        y += 2;
        // the little cave, when there is room for it in pixels
        let left = bottom.saturating_sub(y + menu_rows);
        if let Some((w, _)) = &self.title {
            let zoom = [6, 4].into_iter().map(Zoom).find(|z| {
                let (cw, ch) = z.cells();
                w.w * cw + 2 <= area.width as usize && w.h * ch + 1 <= left as usize
            });
            if let Some(z) = zoom {
                let (cw, ch) = z.cells();
                let r = Rect::new(area.x + (area.width - (w.w * cw) as u16) / 2, y, (w.w * cw) as u16, (w.h * ch) as u16);
                pixel::draw(w, z, (0, 0), r, None, self.frames, buf);
                y += r.height + 1;
            }
        }
        let line = |buf: &mut Buffer, y: u16, s: &str, st: Style| {
            if y < bottom {
                buf.set_string(mid(s), y, s, st);
            }
        };
        line(buf, y, "START AT", dim);
        for (k, &i) in cave::STARTS.iter().enumerate() {
            let c = cave::load(i);
            let sel = k == self.menu_start;
            let s = format!("{} {:<8} {:<14}{}", if sel { ">" } else { " " }, cave::label(i), c.name.to_uppercase(), if sel { "<" } else { " " });
            line(buf, y + 1 + k as u16, &s, if sel { amber } else { green });
        }
        for (k, label) in MENU_MORE.iter().enumerate() {
            let sel = self.menu_start == cave::STARTS.len() + k;
            let label = match (k, self.menu_coop) {
                (2, false) => "DIGGERS  ONE",
                (2, true) => "DIGGERS  TWO (CO-OP)",
                _ => label,
            };
            line(buf, y + n + 1 + k as u16, &format!("{} {:<22} {}", if sel { ">" } else { " " }, label, if sel { "<" } else { " " }), if sel { amber } else { green });
        }
        let more = MENU_MORE.len() as u16;
        let best = if self.best > 0 { format!("     BEST {:06}", self.best) } else { String::new() };
        line(buf, y + n + more + 2, &format!("LEVEL  < {} >{best}", self.menu_level), amber);
        line(buf, y + n + more + 4, "up/down where   left/right level   Space or Enter to dig", dim);
        line(buf, y + n + more + 5, "G graphics   M sound   N music   Esc quit", dim);
    }

    /// The race's lobby: host or join, the ticket, the LAN's races, waiting.
    fn draw_lobby(&mut self, area: Rect, buf: &mut Buffer) {
        self.frames += 1;
        let Some(r) = &self.race else { return };
        let amber = Style::new().fg(AMBER).add_modifier(Modifier::BOLD);
        let green = Style::new().fg(GREEN);
        let dim = Style::new().fg(DIM);
        let mut lines: Vec<(String, Style)> = vec![("RACE A RIVAL".into(), amber), (String::new(), dim)];
        let cave = cave::load(self.race_cave());
        match r.stage {
            Stage::Choose => {
                lines.push(("the same cave from the same seed, side by side: first out wins".into(), dim));
                lines.push((String::new(), dim));
                for (k, label) in ["HOST A RACE", "JOIN A RACE ON THE LAN", "JOIN BY TICKET"].iter().enumerate() {
                    let sel = k == r.choice;
                    lines.push((format!("{} {:<24} {}", if sel { ">" } else { " " }, label, if sel { "<" } else { " " }), if sel { amber } else { green }));
                }
                lines.push((String::new(), dim));
                lines.push((format!("the host races from {} {} at level {}", cave::label(self.race_cave()), cave.name.to_uppercase(), self.menu_level), dim));
                lines.push(("(pick the start and level on the title screen)".into(), dim));
            }
            Stage::Hosting => {
                lines.push((format!("{} at level {}", cave.name.to_uppercase(), self.menu_level), green));
                lines.push((r.note.clone(), dim));
                lines.push((String::new(), dim));
                match &r.ticket {
                    Some(t) => {
                        lines.push(("a rival on this network finds the race under JOIN A RACE ON THE LAN;".into(), dim));
                        lines.push(("anyone else pastes this ticket under JOIN BY TICKET:".into(), dim));
                        lines.push((String::new(), dim));
                        let width = (area.width as usize).saturating_sub(8).clamp(20, 64);
                        let chars: Vec<char> = t.chars().collect();
                        for chunk in chars.chunks(width) {
                            lines.push((chunk.iter().collect(), Style::new().fg(Color::Rgb(90, 230, 255))));
                        }
                        lines.push((String::new(), dim));
                        lines.push(("Y copies it to the clipboard".into(), dim));
                    }
                    None => lines.push(("making an invite ticket...".into(), dim)),
                }
            }
            Stage::Browsing => {
                lines.push(("races on this network".into(), green));
                lines.push((String::new(), dim));
                if r.found.is_empty() {
                    lines.push(("none yet: looking...".into(), dim));
                }
                for (k, f) in r.found.iter().enumerate() {
                    let sel = k == r.pick;
                    let busy = if f.beacon.in_game { "  (racing)" } else { "" };
                    lines.push((format!("{} {:<24}{busy} {}", if sel { ">" } else { " " }, f.beacon.name, if sel { "<" } else { " " }), if sel { amber } else { green }));
                }
                lines.push((String::new(), dim));
                lines.push(("T to paste a ticket instead".into(), dim));
                lines.push((r.note.clone(), amber));
            }
            Stage::Ticket => {
                lines.push(("paste or type the host's ticket, then Enter".into(), green));
                lines.push((String::new(), dim));
                let width = (area.width as usize).saturating_sub(8).clamp(20, 64);
                let chars: Vec<char> = r.typed.chars().collect();
                if chars.is_empty() {
                    lines.push(("_".into(), amber));
                }
                for chunk in chars.chunks(width) {
                    lines.push((chunk.iter().collect(), Style::new().fg(Color::Rgb(90, 230, 255))));
                }
                lines.push((String::new(), dim));
                lines.push((r.note.clone(), amber));
            }
            Stage::Joining | Stage::Waiting => {
                lines.push((r.note.clone(), green));
                if let Some(n) = &r.rival {
                    lines.push((format!("racing {n}"), amber));
                }
            }
            Stage::Racing => lines.push(("the race is on".into(), green)),
            Stage::Gone => {
                lines.push((r.note.clone(), amber));
                lines.push((String::new(), dim));
                lines.push(("Enter to try again".into(), dim));
            }
        }
        if let Some((t, _)) = &self.toast {
            lines.push((String::new(), dim));
            lines.push((t.clone(), amber));
        }
        lines.push((String::new(), dim));
        lines.push(("up/down choose   Enter go   Esc back".into(), dim));
        let top = area.y + area.height.saturating_sub(lines.len() as u16) / 2;
        for (k, (t, st)) in lines.iter().enumerate() {
            let y = top + k as u16;
            if y >= area.y + area.height {
                break;
            }
            let x = area.x + area.width.saturating_sub(t.chars().count() as u16) / 2;
            buf.set_string(x, y, t, *st);
        }
    }

    /// A race: my cave on the left, the rival's (as they played it) on the
    /// right, the race clock, and the verdict when it comes.
    fn draw_race(&mut self, area: Rect, buf: &mut Buffer) {
        let right_w = (area.width * 2 / 5).max(24).min(area.width / 2);
        let left = Rect::new(area.x, area.y, area.width - right_w, area.height);
        let right = Rect::new(area.x + left.width, area.y, right_w, area.height);
        self.draw_play(left, buf);
        let dim = Style::new().fg(DIM);
        for y in right.y..right.y + right.height {
            buf.set_string(right.x, y, "│", dim);
        }
        let panel = Rect::new(right.x + 1, right.y, right.width.saturating_sub(1), right.height);
        self.draw_rival(panel, buf);
        if self.state == State::RaceOver {
            self.draw_race_result(area, buf);
        }
    }

    fn draw_rival(&mut self, area: Rect, buf: &mut Buffer) {
        let Some(r) = &self.race else { return };
        let amber = Style::new().fg(AMBER).add_modifier(Modifier::BOLD);
        let green = Style::new().fg(GREEN);
        let dim = Style::new().fg(DIM);
        let secs = |ticks: u64| ticks as f32 * self.world.tick_ms as f32 / 1000.0;
        buf.set_string(area.x + 1, area.y, format!("{}", r.rival_name().to_uppercase()), amber);
        let Some(w) = &r.rival_world else { return };
        let hud = format!("<> {:02}/{:02} TIME {:03}", w.diamonds, w.quota, w.time_left);
        let hx = (area.x + area.width).saturating_sub(hud.len() as u16 + 1);
        if hx > area.x + r.rival_name().chars().count() as u16 + 2 {
            buf.set_string(hx, area.y, &hud, if w.exit_open() { amber } else { Style::new().fg(Color::Rgb(90, 230, 255)) });
        }
        let room_h = area.height.saturating_sub(3) as usize;
        let view_w = (area.width as usize / 2).min(w.w);
        let view_h = room_h.min(w.h);
        self.rival_cam.follow(w, view_w, view_h);
        let cave_r = Rect::new(area.x + (area.width - (view_w * 2) as u16) / 2, area.y + 1, (view_w * 2) as u16, view_h as u16);
        glyph::draw(w, self.rival_cam, cave_r, None, buf);
        let state = match (r.theirs, w.phase) {
            (Some(_), _) => "OUT!".to_string(),
            (None, Phase::Hatching) if r.their_ticks == 0 => "ready".to_string(),
            (None, Phase::Dead | Phase::TimeUp) => "lost a man, starting again".to_string(),
            _ if r.restarts[1] > 0 => format!("digging (start {})", r.restarts[1] + 1),
            _ => "digging".to_string(),
        };
        let y = cave_r.y + cave_r.height;
        if y < area.y + area.height {
            buf.set_string(area.x + 1, y, &state, green);
        }
        let clock = format!("RACE  you {:.1} s   {} {:.1} s", secs(r.mine.unwrap_or(r.my_ticks)), r.rival_name(), secs(r.theirs.unwrap_or(r.their_ticks)));
        if y + 1 < area.y + area.height {
            buf.set_string(area.x + 1, y + 1, &clock, dim);
        }
    }

    /// The verdict over both caves.
    fn draw_race_result(&self, area: Rect, buf: &mut Buffer) {
        let Some(r) = &self.race else { return };
        let secs = |ticks: u64| ticks as f32 * self.world.tick_ms as f32 / 1000.0;
        let (title, col) = match r.result {
            Some(Verdict::Won) if r.rival_left && r.theirs.is_none() => ("RIVAL LEFT".to_string(), GREEN),
            Some(Verdict::Won) => ("FIRST OUT!".to_string(), AMBER),
            Some(Verdict::Lost) => (format!("{} WAS FIRST", r.rival_name().to_uppercase()), Color::Rgb(255, 110, 90)),
            Some(Verdict::Tie) => ("A DEAD HEAT".to_string(), AMBER),
            None => ("OUT!".to_string(), AMBER),
        };
        let mut lines = vec![(title, col), (String::new(), DIM)];
        if let Some(m) = r.mine {
            lines.push((format!("you      {:6.1} s", secs(m)), GREEN));
        }
        if let Some(t) = r.theirs {
            lines.push((format!("{:<8} {:6.1} s", r.rival_name(), secs(t)), GREEN));
        }
        lines.push((format!("races  {} : {}", r.wins[0], r.wins[1]), DIM));
        lines.push((String::new(), DIM));
        let next = match (r.result, r.host, r.rival_left) {
            (None, _, _) => format!("waiting for {}...", r.rival_name()),
            (_, _, true) => "Esc to leave".to_string(),
            (_, true, _) => "any key: the next cave   Esc: leave".to_string(),
            (_, false, _) => format!("waiting for {}'s next cave   Esc: leave", r.rival_name()),
        };
        lines.push((next, DIM));
        let w = lines.iter().map(|(t, _)| t.chars().count()).max().unwrap_or(0) as u16 + 6;
        let h = lines.len() as u16 + 2;
        if w > area.width || h > area.height {
            return;
        }
        let (px, py) = (area.x + (area.width - w) / 2, area.y + (area.height - h) / 2);
        let bg = Color::Rgb(16, 14, 22);
        for yy in py..py + h {
            for xx in px..px + w {
                buf[(xx, yy)].reset();
                buf[(xx, yy)].set_symbol(" ").set_bg(bg);
            }
        }
        for (k, (t, c)) in lines.iter().enumerate() {
            let x = px + (w - t.chars().count() as u16) / 2;
            buf.set_string(x, py + 1 + k as u16, t, Style::new().fg(*c).bg(bg).add_modifier(if k == 0 { Modifier::BOLD } else { Modifier::empty() }));
        }
    }

    fn draw_card(&self, area: Rect, buf: &mut Buffer) {
        let amber = Style::new().fg(AMBER).add_modifier(Modifier::BOLD);
        let green = Style::new().fg(GREEN);
        let dim = Style::new().fg(DIM);
        let mid = |s: &str| area.x + area.width.saturating_sub(s.chars().count() as u16) / 2;
        let y = area.y + area.height.saturating_sub(7) / 2;
        let rows: [(String, Style); 5] = [
            (self.set.is_none().then(|| format!("{}   {}", cave::world_of(self.index).to_uppercase(), self.label(self.index))).unwrap_or_else(|| self.label(self.index)), dim),
            (self.cave.name.to_uppercase(), amber),
            (self.cave.about.clone(), green),
            (format!("level {}   {} diamonds   {} seconds   {} men{}", self.level, self.world.quota, self.world.time_left, self.lives, if self.coop { "   two diggers" } else { "" }), dim),
            (
                match &self.race {
                    Some(r) => format!("RACE {} AGAINST {}   {} : {}", r.round, r.rival_name().to_uppercase(), r.wins[0], r.wins[1]),
                    None => self.toast.as_ref().map_or(String::new(), |t| t.0.clone()),
                },
                amber,
            ),
        ];
        for (k, (s, st)) in rows.iter().enumerate() {
            let dy = [0, 2, 4, 6, 8][k];
            if y + dy < area.y + area.height {
                buf.set_string(mid(s), y + dy, s, *st);
            }
        }
    }

    fn draw(&mut self, area: Rect, buf: &mut Buffer) {
        buf.set_style(area, Style::new().bg(Color::Black));
        if area.height < 3 || area.width < 20 {
            return;
        }
        match self.state {
            State::Menu => return self.draw_menu(area, buf),
            State::Browse => {
                if let Some(b) = &self.browser {
                    b.draw(area, buf);
                }
                return;
            }
            State::Edit => {
                if let Some(e) = &mut self.editor {
                    e.draw(area, buf);
                }
                return;
            }
            State::Card(_) => return self.draw_card(area, buf),
            State::Lobby => return self.draw_lobby(area, buf),
            _ => {}
        }
        if self.race.is_some() {
            return self.draw_race(area, buf);
        }
        self.draw_play(area, buf);
    }

    /// The cave being played, its HUD above and its message line below, in `area`.
    fn draw_play(&mut self, area: Rect, buf: &mut Buffer) {
        self.frames += 1;
        let (room_w, room_h) = (area.width as usize, area.height as usize - 2);
        let zoom = self.zoom_for(room_w, room_h);
        let covered = (self.curtain_round <= CURTAIN_ROUNDS).then_some(self.curtain.as_slice());
        let cave_area = if zoom == Zoom::GLYPH {
            let w = &self.world;
            let view_w = (room_w / 2).min(w.w);
            let view_h = room_h.min(w.h);
            self.cam.follow(w, view_w, view_h);
            let r = centred(area, (view_w * 2) as u16, view_h as u16);
            glyph::draw(w, self.cam, r, covered, buf);
            for &(c, _) in &w.shouts {
                let (tx, ty) = ((c % w.w) as i32 - self.cam.x as i32, (c / w.w) as i32 - self.cam.y as i32);
                glyph::shout(buf, r, r.x as i32 + tx * 2, r.y as i32 + ty, 2);
            }
            r
        } else {
            let px = zoom.px();
            let (cave_w, cave_h) = (self.world.w as i32 * px, self.world.h as i32 * px);
            let view_w = (room_w as i32).min(cave_w);
            let view_h = (room_h as i32).min((cave_h + 1) / 2);
            let r = centred(area, view_w as u16, view_h as u16);
            let cam = self.pixel_camera(px, (cave_w, cave_h), (view_w, view_h * 2));
            let covered = (self.curtain_round <= CURTAIN_ROUNDS).then_some(self.curtain.as_slice());
            pixel::draw(&self.world, zoom, cam, r, covered, self.frames, buf);
            let w = &self.world;
            for &(c, _) in &w.shouts {
                let (x, y) = ((c % w.w) as i32 * px - cam.0, (c / w.w) as i32 * px - cam.1);
                glyph::shout(buf, r, r.x as i32 + x, r.y as i32 + y / 2, px);
            }
            r
        };
        let (x0, y0, view_h) = (cave_area.x, cave_area.y, cave_area.height as usize);

        // the HUD, above the cave: in pixel letters when the cave is drawn in
        // pixels and there is room, else a line of text
        let pixel_hud = zoom != Zoom::GLYPH && y0 >= area.y + 3 && self.draw_pixel_hud(cave_area, area, buf);
        let w = &self.world;
        let hud_y = y0 - 1;
        let amber = Style::new().fg(AMBER).add_modifier(Modifier::BOLD);
        let green = Style::new().fg(GREEN);
        let dim = Style::new().fg(DIM);
        if !pixel_hud {
            let mut x = x0;
            let mut put = |s: &str, st: Style| {
                buf.set_string(x, hud_y, s, st);
                x += s.chars().count() as u16;
            };
            let got = format!("<> {:02}/{:02}", w.diamonds, w.quota);
            put(&got, if w.exit_open() { amber } else { Style::new().fg(Color::Rgb(90, 230, 255)) });
            put(&format!(" x{:<3}", w.value), dim);
            let time = match w.phase {
                Phase::Hatching => "READY".to_string(),
                _ => format!("{:03}", w.time_left),
            };
            put(" TIME ", dim);
            put(&time, if w.phase == Phase::Playing && w.time_left <= 10 { amber } else { green });
            put(" SCORE ", dim);
            put(&format!("{:06}", self.score), green);
            put(" MEN ", dim);
            put(&self.lives.to_string(), green);
            put(&format!(" L{}", self.level), dim);
            // rune keys carried, and the fall when the lodestone has turned it
            for (k, &n) in w.keys.iter().enumerate() {
                for _ in 0..n.min(3) {
                    put(" o=", Style::new().fg(glyph::rune(k as u8)).add_modifier(Modifier::BOLD));
                }
            }
            if w.gravity != Dir::Down {
                let arrow = match w.gravity {
                    Dir::Up => " FALL ^",
                    Dir::Left => " FALL <",
                    _ => " FALL >",
                };
                put(arrow, Style::new().fg(Color::Rgb(255, 120, 220)).add_modifier(Modifier::BOLD));
            }
            let name = format!(" {} {}", self.label(self.index), self.cave.name.to_uppercase());
            let right = (x0 + cave_area.width).saturating_sub(name.chars().count() as u16);
            if right > x {
                buf.set_string(right, hud_y, &name, amber);
            }
        }

        // the message line, below
        let msg_y = y0 + view_h as u16;
        let msg: Option<(String, Style)> = match (self.state, w.phase) {
            (State::GameOver | State::Cleared(_), _) => Some(("press any key".into(), amber)),
            (State::Bonus, _) => Some(("".into(), amber)),
            _ if self.paused => Some(("PAUSED  P to go on".into(), amber)),
            (State::Playing, _) if self.race.as_ref().is_some_and(|r| !r.go) => Some((format!("waiting for {}...", self.race.as_ref().map_or("", |r| r.rival_name())), amber)),
            (_, Phase::Dead) if self.race.is_some() && w.can_retry() => Some(("press any key to start again (the clock runs)".into(), amber)),
            (_, Phase::TimeUp) => Some(("OUT OF TIME   press any key".into(), amber)),
            (_, Phase::Dead) if w.can_retry() => Some(("press any key".into(), amber)),
            _ => self.toast.as_ref().map(|(t, _)| (t.clone(), amber)),
        };
        let hint = if self.coop {
            "WASD and arrows dig  Shift snaps  G graphics  +/- zoom  M sound  N music  P pause  Esc"
        } else {
            "arrows dig  Shift+dir snap  G graphics  +/- zoom  M sound  N music  P pause  Esc"
        };
        let line = msg.unwrap_or_else(|| (hint.into(), dim));
        let lx = x0 + cave_area.width.saturating_sub(line.0.chars().count() as u16) / 2;
        if msg_y < area.y + area.height {
            buf.set_string(lx.max(area.x), msg_y, &line.0, line.1);
        }
        if matches!(self.state, State::Bonus | State::Cleared(_) | State::GameOver) {
            self.draw_results(area, buf);
        }
    }

    /// The results over the cave: a cleared cave's gems, time and score as the
    /// time counts in, or the end of the game with the best score.
    fn draw_results(&self, area: Rect, buf: &mut Buffer) {
        let w = &self.world;
        let (title, lines): (&str, Vec<(String, Color)>) = if self.state == State::GameOver {
            let mut l = vec![(format!("SCORE      {:06}", self.score), GREEN)];
            if self.new_best {
                l.push(("NEW BEST!".into(), AMBER));
            } else if self.best > 0 {
                l.push((format!("BEST       {:06}", self.best), DIM));
            }
            l.push((format!("CAVES CLEARED  {:>3}", self.cleared), GREEN));
            l.push((format!("LEVEL            {}", self.level), DIM));
            ("GAME OVER", l)
        } else {
            let extra = w.diamonds.saturating_sub(w.quota);
            let mut l = vec![(format!("GEMS        {:>2} of {:>2}", w.diamonds, w.quota), Color::Rgb(90, 230, 255))];
            if extra > 0 {
                l.push((format!("EXTRA GEMS        {:>2}", extra), Color::Rgb(90, 230, 255)));
            }
            l.push((format!("TIME LEFT        {:>3}", w.time_left), if self.state == State::Bonus { AMBER } else { DIM }));
            if w.lost() > 0 {
                l.push((format!("DIGGERS LOST      {:>2}", w.lost()), AMBER));
            }
            l.push((format!("SCORE         {:06}", self.score), GREEN));
            if self.state != State::Bonus {
                let next = (self.index + 1) % self.count();
                l.push((format!("NEXT  {}  {}", self.label(next), self.load(next).name.to_uppercase()), DIM));
            }
            (if self.cave.intermission { "WELL DONE" } else { "CLEARED" }, l)
        };
        let text_w = lines.iter().map(|(t, _)| t.chars().count()).max().unwrap_or(0) as u16;
        // the title in pixel letters, twice their size on a big screen
        let tscale = if area.width >= 140 && area.height >= lines.len() as u16 + 13 { 2 } else { 1 };
        let big = font::width(title, tscale) as u16 + 6 <= area.width && area.height >= lines.len() as u16 + 9;
        let inner_w = text_w.max(if big { font::width(title, tscale) as u16 } else { title.len() as u16 });
        let title_h = if big { (font::H * tscale + 1) as u16 / 2 } else { 1 };
        let (pw, ph) = (inner_w + 6, title_h + lines.len() as u16 + 4);
        if pw > area.width || ph > area.height {
            return;
        }
        let px = area.x + (area.width - pw) / 2;
        let py = area.y + (area.height - ph) / 2;
        let bg = Color::Rgb(16, 14, 22);
        let frame = Style::new().fg(Color::Rgb(150, 110, 30)).bg(bg);
        for yy in py..py + ph {
            for xx in px..px + pw {
                let edge_x = xx == px || xx == px + pw - 1;
                let edge_y = yy == py || yy == py + ph - 1;
                let ch = match (edge_x, edge_y) {
                    (true, true) => {
                        if yy == py {
                            if xx == px { "┌" } else { "┐" }
                        } else if xx == px {
                            "└"
                        } else {
                            "┘"
                        }
                    }
                    (true, false) => "│",
                    (false, true) => "─",
                    _ => " ",
                };
                buf[(xx, yy)].reset();
                buf[(xx, yy)].set_symbol(ch).set_style(frame);
            }
        }
        let mut y = py + 2;
        if big {
            let tw = font::width(title, tscale);
            let mut sheet = font::Sheet::new(tw, font::H * tscale);
            sheet.text(0, 0, title, tscale, |_, py| if py < 2 * tscale { [255, 214, 100] } else { [255, 160, 0] });
            sheet.blit(px + (pw - tw as u16) / 2, y, area, buf);
        } else {
            buf.set_string(px + (pw - title.len() as u16) / 2, y, title, Style::new().fg(AMBER).bg(bg).add_modifier(Modifier::BOLD));
        }
        y += title_h + 1;
        for (t, c) in &lines {
            buf.set_string(px + (pw - text_w) / 2, y, t, Style::new().fg(*c).bg(bg));
            y += 1;
        }
    }

    /// The HUD in pixel letters, in the three rows above the cave: gems, their
    /// worth, the thaw's clock, score, men, and the cave's name when it fits.
    /// False when even the short form does not fit the cave's width.
    fn draw_pixel_hud(&self, cave: Rect, clip: Rect, buf: &mut Buffer) -> bool {
        let w = &self.world;
        const GEM: [&str; 5] = ["..#..", ".###.", "#####", ".###.", "..#.."];
        const GLASS: [&str; 5] = ["#####", ".###.", "..#..", ".#.#.", "#####"];
        const MAN: [&str; 5] = [".###.", "#####", ".#.#.", ".###.", "#...#"];
        const KEY: [&str; 5] = [".#...", "#.#..", ".####", "...#.", "....."];
        const FALL: [[&str; 5]; 4] = [
            ["..#..", ".###.", "#.#.#", "..#..", "..#.."],
            ["..#..", "...#.", "#####", "...#.", "..#.."],
            ["..#..", "..#..", "#.#.#", ".###.", "..#.."],
            ["..#..", ".#...", "#####", ".#...", "..#.."],
        ];
        let grey: font::Rgb = [120, 120, 130];
        let cyan: font::Rgb = [90, 230, 255];
        let amber: font::Rgb = [255, 176, 0];
        let green: font::Rgb = [80, 255, 120];
        let blink = self.frames / 15 % 2 == 0;
        let gem_col = if w.exit_open() { amber } else { cyan };
        let time = match w.phase {
            Phase::Hatching => "READY".to_string(),
            _ => format!("{:03}", w.time_left),
        };
        let late = w.phase == Phase::Playing && w.time_left <= 10;
        let time_col = if late && blink { amber } else if late { [200, 90, 0] } else { green };
        // (icon or text, colour); the parts in order, then the cave's name
        enum Part<'a> {
            Icon(&'a [&'a str; 5], font::Rgb),
            Text(String, font::Rgb),
            Gap,
        }
        let mut parts = vec![
            Part::Icon(&GEM, gem_col),
            Part::Text(format!("{:02}/{:02}", w.diamonds, w.quota), gem_col),
            Part::Text(format!("*{}", w.value), grey),
            Part::Gap,
            Part::Icon(&GLASS, time_col),
            Part::Text(time, time_col),
            Part::Gap,
            Part::Text(format!("{:06}", self.score), green),
            Part::Gap,
            Part::Icon(&MAN, amber),
            Part::Text(format!("{}", self.lives), green),
            Part::Text(format!("L{}", self.level), grey),
        ];
        for (k, &n) in w.keys.iter().enumerate() {
            for _ in 0..n.min(3) {
                parts.push(Part::Icon(&KEY, pixel::RUNES[k]));
            }
        }
        if w.gravity != Dir::Down {
            let f = [Dir::Up, Dir::Right, Dir::Down, Dir::Left].iter().position(|&d| d == w.gravity).unwrap_or(2);
            parts.push(Part::Icon(&FALL[f], [255, 120, 220]));
        }
        let part_w = |p: &Part| match p {
            Part::Icon(..) => 5,
            Part::Text(t, _) => font::width(t, 1),
            Part::Gap => 4,
        };
        let used: i32 = parts.iter().map(|p| part_w(p) + 2).sum();
        if used > cave.width as i32 {
            return false;
        }
        let mut sheet = font::Sheet::new(cave.width as i32, font::H);
        let mut x = 0;
        for p in &parts {
            match p {
                Part::Icon(rows, c) => {
                    for (yy, r) in rows.iter().enumerate() {
                        for (xx, b) in r.bytes().enumerate() {
                            if b == b'#' {
                                // a little shading: lighter at the top
                                let k = 1.0 - yy as f32 * 0.08;
                                sheet.set(x + xx as i32, yy as i32, c.map(|v| (v as f32 * k) as u8));
                            }
                        }
                    }
                }
                Part::Text(t, c) => {
                    sheet.text(x, 0, t, 1, |_, _| *c);
                }
                Part::Gap => {}
            }
            x += part_w(p) + 2;
        }
        let name = format!("{} {}", self.label(self.index), self.cave.name.to_uppercase());
        let nw = font::width(&name, 1);
        if x + 4 + nw <= cave.width as i32 {
            sheet.text(cave.width as i32 - nw, 0, &name, 1, |_, _| amber);
        }
        sheet.blit(cave.x, cave.y - 3, clip, buf);
        true
    }

    /// The size to draw at in a view of `w` x `h` cells.
    fn zoom_for(&self, w: usize, h: usize) -> Zoom {
        let (cw, ch) = (self.world.w, self.world.h);
        match self.gfx {
            Gfx::Glyphs => Zoom::GLYPH,
            Gfx::Pixels => self.zoom.unwrap_or_else(|| Zoom::fit_pixels(cw, ch, w, h)),
            Gfx::Auto => self.zoom.unwrap_or_else(|| Zoom::fit(cw, ch, w, h)),
        }
    }

    /// `G`: characters to half-blocks (at the fitting size) and back.
    fn toggle_gfx(&mut self, w: usize, h: usize) {
        self.gfx = if self.zoom_for(w, h) == Zoom::GLYPH { Gfx::Pixels } else { Gfx::Glyphs };
        self.zoom = None;
        self.snap_cam = true;
        info!("graphics {:?}", self.gfx);
    }

    /// `+`/`-`: step the size; stepping below 4 px is characters.
    fn step_zoom(&mut self, by: i32, w: usize, h: usize) {
        match self.zoom_for(w, h).step(by) {
            Zoom::GLYPH => (self.gfx, self.zoom) = (Gfx::Glyphs, None),
            z => (self.gfx, self.zoom) = (Gfx::Pixels, Some(z)),
        }
        self.snap_cam = true;
        info!("graphics {:?} zoom {}", self.gfx, self.zoom.map_or("fit".into(), |z| z.name()));
    }

    /// Keep the hero inside a dead zone in the middle of the view, easing there; a
    /// cave smaller than the view sits still.
    fn pixel_camera(&mut self, px: i32, (cw, ch): (i32, i32), (vw, vh): (i32, i32)) -> (i32, i32) {
        let (mut tx, mut ty) = self.pcam;
        if let Some(p) = self.world.focus() {
            let (hx, hy) = ((p % self.world.w) as i32 * px + px / 2, (p / self.world.w) as i32 * px + px / 2);
            let axis = |cam: &mut f32, pos: i32, view: i32| {
                let margin = view / 4;
                if (pos as f32) < *cam + margin as f32 {
                    *cam = (pos - margin) as f32;
                } else if (pos as f32) > *cam + (view - margin) as f32 {
                    *cam = (pos - view + margin) as f32;
                }
            };
            if self.snap_cam {
                // a new cave starts centred on the hero (or the inbox)
                (tx, ty) = ((hx - vw / 2) as f32, (hy - vh / 2) as f32);
            } else {
                axis(&mut tx, hx, vw);
                axis(&mut ty, hy, vh);
            }
        } else if self.snap_cam {
            let inbox = self.world.cells.iter().position(|&e| e == engine::El::Inbox).unwrap_or(0);
            let (ix, iy) = ((inbox % self.world.w) as i32 * px, (inbox / self.world.w) as i32 * px);
            (tx, ty) = ((ix - vw / 2) as f32, (iy - vh / 2) as f32);
        }
        tx = tx.clamp(0.0, (cw - vw).max(0) as f32);
        ty = ty.clamp(0.0, (ch - vh).max(0) as f32);
        if self.snap_cam {
            self.pcam = (tx, ty);
            self.snap_cam = self.world.player().is_none() && self.world.phase == Phase::Hatching;
        } else {
            self.pcam.0 += (tx - self.pcam.0) * 0.2;
            self.pcam.1 += (ty - self.pcam.1) * 0.2;
        }
        (self.pcam.0.round() as i32, self.pcam.1.round() as i32)
    }

    /// What the music should be doing this frame.
    fn music_ctrl(&self) -> music::Ctrl {
        let w = &self.world;
        let mode = match self.state {
            State::Menu | State::Browse | State::Lobby => music::Mode::Title,
            State::RaceOver => music::Mode::Cleared,
            State::Edit => music::Mode::Silent,
            State::Card(_) | State::Playing => music::Mode::Cave,
            State::Bonus | State::Cleared(_) => music::Mode::Cleared,
            State::GameOver => music::Mode::GameOver,
        };
        let live = self.state == State::Playing && w.phase == Phase::Playing;
        music::Ctrl {
            mode,
            urgency: if live && w.time_left <= 10 { (11 - w.time_left) as f32 / 11.0 } else { 0.0 },
            magic: live && w.magic == engine::MagicState::Active,
            amoeba: live && w.cells.contains(&engine::El::Amoeba),
            open: w.exit_open(),
            paused: self.paused,
            muted: false,
        }
    }

    fn snapshot_log(&self) {
        if let Some(r) = &self.race {
            debug!(
                "race stage {:?} round {} cave {} go {} ticks mine {} theirs {} out {:?}/{:?} result {:?} restarts {:?} mismatches {} wins {:?}",
                r.stage, r.round, r.cave + 1, r.go, r.my_ticks, r.their_ticks, r.mine, r.theirs, r.result, r.restarts, r.mismatches, r.wins
            );
        }
        let w = &self.world;
        debug!(
            "state {:?} phase {:?} tick {} heroes {:?} diamonds {}/{} time {} score {} lives {} magic {:?} amoeba_fast {} keys {:?} gravity {:?} flow_reversed {} scrolled {} paused {}",
            self.state,
            w.phase,
            w.ticks,
            w.heroes.iter().map(|h| (h.pos.map(|p| (p % w.w, p / w.w)), h.facing, h.out, h.lost)).collect::<Vec<_>>(),
            w.diamonds,
            w.quota,
            w.time_left,
            self.score,
            self.lives,
            w.magic,
            w.amoeba_fast,
            w.keys,
            w.gravity,
            w.flow_reversed,
            w.scrolled,
            self.paused
        );
    }
}

/// A `w` x `h` rectangle centred in `area`, one row in from the top for the HUD.
fn centred(area: Rect, w: u16, h: u16) -> Rect {
    let x = area.x + area.width.saturating_sub(w) / 2;
    let y = area.y + 1 + (area.height - 2).saturating_sub(h) / 2;
    Rect::new(x, y, w.min(area.width), h.min(area.height - 2))
}

/// How a run begins: the menu, a race hosted, or a race joined by ticket.
enum Begin {
    Menu,
    Host,
    Join(String),
}

fn run(cave: Option<usize>, level: u32, (gfx, zoom): (Gfx, Option<Zoom>), mut audio: Audio, browse_first: bool, begin: Begin) -> io::Result<()> {
    let mut terminal = ratatui::init();
    let kitty = supports_keyboard_enhancement().unwrap_or(false);
    if kitty {
        let flags = KeyboardEnhancementFlags::DISAMBIGUATE_ESCAPE_CODES | KeyboardEnhancementFlags::REPORT_EVENT_TYPES;
        execute!(io::stdout(), PushKeyboardEnhancementFlags(flags))?;
    }
    execute!(io::stdout(), event::EnableBracketedPaste)?;
    info!("start: kitty keyboard = {kitty}, level {level}");
    let mut input = Input::new(kitty);
    let mut session = match cave {
        Some(i) => Session::new(i, level, seed()),
        None => Session::menu(level),
    };
    (session.gfx, session.zoom) = (gfx, zoom);
    if browse_first && cave.is_none() {
        session.open_browser();
    }
    match begin {
        Begin::Menu => {}
        Begin::Host => {
            session.open_race();
            if let Some(r) = &mut session.race {
                r.start_hosting();
            }
        }
        Begin::Join(t) => {
            session.open_race();
            if let Some(r) = &mut session.race
                && !r.join_ticket(&t)
            {
                r.start_ticket();
                r.typed = t;
            }
        }
    }
    let mut last = Instant::now();
    let mut last_log = Instant::now();
    let mut mouse_on = false;

    let result = loop {
        let deadline = last + FRAME;
        while event::poll(deadline.saturating_duration_since(Instant::now()))? {
            let ev = event::read()?;
            if session.state == State::Edit {
                // the editor takes keys and the mouse as they are
                match ev {
                    TermEvent::Key(k) if k.modifiers.contains(event::KeyModifiers::CONTROL) && k.code == event::KeyCode::Char('c') => input.quit = true,
                    TermEvent::Key(k) => {
                        debug!("editor key {:?} {:?} {:?}", k.code, k.kind, k.modifiers);
                        session.editor_key(k);
                        input.take_menu();
                    }
                    TermEvent::Mouse(m) => {
                        if let Some(e) = &mut session.editor {
                            e.mouse(m);
                        }
                    }
                    _ => {}
                }
                continue;
            }
            if session.state == State::Lobby {
                match &ev {
                    TermEvent::Key(k) if session.lobby_key(*k) => continue,
                    TermEvent::Paste(t) => {
                        session.lobby_paste(t);
                        continue;
                    }
                    _ => {}
                }
            }
            if let TermEvent::Key(k) = ev {
                input.on_key(k, Instant::now());
            }
        }
        // the mouse is caught only while the editor is open
        let want_mouse = session.state == State::Edit;
        if want_mouse != mouse_on {
            mouse_on = want_mouse;
            if mouse_on {
                execute!(io::stdout(), event::EnableMouseCapture)?;
            } else {
                execute!(io::stdout(), event::DisableMouseCapture)?;
            }
        }
        input.poll_pads();
        if input.quit {
            break Ok(());
        }
        // Esc: out of a game to the menu, and from the menu out of the game
        if std::mem::take(&mut input.back) {
            if session.state == State::Menu {
                break Ok(());
            }
            if session.state == State::Browse {
                session.browse_input(None, false, true);
                input.take_menu();
                continue;
            }
            if session.state == State::Lobby {
                session.lobby_back();
                input.take_menu();
                continue;
            }
            session.to_menu();
            // a Space or Enter pressed in the cave must not start a new game at once
            input.take_menu();
        }
        if std::mem::take(&mut input.pause) && session.state == State::Playing && session.race.is_none() {
            session.paused = !session.paused;
            input.pressed = false;
            info!("{}", if session.paused { "paused" } else { "resumed" });
        }
        let size = terminal.size()?;
        let room = (size.width as usize, (size.height as usize).saturating_sub(2));
        if std::mem::take(&mut input.zoom_auto) {
            (session.gfx, session.zoom) = (Gfx::Auto, None);
            session.snap_cam = true;
            info!("graphics auto");
        }
        if std::mem::take(&mut input.mute) {
            audio.toggle_mute();
            session.toast = Some((if audio.muted { "SOUND OFF" } else { "SOUND ON" }.into(), 60));
        }
        if std::mem::take(&mut input.music) {
            audio.toggle_music();
            session.toast = Some((if audio.no_music { "MUSIC OFF" } else { "MUSIC ON" }.into(), 60));
        }
        if std::mem::take(&mut input.toggle_gfx) {
            session.toggle_gfx(room.0, room.1);
        }
        if input.zoom != 0 {
            session.step_zoom(std::mem::take(&mut input.zoom), room.0, room.1);
        }
        let now = Instant::now();
        let dt = now.duration_since(last);
        last = now;
        session.frame(dt, &mut input);
        for s in std::mem::take(&mut session.sounds) {
            audio.play(s);
        }
        if let Some(text) = session.copy.take() {
            // OSC 52: the terminal puts it on the clipboard, where it allows
            use std::io::Write;
            let _ = write!(io::stdout(), "\x1b]52;c;{}\x07", data_encoding::BASE64.encode(text.as_bytes()));
            let _ = io::stdout().flush();
        }
        audio.music(session.music_ctrl());
        if now.duration_since(last_log) >= Duration::from_millis(500) {
            last_log = now;
            session.snapshot_log();
        }
        if let Err(e) = terminal.draw(|f| session.draw(f.area(), f.buffer_mut())) {
            break Err(e);
        }
    };
    if kitty {
        let _ = execute!(io::stdout(), PopKeyboardEnhancementFlags);
    }
    if mouse_on {
        let _ = execute!(io::stdout(), event::DisableMouseCapture);
    }
    let _ = execute!(io::stdout(), event::DisableBracketedPaste);
    ratatui::restore();
    info!("quit, score {}", session.score);
    result
}

/// Play `n` ticks headless and print the screen as plain text.
fn frame_dump(n: u64, moves: &str, cave: usize, level: u32, (w, h): (u16, u16), (gfx, zoom): (Gfx, Option<Zoom>), ppm: Option<&str>) -> io::Result<()> {
    let mut s = Session::new(cave, level, 1);
    s.state = State::Playing;
    (s.gfx, s.zoom) = (gfx, zoom);
    s.curtain_round = CURTAIN_ROUNDS + 1;
    let mut moves = moves.chars();
    for _ in 0..n {
        let cmd = match moves.next() {
            Some(c) => {
                let dir = match c.to_ascii_uppercase() {
                    'U' => Some(Dir::Up),
                    'D' => Some(Dir::Down),
                    'L' => Some(Dir::Left),
                    'R' => Some(Dir::Right),
                    _ => None,
                };
                Cmd { dir, snap: c.is_ascii_lowercase() }
            }
            None => Cmd::default(),
        };
        if s.state == State::Playing {
            s.tick(cmd);
        }
    }
    let area = Rect::new(0, 0, w, h);
    let mut buf = Buffer::empty(area);
    s.draw(area, &mut buf);
    if let Some(path) = ppm {
        // one pixel per half-block: a cell is the top and bottom pixel
        let rgb = |c: Color| match c {
            Color::Rgb(r, g, b) => [r, g, b],
            Color::Reset | Color::Black => [0, 0, 0],
            _ => [200, 200, 200],
        };
        let mut out = format!("P6\n{w} {}\n255\n", h * 2).into_bytes();
        for y in 0..h * 2 {
            for x in 0..w {
                let cell = &buf[(x, y / 2)];
                let c = if cell.symbol() == "▀" {
                    if y % 2 == 0 { rgb(cell.fg) } else { rgb(cell.bg) }
                } else if cell.symbol().trim().is_empty() {
                    rgb(cell.bg)
                } else {
                    rgb(cell.fg)
                };
                out.extend_from_slice(&c);
            }
        }
        return std::fs::write(path, out);
    }
    for y in 0..h {
        let line: String = (0..w).map(|x| buf[(x, y)].symbol().to_string()).collect();
        println!("{}", line.trim_end());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn caves_follow_in_order_and_intermissions_give_a_life() {
        let mut s = Session::new(3, 1, 1);
        assert_eq!(s.lives, LIVES);
        s.enter(4);
        assert!(s.cave.intermission);
        assert_eq!(s.lives, LIVES + 1, "entering an intermission is worth a life");
        assert!(matches!(s.state, State::Card(_)));
    }

    #[test]
    fn failing_an_intermission_costs_nothing() {
        let mut s = Session::new(4, 1, 1);
        let lives = s.lives;
        s.retry();
        assert_eq!(s.index, 5, "on to the next cave");
        assert_eq!(s.lives, lives);
        // a normal cave costs a life and is played again
        s.retry();
        assert_eq!((s.index, s.lives), (5, lives - 1));
    }

    #[test]
    fn after_the_last_cave_the_world_starts_again_one_level_up() {
        let last = cave::FILES.len() - 1;
        let mut s = Session::new(last, 2, 1);
        s.enter(last + 1);
        assert_eq!((s.index, s.level), (0, 3));
        let mut s = Session::new(last, 5, 1);
        s.enter(last + 1);
        assert_eq!(s.level, 5, "five stays five");
    }

    #[test]
    fn a_cleared_cave_counts_its_time_shows_its_results_and_goes_on() {
        let mut s = Session::new(0, 1, 1);
        s.state = State::Bonus;
        s.world.time_left = 3;
        let before = s.score;
        for _ in 0..4 {
            s.bonus();
        }
        assert_eq!(s.score, before + 3, "a point a second at level 1");
        assert!(matches!(s.state, State::Cleared(_)));
        assert_eq!(s.cleared, 1);
        let mut input = Input::new(false);
        input.pressed = true;
        s.frame(Duration::from_millis(16), &mut input);
        assert_eq!(s.index, 1);
        assert!(matches!(s.state, State::Card(_)));
    }

    fn screen(s: &mut Session, w: u16, h: u16) -> String {
        let area = Rect::new(0, 0, w, h);
        let mut buf = Buffer::empty(area);
        s.draw(area, &mut buf);
        (0..h).map(|y| (0..w).map(|x| buf[(x, y)].symbol().to_string()).collect::<String>() + "\n").collect()
    }

    #[test]
    fn the_results_show_over_the_cave_at_any_size() {
        for (w, h) in [(80, 24), (200, 60)] {
            let mut s = Session::new(0, 1, 1);
            s.world.diamonds = 13;
            s.state = State::Cleared(10);
            let text = screen(&mut s, w, h);
            assert!(text.contains("GEMS        13 of 10"), "{text}");
            assert!(text.contains("EXTRA GEMS"), "{text}");
            assert!(text.contains("NEXT  CAVE 2  ERRATIC"), "{text}");
            s.state = State::GameOver;
            s.new_best = true;
            let text = screen(&mut s, w, h);
            assert!(text.contains("NEW BEST!"), "{text}");
        }
    }

    #[test]
    fn the_title_fits_a_classic_terminal() {
        let mut s = Session::menu(1);
        let text = screen(&mut s, 80, 24);
        assert!(text.contains("CAVE 17  TALUS"), "{text}");
        assert!(text.contains("Esc quit"), "{text}");
    }

    #[test]
    fn the_last_life_lost_is_game_over() {
        let mut s = Session::new(0, 1, 1);
        s.lives = 1;
        s.retry();
        assert_eq!(s.state, State::GameOver);
    }

    /// A small cave for two: the inbox, dirt, the exit below.
    fn coop_session() -> Session {
        let c = cave::parse("name: pair\nvalue: 10 20\nquota: 0 0 0 0 0\ntime: 99 99 99 99 99\nseed: 1 2 3 4 5\ngrid:\nWWWWWWW\nW  P::W\nW  :::W\nW  :::W\nWWWXWWW\n").unwrap();
        let set = import::Set { name: "t".into(), author: String::new(), source: Default::default(), caves: vec![c], skipped: Vec::new() };
        let mut s = Session::new_in(Some(Rc::new(set)), 0, 1, 1);
        s.set_coop(true);
        s.state = State::Playing;
        for _ in 0..200 {
            if s.world.heroes.iter().all(|h| h.born) {
                break;
            }
            s.tick_all([Cmd::default(); 2]);
        }
        s
    }

    #[test]
    fn a_digger_lost_on_the_way_costs_a_man() {
        let mut s = coop_session();
        assert_eq!(s.world.heroes.len(), 2);
        let men = s.lives;
        // the second digger meets a firefly; the first walks out
        let i = s.world.heroes[1].pos.unwrap();
        s.world.cells[i + s.world.w] = engine::El::Firefly(Dir::Left);
        let go = |d| Cmd { dir: Some(d), snap: false };
        s.tick_all([go(Dir::Left), Cmd::default()]);
        s.tick_all([go(Dir::Left), Cmd::default()]);
        for _ in 0..6 {
            s.tick_all([Cmd::default(); 2]);
        }
        assert!(s.toast.as_ref().is_some_and(|t| t.0.contains("LOST")), "{:?}", s.toast);
        for d in [Dir::Down, Dir::Down, Dir::Right, Dir::Right, Dir::Down] {
            s.tick_all([go(d), Cmd::default()]);
        }
        assert_eq!(s.state, State::Bonus, "{:?}", s.world.heroes);
        assert_eq!(s.lives, men - 1);
        let text = screen(&mut s, 100, 30);
        assert!(text.contains("DIGGERS LOST"), "{text}");
    }

    #[test]
    fn a_new_start_keeps_both_diggers() {
        let mut s = coop_session();
        s.lives = 3;
        s.world.phase = Phase::TimeUp;
        s.retry();
        assert_eq!(s.world.heroes.len(), 2, "a retry is for two again");
        assert_eq!(s.lives, 2, "the team loses one man for a failed cave");
    }

    #[test]
    fn the_menu_switches_to_two_diggers() {
        let mut s = Session::menu(1);
        s.menu_start = cave::STARTS.len() + 2;
        let mut input = Input::new(false);
        input.on_key(event::KeyEvent::new(event::KeyCode::Enter, event::KeyModifiers::NONE), Instant::now());
        s.frame(Duration::from_millis(16), &mut input);
        assert!(s.menu_coop);
        assert!(screen(&mut s, 80, 24).contains("DIGGERS  TWO"));
        s.menu_start = 0;
        input.on_key(event::KeyEvent::new(event::KeyCode::Char(' '), event::KeyModifiers::NONE), Instant::now() + Duration::from_millis(400));
        s.frame(Duration::from_millis(16), &mut input);
        assert!(s.coop && s.world.heroes.len() == 2, "a new game for two");
    }

    #[test]
    fn the_menu_opens_a_race_and_a_ticket_can_be_typed_or_pasted() {
        let mut s = Session::menu(2);
        s.menu_start = cave::STARTS.len() + 3;
        let mut input = Input::new(false);
        input.on_key(event::KeyEvent::new(event::KeyCode::Enter, event::KeyModifiers::NONE), Instant::now());
        s.frame(Duration::from_millis(16), &mut input);
        assert_eq!(s.state, State::Lobby);
        assert!(screen(&mut s, 80, 24).contains("JOIN BY TICKET"));
        // down twice and Enter: the ticket box
        for _ in 0..2 {
            s.lobby_nav(Some(Dir::Down), false);
        }
        s.lobby_nav(None, true);
        assert_eq!(s.race.as_ref().unwrap().stage, Stage::Ticket);
        for c in "moraen".chars() {
            assert!(s.lobby_key(event::KeyEvent::new(event::KeyCode::Char(c), event::KeyModifiers::NONE)));
        }
        s.lobby_paste("abc\n");
        assert_eq!(s.race.as_ref().unwrap().typed, "moraenabc");
        // a bad ticket is refused, the box stays
        s.lobby_key(event::KeyEvent::new(event::KeyCode::Enter, event::KeyModifiers::NONE));
        let r = s.race.as_ref().unwrap();
        assert_eq!((r.stage, r.note.as_str()), (Stage::Ticket, "the ticket is garbled"));
        // Esc goes back a step, then out to the menu
        s.lobby_key(event::KeyEvent::new(event::KeyCode::Esc, event::KeyModifiers::NONE));
        assert_eq!(s.race.as_ref().unwrap().stage, Stage::Choose);
        s.lobby_back();
        assert_eq!(s.state, State::Menu);
        assert!(s.race.is_none());
    }

    #[test]
    fn a_race_cave_starts_again_on_death_and_shows_both_caves() {
        let mut s = Session::menu(1);
        s.race = Some(Box::new(Race::choose()));
        if let Some(r) = &mut s.race {
            r.begin(1, 0, &cave::load(0), 1, 9);
            r.go = true;
        }
        s.race_world(0, 1, 9);
        s.state = State::Playing;
        s.world.phase = Phase::Dead;
        s.world.unseen = 1000;
        let mut input = Input::new(false);
        input.pressed = true;
        s.frame(Duration::from_millis(16), &mut input);
        assert_eq!(s.world.phase, Phase::Hatching, "the same cave again");
        assert_eq!(s.lives, LIVES, "a race costs no men");
        assert_eq!(s.race.as_ref().unwrap().restarts[0], 1);
        let text = screen(&mut s, 120, 36);
        assert!(text.contains("RACE  you"), "{text}");
    }
}
