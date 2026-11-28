//! The cave engine: the 1984 tick model, faithfully.
//!
//! One tick is one scan of the grid in place, row by row, left to right. Objects move
//! by writing into neighbouring cells at once (no double buffer); every cell written
//! this tick is marked scanned, so a thing that moved right or down is not met again
//! later in the same scan. Scan order decides races. The player's input is read once
//! per tick, when the scan reaches the player. Rules, numbers and their sources are in
//! `research/boulder-dash.md`; the quirks we chose are listed in `CLAUDE.md`.
//!
//! Deterministic: the same cave, level, seed and per-tick input give the same game, so
//! a replay is just the input list.

use crate::cave::{Cave, Tile};

/// A game second, in milliseconds of cave time (NTSC-like: a second on the clock is
/// a real second at the nominal tick rate).
pub const SECOND_MS: u32 = 1000;
/// Game seconds from the start until the inbox hatches (BD1 disassembly: 4).
pub const HATCH_SECS: u32 = 4;
/// Ticks a troll waits after a throw before it can throw again (about 1.5 s).
pub const TROLL_COOL: u8 = 12;
/// How far a troll sees the player to throw at, in cells.
pub const TROLL_REACH: usize = 12;
/// Seconds left on the clock when, by default, the thaw wakes the trolls.
pub const TROLL_SECS: u32 = 30;
/// How close (steps across and down) the player can come before a troll wakes.
pub const TROLL_SENSE: usize = 2;
/// Ticks a crushed troll's "OOF!" stays up.
pub const SHOUT_TICKS: u8 = 10;
/// Ticks a glitch tile stays wall, then as long dirt, each at its own phase.
pub const GLITCH_TICKS: u64 = 10;
/// The chance in 256 that the typing cursor types a boulder, not a space.
pub const CURSOR_TYPES: u8 = 88;
/// Ticks between the typing cursor's steps, and its pause at a carriage return.
pub const CURSOR_STEP: u8 = 1;
pub const CURSOR_RETURN: u8 = 4;
/// Ticks without the player in the grid before a press ends the cave (BD1: 16).
pub const GRACE_TICKS: u32 = 16;
/// Tick length per difficulty level, in ms: BD1's CaveDelay 12, 6, 3, 1, 0 through
/// GDash's measured model (88 ms + 3.66 ms per delay unit + element cost, about
/// 150 ms on level 1), rounded to whole PAL fields.
pub const TICK_MS: [u32; 5] = [150, 130, 120, 110, 100];
/// Intermissions run faster: a 60 ms base instead of 88.
pub const TICK_MS_INTERMISSION: [u32; 5] = [120, 100, 90, 80, 70];

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Dir {
    Up,
    Right,
    Down,
    Left,
}

impl Dir {
    pub const ALL: [Dir; 4] = [Dir::Up, Dir::Right, Dir::Down, Dir::Left];

    /// A quarter turn anticlockwise.
    pub fn left(self) -> Dir {
        match self {
            Dir::Up => Dir::Left,
            Dir::Left => Dir::Down,
            Dir::Down => Dir::Right,
            Dir::Right => Dir::Up,
        }
    }

    /// A quarter turn clockwise.
    pub fn right(self) -> Dir {
        match self {
            Dir::Up => Dir::Right,
            Dir::Right => Dir::Down,
            Dir::Down => Dir::Left,
            Dir::Left => Dir::Up,
        }
    }

    pub fn horizontal(self) -> bool {
        matches!(self, Dir::Left | Dir::Right)
    }

    /// The opposite way.
    pub fn back(self) -> Dir {
        self.left().left()
    }

    fn dxy(self) -> (i32, i32) {
        match self {
            Dir::Up => (0, -1),
            Dir::Right => (1, 0),
            Dir::Down => (0, 1),
            Dir::Left => (-1, 0),
        }
    }
}

/// Which ways a frost wall (the 1980s expanding wall) grows.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Grow {
    /// Left, or right when left is taken (GDash's rule: one side a tick).
    Across,
    /// Up, or down when up is taken.
    Upright,
    /// Every way at once.
    All,
}

/// What a cell holds. State lives in the element: falling or not, a fly's facing.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum El {
    Space,
    Dirt,
    Brick,
    Steel,
    Magic,
    Boulder,
    BoulderFalling,
    Diamond,
    DiamondFalling,
    /// Follows the wall on its left; blows up to space.
    Firefly(Dir),
    /// Follows the wall on its right; blows up to diamonds.
    Butterfly(Dir),
    Amoeba,
    /// A stone troll asleep: a boulder in every way (it falls, rolls, is pushed and
    /// things roll off it), except that it blinks, wakes when the player comes close,
    /// never goes through a magic wall, and a falling stone kills it.
    TrollAsleep,
    TrollFalling,
    /// A stone troll awake: too heavy to climb, it walks the ground left or right
    /// every other tick, turning at anything in its way and dropping off ledges; it
    /// kills what it touches and throws stones down or sideways at the player. A falling
    /// stone kills it ("OOF!") and leaves a plain boulder; daylight from the open exit
    /// turns it back to stone.
    Troll { dir: Dir, cool: u8, rest: bool },
    /// A stone a troll threw sideways: one cell a tick; it kills the player it hits
    /// and drops as a boulder against anything else.
    Thrown(Dir),
    Inbox,
    /// The three stages between the inbox and the player, one per tick.
    Hatching(u8),
    /// A hero: 0 is the first digger, 1 the second in a game for two.
    Player(u8),
    Outbox,
    OutboxOpen,
    /// Solid for four ticks, then space (or a diamond, or a boulder: `rubble`).
    Blast { stage: u8, diamonds: bool, rubble: bool },
    /// Frost wall, the expanding wall of the later games: a wall (not rounded)
    /// that grows one cell a tick into the space beside it.
    Frost(Grow),
    /// Mire, the later games' slime: a wall a boulder or gem resting on it sinks
    /// through when there is space below, by chance each tick.
    Mire,
    /// A rune key (0 to 2), taken like a gem; the hero carries it until a door
    /// of its colour uses it up.
    Key(u8),
    /// A rune door (0 to 2): a wall until the hero holds a key of its colour, then
    /// he walks through it, the door is gone and so is the key (as in GDash).
    Door(u8),
    /// Ice flow (the later games' conveyor belt): a wall that carries whatever rests
    /// on it, the hero too, a cell a tick the way it runs (left or right).
    Flow(Dir),
    /// The flow lever: walk into it and every ice flow runs the other way.
    FlowLever,
    /// The lodestone (the later games' gravity switch): walk into it and from then on
    /// stones and gems fall the way you pushed.
    Lodestone,
    /// A glitch tile: wall, then dirt, then wall again, each for `GLITCH_TICKS`;
    /// dug while it is dirt, it is gone. `true` while it is wall.
    Glitch(bool),
    /// The typing cursor: it runs right along its line through space a cell at a
    /// time, leaving a boulder or a space behind, and goes back to its home column
    /// at the end of the line. It stops when the exit opens.
    Cursor { home: u8, wait: u8 },
}

impl El {
    /// Things roll off these: brick and resting boulders and diamonds, nothing else.
    pub fn rounded(self) -> bool {
        matches!(self, El::Brick | El::Boulder | El::Diamond | El::TrollAsleep)
    }
}

/// One tick's input for the player: a direction (diagonals already resolved,
/// horizontal wins) and whether the snap button is held.
#[derive(Clone, Copy, Default, PartialEq, Eq, Hash, Debug)]
pub struct Cmd {
    pub dir: Option<Dir>,
    pub snap: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Phase {
    /// Counting down to the player's arrival; the cave already runs.
    Hatching,
    Playing,
    /// Into the open exit. The cave stops.
    Won,
    /// The player is gone; the cave keeps running.
    Dead,
    /// The clock ran out. The cave stops.
    TimeUp,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MagicState {
    Dormant,
    Active,
    Expired,
}

/// Things that happened during a tick, for sound, effects and the log.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Event {
    Hatched,
    Born,
    Dig,
    Collect,
    ExitOpened,
    Push,
    BoulderStart,
    BoulderLand,
    DiamondLand,
    Explosion,
    MagicActivated,
    MagicExpired,
    MagicPass,
    AmoebaToBoulders,
    AmoebaToDiamonds,
    /// One of the last ten seconds ticked away.
    TimePing,
    TrollWoke,
    TrollThrew,
    TrollFroze,
    TrollCrushed,
    /// A frost wall grew a cell.
    Frost,
    /// A stone or gem sank through mire.
    Sank,
    /// The hero took a rune key, or opened a door with one.
    Key,
    DoorOpened,
    /// The flow lever was pulled; the lodestone turned the fall.
    FlowTurned,
    GravityTurned,
    /// The cave scrolled up a line; the cursor typed a boulder, or went back.
    Scrolled,
    Typed,
    CarriageReturn,
    /// In a game for two: one hero went out through the exit, or was lost, and
    /// the other is still in the cave.
    HeroOut,
    HeroLost,
    Died,
    Won,
    TimeUp,
}

/// FNV-1a, for `World::digest`: the same on every machine and Rust version,
/// which the standard hasher does not promise. Sizes are hashed as 64 bits.
struct Fnv(u64);

impl std::hash::Hasher for Fnv {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.0 = (self.0 ^ b as u64).wrapping_mul(0x100_0000_01b3);
        }
    }
    fn write_usize(&mut self, n: usize) {
        self.write(&(n as u64).to_le_bytes());
    }
    fn write_isize(&mut self, n: isize) {
        self.write(&(n as i64).to_le_bytes());
    }
}

/// Gameplay randomness (pushes, amoeba). BD1 used an unseeded CIA timer; we seed a
/// SplitMix64 so games replay.
#[derive(Clone, Debug)]
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Rng {
        Rng(seed)
    }

    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    pub fn byte(&mut self) -> u8 {
        (self.next() >> 56) as u8
    }
}

/// The C64 generator the 1984 game used to scatter a cave's random fill, seeded per
/// difficulty level (Broadribb; identical in the disassembly and GDash's
/// `C64RandomGenerator::random`, checked against GDash's source).
#[derive(Clone, Debug)]
pub struct C64Rng {
    s1: u8,
    s2: u8,
}

impl C64Rng {
    pub fn new(seed: u8) -> C64Rng {
        C64Rng { s1: 0, s2: seed }
    }

    /// A 16-bit seed, high byte first (GDash's `set_seed`, for imported caves).
    pub fn from_seed16(seed: u16) -> C64Rng {
        C64Rng { s1: (seed >> 8) as u8, s2: seed as u8 }
    }

    pub fn next(&mut self) -> u8 {
        let t1 = ((self.s1 & 1) as u32) << 7;
        let t2 = ((self.s2 >> 1) & 0x7F) as u32;
        let mut r = self.s2 as u32 + (((self.s2 & 1) as u32) << 7);
        let mut c = r >> 8;
        r &= 0xFF;
        r = r + c + 0x13;
        c = r >> 8;
        self.s2 = (r & 0xFF) as u8;
        r = self.s1 as u32 + c + t1;
        c = r >> 8;
        r &= 0xFF;
        self.s1 = ((r + c + t2) & 0xFF) as u8;
        self.s1
    }
}

/// A cave in play.
#[derive(Clone, Debug)]
pub struct World {
    pub w: usize,
    pub h: usize,
    pub cells: Vec<El>,
    scanned: Vec<bool>,
    rng: Rng,
    pub tick_ms: u32,
    pub ticks: u64,
    /// Cave time not yet making up a whole game second.
    sub_ms: u32,
    pub phase: Phase,
    pub hatch_left: u32,
    pub time_left: u32,
    pub diamonds: u32,
    pub quota: u32,
    /// What the next diamond is worth (switches to the extra value at the quota).
    pub value: u32,
    pub extra_value: u32,
    pub score: u32,
    pub magic: MagicState,
    pub magic_secs: u32,
    pub magic_left: u32,
    /// Seconds of slow amoeba growth, then fast.
    pub amoeba_slow_secs: u32,
    amoeba_secs: u32,
    pub amoeba_fast: bool,
    pub amoeba_threshold: u32,
    amoeba_count_last: u32,
    amoeba_could_grow_last: bool,
    /// The diggers: one, or two in a game for two (co-op). Hero `k` is
    /// `El::Player(k)` in the grid.
    pub heroes: Vec<Hero>,
    /// Where the inbox was when it hatched, for a second hero who could not be
    /// placed beside it yet.
    inbox: Option<usize>,
    /// The chance in 256 that mire lets a stone or gem through, each tick.
    pub mire: u16,
    born: bool,
    /// Ticks since a hero was last seen in the grid.
    pub unseen: u32,
    /// Frames of the white flash when the exit opens.
    pub flash: u32,
    /// Seconds left on the clock when the thaw reaches the sleeping trolls.
    pub troll_wake_secs: u32,
    /// Short cries over cells, ticks left to show: a crushed troll's "OOF!".
    pub shouts: Vec<(usize, u8)>,
    /// The rune keys the hero carries, by colour.
    pub keys: [u8; 3],
    /// The way stones and gems fall (the lodestone turns it).
    pub gravity: Dir,
    /// Every ice flow runs the other way (the flow lever).
    pub flow_reversed: bool,
    /// Ticks between the cave scrolling up a line, 0 for a still cave; ticks left
    /// until the next line.
    pub scroll: u32,
    pub scroll_left: u32,
    /// Lines scrolled so far.
    pub scrolled: u32,
    /// What new lines are made of: dirt, then these (element, chance in 256).
    scroll_fill: Vec<(El, u8)>,
    pub events: Vec<Event>,
}

/// One digger's own state. The gems, the quota, the keys and the clock are the
/// cave's, shared by both in a game for two.
#[derive(Clone, Debug, Hash)]
pub struct Hero {
    /// Where the hero is, if in the grid.
    pub pos: Option<usize>,
    pub facing: Dir,
    /// The hero walked this tick (for the walking animation).
    pub moved: bool,
    /// Ticks the hero has stood without a command (for the idle animation).
    pub idle: u32,
    /// Last tick's direction, so a lever pulls once per press, not every tick.
    last_dir: Option<Dir>,
    pub born: bool,
    /// Through the open exit, waiting for the other hero.
    pub out: bool,
    /// Lost in this cave (crushed, blown up, scrolled off).
    pub lost: bool,
}

impl Hero {
    fn new() -> Hero {
        Hero { pos: None, facing: Dir::Right, moved: false, idle: 0, last_dir: None, born: false, out: false, lost: false }
    }

    /// Still in the cave, or still to arrive.
    pub fn in_play(&self) -> bool {
        !self.out && !self.lost
    }
}

impl World {
    /// Build a cave at a difficulty level (1 to 5), with a seed for gameplay rolls.
    ///
    /// Like the 1984 caves: every interior cell rolls the level's C64 generator once,
    /// in scan order, and each fill pair (later ones win) whose chance beats the roll
    /// places its element. Only plain dirt (`.`) takes the fill; everything else in
    /// the grid is drawn on top, as the original's explicit objects were.
    pub fn new(cave: &Cave, level: u32, seed: u64) -> World {
        let level = level.clamp(1, 5);
        let li = (level - 1) as usize;
        let (w, h) = (cave.w, cave.h);
        let mut fill_rng = C64Rng::new(cave.seeds[li]);
        let mut cells = Vec::with_capacity(w * h);
        // an imported cave comes drawn out for each level, its fill already in
        let grid = cave.levels.get(li).unwrap_or(&cave.grid);
        let (w, h) = (grid.first().map_or(w, Vec::len), grid.len());
        for y in 0..h {
            for x in 0..w {
                let tile = grid[y][x];
                let interior = y > 0 && y + 1 < h;
                let mut el = tile.element();
                if tile == Tile::Cursor {
                    el = El::Cursor { home: x.min(255) as u8, wait: 0 };
                }
                if interior {
                    let r = fill_rng.next();
                    if tile == Tile::Dirt {
                        for &(fill, chance) in &cave.fill {
                            if r < chance {
                                el = fill.element();
                            }
                        }
                    }
                }
                cells.push(el);
            }
        }
        let n = cells.len();
        let tick_ms = if cave.intermission { TICK_MS_INTERMISSION[li] } else { TICK_MS[li] };
        World {
            w,
            h,
            cells,
            scanned: vec![false; n],
            rng: Rng::new(seed ^ ((level as u64) << 56)),
            tick_ms,
            ticks: 0,
            sub_ms: 0,
            phase: Phase::Hatching,
            hatch_left: HATCH_SECS,
            time_left: cave.times[li],
            diamonds: 0,
            quota: cave.quotas[li],
            value: cave.value,
            extra_value: cave.extra_value,
            score: 0,
            magic: MagicState::Dormant,
            magic_secs: cave.magic_secs,
            magic_left: 0,
            amoeba_slow_secs: cave.amoeba_secs,
            amoeba_secs: 0,
            amoeba_fast: false,
            // BD1: 200 cells of a 40x22 cave; scaled for other sizes (BDCFF's 0.227)
            amoeba_threshold: ((n as u32) * 227 + 500) / 1000,
            amoeba_count_last: 0,
            amoeba_could_grow_last: true,
            heroes: vec![Hero::new()],
            inbox: None,
            mire: cave.mire,
            born: false,
            unseen: 0,
            flash: 0,
            troll_wake_secs: cave.troll_secs,
            shouts: Vec::new(),
            keys: [0; 3],
            gravity: Dir::Down,
            flow_reversed: false,
            scroll: cave.scroll,
            scroll_left: cave.scroll,
            scrolled: 0,
            scroll_fill: cave.fill.iter().map(|&(t, n)| (t.element(), n)).collect(),
            events: Vec::new(),
        }
    }

    #[cfg(test)]
    pub fn at(&self, x: usize, y: usize) -> El {
        self.cells[y * self.w + x]
    }

    #[cfg(test)]
    pub fn set(&mut self, x: usize, y: usize, el: El) {
        self.cells[y * self.w + x] = el;
    }

    #[cfg(test)]
    pub fn dir_right_for_test(&mut self, x: usize, y: usize) {
        if let El::Troll { cool, rest, .. } = self.cells[y * self.w + x] {
            self.cells[y * self.w + x] = El::Troll { dir: Dir::Right, cool, rest };
        }
    }

    pub fn exit_open(&self) -> bool {
        self.diamonds >= self.quota
    }

    /// Play with `n` diggers (1 or 2). Call before the first tick: the second
    /// hero hatches beside the first.
    pub fn set_heroes(&mut self, n: usize) {
        self.heroes.resize_with(n.clamp(1, 2), Hero::new);
    }

    /// Where the first hero still in the grid is.
    pub fn player(&self) -> Option<usize> {
        self.heroes.iter().find_map(|h| h.pos)
    }

    /// The cell the view should keep in sight: the one hero in the grid, or the
    /// middle between two.
    pub fn focus(&self) -> Option<usize> {
        let at: Vec<usize> = self.heroes.iter().filter_map(|h| h.pos).collect();
        let (first, last) = (*at.first()?, *at.last()?);
        let (x, y) = ((first % self.w + last % self.w) / 2, (first / self.w + last / self.w) / 2);
        Some(y * self.w + x)
    }

    /// Heroes lost in this cave.
    pub fn lost(&self) -> u32 {
        self.heroes.iter().filter(|h| h.lost).count() as u32
    }

    /// A fingerprint of everything that decides what happens next: two copies of
    /// a cave fed the same commands must agree on it tick for tick, on any
    /// machine (the race keeps a copy of the rival's cave this way).
    pub fn digest(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = Fnv(0xcbf2_9ce4_8422_2325);
        self.cells.hash(&mut h);
        self.heroes.hash(&mut h);
        self.rng.0.hash(&mut h);
        (self.ticks, self.sub_ms, self.time_left, self.diamonds, self.score, self.keys).hash(&mut h);
        (self.magic as u8, self.magic_left, self.amoeba_fast, self.amoeba_secs, self.amoeba_count_last, self.amoeba_could_grow_last).hash(&mut h);
        (self.gravity, self.flow_reversed, self.scroll_left, self.scrolled, self.phase as u8, self.unseen).hash(&mut h);
        h.finish()
    }

    /// The cell one step from `i`, if it is inside the cave. Off-grid reads as steel.
    fn step(&self, i: usize, d: Dir) -> Option<usize> {
        let (dx, dy) = d.dxy();
        let x = (i % self.w) as i32 + dx;
        let y = (i / self.w) as i32 + dy;
        (x >= 0 && y >= 0 && (x as usize) < self.w && (y as usize) < self.h).then(|| y as usize * self.w + x as usize)
    }

    fn get(&self, i: Option<usize>) -> El {
        i.map_or(El::Steel, |i| self.cells[i])
    }

    /// Write `el` at `i` and mark it scanned, so it is not processed again this tick.
    fn put(&mut self, i: usize, el: El) {
        self.cells[i] = el;
        self.scanned[i] = true;
    }

    /// Run one tick with this input for the (first) hero.
    pub fn tick(&mut self, cmd: Cmd) {
        self.tick_all(&[cmd]);
    }

    /// Run one tick with each hero's input (a hero without one stands still).
    pub fn tick_all(&mut self, cmds: &[Cmd]) {
        self.events.clear();
        if matches!(self.phase, Phase::Won | Phase::TimeUp) {
            return;
        }
        self.flash = self.flash.saturating_sub(1);
        self.shouts.retain_mut(|(_, t)| {
            *t -= 1;
            *t > 0
        });
        for h in &mut self.heroes {
            h.moved = false;
        }
        // the amoeba's fate is decided from last tick's count
        let amoeba_to = if self.amoeba_count_last >= self.amoeba_threshold {
            Some(El::Boulder)
        } else if self.amoeba_count_last > 0 && !self.amoeba_could_grow_last {
            Some(El::Diamond)
        } else {
            None
        };
        match amoeba_to {
            Some(El::Boulder) => self.events.push(Event::AmoebaToBoulders),
            Some(_) => self.events.push(Event::AmoebaToDiamonds),
            None => {}
        }
        let mut amoeba = Amoeba { to: amoeba_to, count: 0, could_grow: false };
        let mut seen = [false; 2];

        for i in 0..self.cells.len() {
            if self.scanned[i] {
                continue;
            }
            match self.cells[i] {
                El::Player(k) => {
                    let k = k as usize % 2;
                    seen[k] = true;
                    self.hero_step(i, k, cmds.get(k).copied().unwrap_or_default());
                }
                El::Boulder => self.object(i, Obj::Boulder, false),
                El::BoulderFalling => self.object(i, Obj::Boulder, true),
                El::Diamond => self.object(i, Obj::Diamond, false),
                El::DiamondFalling => self.object(i, Obj::Diamond, true),
                El::Firefly(d) => self.fly(i, d, false),
                El::Butterfly(d) => self.fly(i, d, true),
                El::TrollAsleep => {
                    if self.troll_wakes(i) {
                        self.cells[i] = El::Troll { dir: Dir::Left, cool: TROLL_COOL / 2, rest: true };
                        self.events.push(Event::TrollWoke);
                    } else {
                        self.object(i, Obj::Troll, false);
                    }
                }
                El::TrollFalling => self.object(i, Obj::Troll, true),
                El::Troll { dir, cool, rest } => self.troll(i, dir, cool, rest),
                El::Thrown(d) => self.thrown(i, d),
                El::Amoeba => self.amoeba(i, &mut amoeba),
                El::Frost(g) => self.frost(i, g),
                El::Mire => self.mire(i),
                El::Flow(d) => self.flow(i, d),
                El::Glitch(_) => {
                    // each tile on its own beat, spread over a whole wall-and-dirt cycle
                    let beat = ((i as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 40) % (2 * GLITCH_TICKS);
                    self.cells[i] = El::Glitch((self.ticks + beat) / GLITCH_TICKS % 2 == 0);
                }
                El::Cursor { home, wait } => self.cursor(i, home, wait),
                El::Blast { stage, diamonds, rubble } => {
                    self.cells[i] = if stage >= 3 {
                        if diamonds {
                            El::Diamond
                        } else if rubble {
                            El::Boulder
                        } else {
                            El::Space
                        }
                    } else {
                        El::Blast { stage: stage + 1, diamonds, rubble }
                    };
                }
                El::Inbox if self.phase != Phase::Hatching => self.cells[i] = El::Hatching(1),
                El::Hatching(n) => {
                    if n >= 3 {
                        self.cells[i] = El::Player(0);
                        self.heroes[0].pos = Some(i);
                        self.heroes[0].born = true;
                        self.born = true;
                        self.inbox = Some(i);
                        seen[0] = true;
                        self.events.push(Event::Born);
                        // the second digger steps out beside the first, or into
                        // the inbox once the first has left it
                        if self.heroes.len() > 1 {
                            let beside = [Dir::Right, Dir::Left, Dir::Down, Dir::Up]
                                .into_iter()
                                .filter_map(|d| self.step(i, d))
                                .find(|&t| matches!(self.cells[t], El::Space | El::Dirt));
                            if let Some(t) = beside {
                                self.put(t, El::Player(1));
                                self.heroes[1].pos = Some(t);
                                self.heroes[1].born = true;
                                seen[1] = true;
                            }
                        }
                    } else {
                        self.cells[i] = El::Hatching(n + 1);
                    }
                }
                El::Outbox if self.exit_open() => self.cells[i] = El::OutboxOpen,
                _ => {}
            }
        }
        self.scanned.fill(false);
        self.amoeba_count_last = amoeba.count;
        self.amoeba_could_grow_last = amoeba.could_grow;
        for (k, h) in self.heroes.iter_mut().enumerate() {
            h.last_dir = cmds.get(k).and_then(|c| c.dir);
        }
        // a second digger with no room beside the inbox comes out of it later
        if let (Some(at), Some(h)) = (self.inbox, self.heroes.get_mut(1))
            && !h.born
            && !h.lost
            && self.cells[at] == El::Space
        {
            self.cells[at] = El::Player(1);
            h.pos = Some(at);
            h.born = true;
            seen[1] = true;
            self.events.push(Event::Born);
        }
        if self.scroll > 0 && self.phase == Phase::Playing {
            self.scroll_left = self.scroll_left.saturating_sub(1);
            if self.scroll_left == 0 {
                self.scroll_left = self.scroll;
                self.scroll_up();
            }
        }

        if seen.iter().any(|&s| s) {
            self.unseen = 0;
        } else {
            self.unseen += 1;
        }
        // a hero born and not out, missing from the grid, is lost
        let mut lost_now = false;
        for (k, h) in self.heroes.iter_mut().enumerate() {
            if h.born && h.in_play() && !seen[k] {
                h.pos = None;
                h.lost = true;
                lost_now = true;
            }
        }
        if lost_now && self.phase == Phase::Playing {
            self.settle();
        }

        self.sub_ms += self.tick_ms;
        while self.sub_ms >= SECOND_MS {
            self.sub_ms -= SECOND_MS;
            self.second();
        }
        self.ticks += 1;
    }

    /// One game second passed.
    fn second(&mut self) {
        match self.phase {
            Phase::Hatching => {
                self.hatch_left = self.hatch_left.saturating_sub(1);
                if self.hatch_left == 0 {
                    self.phase = Phase::Playing;
                    self.events.push(Event::Hatched);
                }
            }
            Phase::Playing => {
                self.time_left = self.time_left.saturating_sub(1);
                if self.time_left == 0 && self.heroes.iter().any(|h| h.out) {
                    // one digger got out: the one left behind is lost to the thaw
                    for h in self.heroes.iter_mut().filter(|h| h.in_play()) {
                        h.lost = true;
                    }
                    self.phase = Phase::Won;
                    self.events.push(Event::Won);
                } else if self.time_left == 0 {
                    self.phase = Phase::TimeUp;
                    self.events.push(Event::TimeUp);
                } else if self.time_left <= 10 {
                    self.events.push(Event::TimePing);
                }
            }
            _ => {}
        }
        // the magic wall's time runs from activation, even before the player arrives
        if self.magic == MagicState::Active {
            self.magic_left = self.magic_left.saturating_sub(1);
            if self.magic_left == 0 {
                self.magic = MagicState::Expired;
                self.events.push(Event::MagicExpired);
            }
        }
        // the amoeba's slow time runs once the inbox has hatched (the disassembly)
        if self.phase != Phase::Hatching && !self.amoeba_fast {
            self.amoeba_secs += 1;
            if self.amoeba_secs >= self.amoeba_slow_secs {
                self.amoeba_fast = true;
            }
        }
    }

    /// A hero just went out or was lost: the cave goes on while the other one
    /// is still in it; otherwise it is won if anyone got out, else lost.
    fn settle(&mut self) {
        if self.heroes.iter().any(Hero::in_play) {
            self.events.push(Event::HeroLost);
            return;
        }
        if self.heroes.iter().any(|h| h.out) {
            self.phase = Phase::Won;
            self.events.push(Event::Won);
        } else {
            self.phase = Phase::Dead;
            self.events.push(Event::Died);
        }
    }

    fn hero_step(&mut self, i: usize, k: usize, cmd: Cmd) {
        let h = &mut self.heroes[k];
        h.pos = Some(i);
        h.idle = if cmd.dir.is_some() { 0 } else { h.idle.saturating_add(1) };
        let last_dir = h.last_dir;
        let Some(d) = cmd.dir else { return };
        if d.horizontal() {
            h.facing = d;
        }
        let Some(t) = self.step(i, d) else { return };
        let snap = cmd.snap;
        match self.cells[t] {
            El::Space => {
                // snapping at empty space does nothing
                if !snap {
                    self.walk(i, t, k);
                }
            }
            El::Dirt => {
                self.events.push(Event::Dig);
                if snap { self.cells[t] = El::Space } else { self.walk(i, t, k) }
            }
            // only a resting diamond can be picked up
            El::Diamond => {
                self.collect();
                if snap { self.cells[t] = El::Space } else { self.walk(i, t, k) }
            }
            El::OutboxOpen if !snap => {
                if self.heroes.iter().enumerate().any(|(j, h)| j != k && h.in_play()) {
                    // out, and the exit stays open for the other digger
                    self.cells[i] = El::Space;
                    let h = &mut self.heroes[k];
                    (h.pos, h.out) = (None, true);
                    self.events.push(Event::HeroOut);
                } else {
                    self.walk(i, t, k);
                    self.heroes[k].out = true;
                    self.phase = Phase::Won;
                    self.events.push(Event::Won);
                }
            }
            El::Glitch(false) => {
                self.events.push(Event::Dig);
                if snap { self.cells[t] = El::Space } else { self.walk(i, t, k) }
            }
            El::Key(rune) => {
                self.keys[rune as usize % 3] = self.keys[rune as usize % 3].saturating_add(1);
                self.events.push(Event::Key);
                if snap { self.cells[t] = El::Space } else { self.walk(i, t, k) }
            }
            El::Door(rune) if self.keys[rune as usize % 3] > 0 => {
                self.keys[rune as usize % 3] -= 1;
                self.events.push(Event::DoorOpened);
                if snap { self.cells[t] = El::Space } else { self.walk(i, t, k) }
            }
            // a lever pulls once a press, not every tick the key is held
            El::FlowLever if last_dir != Some(d) => {
                self.flow_reversed = !self.flow_reversed;
                self.events.push(Event::FlowTurned);
            }
            El::Lodestone if self.gravity != d => {
                self.gravity = d;
                self.events.push(Event::GravityTurned);
            }
            // a sleeping troll is pushed like any boulder; stones go across the fall
            stone @ (El::Boulder | El::TrollAsleep) if d != self.gravity && d != self.gravity.back() => {
                let beyond = self.step(t, d);
                // a push works one tick in four (disassembly: AND #$03)
                if self.get(beyond) == El::Space && self.rng.byte() & 3 == 0 {
                    let b = beyond.expect("space is in the grid");
                    self.put(b, stone);
                    self.events.push(Event::Push);
                    if snap { self.cells[t] = El::Space } else { self.walk(i, t, k) }
                }
            }
            _ => {}
        }
    }

    /// A frost wall grows into the space beside it; the new piece waits a tick.
    fn frost(&mut self, i: usize, g: Grow) {
        let ways: &[&[Dir]] = match g {
            Grow::Across => &[&[Dir::Left, Dir::Right]],
            Grow::Upright => &[&[Dir::Up, Dir::Down]],
            Grow::All => &[&[Dir::Left], &[Dir::Right], &[Dir::Up], &[Dir::Down]],
        };
        for choice in ways {
            // the first of the choice that is open
            if let Some(t) = choice.iter().filter_map(|&d| self.step(i, d)).find(|&t| self.cells[t] == El::Space) {
                self.put(t, El::Frost(g));
                self.events.push(Event::Frost);
            }
        }
    }

    /// Mire lets a resting boulder or gem above it through to the space below.
    fn mire(&mut self, i: usize) {
        if self.mire < 256 && (self.rng.byte() as u16) >= self.mire {
            return;
        }
        let g = self.gravity;
        let (Some(up), Some(down)) = (self.step(i, g.back()), self.step(i, g)) else { return };
        if self.cells[down] != El::Space {
            return;
        }
        let sunk = match self.cells[up] {
            El::Boulder => El::BoulderFalling,
            El::Diamond => El::DiamondFalling,
            _ => return,
        };
        self.cells[up] = El::Space;
        self.put(down, sunk);
        self.events.push(Event::Sank);
    }

    /// Ice flow carries what rests on it (stones, gems, a sleeping troll, the hero)
    /// a cell the way it runs, if that cell is empty. Only while things fall up or
    /// down: across a sideways fall the flow would push along it.
    fn flow(&mut self, i: usize, d: Dir) {
        let g = self.gravity;
        if g.horizontal() {
            return;
        }
        let d = if self.flow_reversed { d.back() } else { d };
        let Some(on) = self.step(i, g.back()) else { return };
        // anything that moved this tick (a stone landing, the hero stepping on) waits
        if self.scanned[on] || !matches!(self.cells[on], El::Boulder | El::Diamond | El::TrollAsleep | El::Player(_)) {
            return;
        }
        let Some(t) = self.step(on, d).filter(|&t| self.cells[t] == El::Space) else { return };
        let el = self.cells[on];
        self.cells[on] = El::Space;
        self.put(t, el);
        if let El::Player(k) = el {
            self.heroes[k as usize % 2].pos = Some(t);
        }
    }

    /// The typing cursor: a step right along its line, leaving a boulder or a space,
    /// or back to its home column when the line is full. Quiet once the exit opens.
    fn cursor(&mut self, i: usize, home: u8, wait: u8) {
        if self.exit_open() || self.phase == Phase::Hatching {
            return;
        }
        if wait > 0 {
            self.cells[i] = El::Cursor { home, wait: wait - 1 };
            return;
        }
        let typed = if self.rng.byte() < CURSOR_TYPES { El::Boulder } else { El::Space };
        let next = self.step(i, Dir::Right).filter(|&t| self.cells[t] == El::Space);
        let back = (i - i % self.w + home as usize).min(self.cells.len() - 1);
        let (to, wait) = match next {
            Some(t) => (t, CURSOR_STEP),
            None if back != i && self.cells[back] == El::Space => {
                self.events.push(Event::CarriageReturn);
                (back, CURSOR_RETURN)
            }
            None => return,
        };
        self.cells[i] = typed;
        if typed == El::Boulder {
            self.events.push(Event::Typed);
        }
        self.put(to, El::Cursor { home, wait });
    }

    /// The cave scrolls up a line, like terminal output: every row inside the steel
    /// moves up one, the top one is lost (the hero in it with it, in a blast), and a
    /// new line comes in at the bottom, dirt with the cave's fill in it. The steel
    /// frame, and an exit in it, stay where they are.
    fn scroll_up(&mut self) {
        let (w, h) = (self.w, self.h);
        if h < 4 {
            return;
        }
        let lost: Vec<usize> = (1..w - 1).filter(|&x| matches!(self.cells[w + x], El::Player(_))).collect();
        for y in 1..h - 2 {
            for x in 1..w - 1 {
                self.cells[y * w + x] = self.cells[(y + 1) * w + x];
            }
        }
        let y = h - 2;
        for x in 1..w - 1 {
            let r = self.rng.byte();
            let mut el = El::Dirt;
            for &(fill, chance) in &self.scroll_fill {
                if r < chance {
                    el = fill;
                }
            }
            self.cells[y * w + x] = el;
        }
        for h in &mut self.heroes {
            h.pos = h.pos.and_then(|p| (p >= 2 * w).then(|| p - w));
        }
        self.shouts.retain_mut(|(c, _)| {
            *c = c.wrapping_sub(w);
            *c >= w
        });
        for x in lost {
            self.explode(w + x, false, self.cells.len());
        }
        self.scrolled += 1;
        self.events.push(Event::Scrolled);
    }

    fn walk(&mut self, from: usize, to: usize, k: usize) {
        self.cells[from] = El::Space;
        self.put(to, El::Player(k as u8));
        let h = &mut self.heroes[k];
        h.pos = Some(to);
        h.moved = true;
    }

    fn collect(&mut self) {
        self.diamonds += 1;
        self.score += self.value;
        self.events.push(Event::Collect);
        if self.diamonds == self.quota {
            self.value = self.extra_value;
            self.flash = 6;
            self.events.push(Event::ExitOpened);
        }
    }

    /// A boulder or a diamond, resting or falling.
    fn object(&mut self, i: usize, obj: Obj, falling: bool) {
        let below = self.step(i, self.gravity);
        let under = self.get(below);
        if under == El::Space {
            let b = below.expect("space is in the grid");
            self.cells[i] = El::Space;
            self.put(b, obj.falling());
            if !falling && obj == Obj::Boulder {
                self.events.push(Event::BoulderStart);
            }
            return;
        }
        if falling {
            // a troll is no gem: it lands on a magic wall as on rock
            if under == El::Magic && obj != Obj::Troll {
                self.through_magic(i, obj);
                return;
            }
            self.events.push(if obj == Obj::Boulder { Event::BoulderLand } else { Event::DiamondLand });
        }
        // a falling stone kills a troll, asleep or awake: it's a plain boulder now
        if falling && matches!(under, El::TrollAsleep | El::Troll { .. }) {
            let b = below.expect("a troll is in the grid");
            self.put(b, El::Boulder);
            self.cells[i] = obj.resting();
            self.shouts.push((b, SHOUT_TICKS));
            self.events.push(Event::TrollCrushed);
            return;
        }
        if under.rounded() {
            if !self.roll(i, obj) {
                self.cells[i] = obj.resting();
            }
            return;
        }
        if !falling {
            return;
        }
        let b = below.expect("a crushable thing is in the grid");
        match under {
            // only the player not yet moved this tick (BD1 tests the unscanned code)
            El::Player(_) if !self.scanned[b] => self.explode(b, false, i),
            El::Firefly(_) => self.explode(b, false, i),
            El::Butterfly(_) => self.explode(b, true, i),
            _ => self.cells[i] = obj.resting(),
        }
    }

    /// Roll off something rounded: left first, needing the side and the cell below
    /// it both empty. Rolling turns the object falling.
    fn roll(&mut self, i: usize, obj: Obj) -> bool {
        let g = self.gravity;
        // falling down that is left, then right (BD1's order), turned with the fall
        for d in [g.right(), g.left()] {
            let Some(side) = self.step(i, d) else { continue };
            if self.cells[side] == El::Space && self.get(self.step(side, g)) == El::Space {
                self.cells[i] = El::Space;
                self.put(side, obj.falling());
                return true;
            }
        }
        false
    }

    /// A falling object hits a magic wall: the first hit wakes every magic wall; while
    /// active the object comes out two cells down, converted and still falling, if
    /// there is room; otherwise (or once expired) it is lost. The 1984 game also cut the
    /// rest of that tick's scan short here; we don't (BD2 fixed it too).
    fn through_magic(&mut self, i: usize, obj: Obj) {
        if self.magic == MagicState::Dormant {
            self.magic = MagicState::Active;
            self.magic_left = self.magic_secs;
            self.events.push(Event::MagicActivated);
        }
        self.cells[i] = El::Space;
        self.events.push(Event::MagicPass);
        if self.magic == MagicState::Active {
            let g = self.gravity;
            let out = self.step(i, g).and_then(|b| self.step(b, g));
            if let Some(o) = out.filter(|&o| self.cells[o] == El::Space) {
                self.put(o, obj.other().falling());
            }
        }
    }

    fn fly(&mut self, i: usize, d: Dir, butterfly: bool) {
        // touching the player (moved or not) or older amoeba blows the fly up
        for n in Dir::ALL {
            let Some(c) = self.step(i, n) else { continue };
            match self.cells[c] {
                El::Player(_) => return self.explode(i, butterfly, i),
                El::Amoeba if !self.scanned[c] => return self.explode(i, butterfly, i),
                _ => {}
            }
        }
        let make = |d| if butterfly { El::Butterfly(d) } else { El::Firefly(d) };
        // fireflies keep a wall on their left, butterflies on their right: the
        // preferred turn is free, the other costs a tick
        let (prefer, otherwise) = if butterfly { (d.right(), d.left()) } else { (d.left(), d.right()) };
        for go in [prefer, d] {
            if let Some(t) = self.step(i, go).filter(|&t| self.cells[t] == El::Space) {
                self.cells[i] = El::Space;
                self.put(t, make(go));
                return;
            }
        }
        self.cells[i] = make(otherwise);
    }

    /// Whether a sleeping troll wakes this tick: the player within `TROLL_SENSE`
    /// cells, or the thaw (the clock down to the cave's troll time). Never once the
    /// exit is open.
    fn troll_wakes(&self, i: usize) -> bool {
        if self.phase != Phase::Playing || self.exit_open() {
            return false;
        }
        self.time_left <= self.troll_wake_secs || self.player_within(i, TROLL_SENSE)
    }

    /// Whether a hero is within `n` steps (across and down) of cell `i`.
    pub fn player_within(&self, i: usize, n: usize) -> bool {
        self.heroes.iter().filter_map(|h| h.pos).any(|p| {
            let (px, py, x, y) = (p % self.w, p / self.w, i % self.w, i / self.w);
            px.abs_diff(x) + py.abs_diff(y) <= n
        })
    }

    fn troll(&mut self, i: usize, d: Dir, cool: u8, rest: bool) {
        // daylight through the open exit turns it back to stone
        if self.exit_open() {
            self.cells[i] = El::TrollAsleep;
            self.events.push(Event::TrollFroze);
            return;
        }
        // its touch kills, and the blast leaves rubble
        if Dir::ALL.iter().any(|&n| matches!(self.get(self.step(i, n)), El::Player(_))) {
            return self.explode_into(i, Leaves::Rubble, i);
        }
        let cool = cool.saturating_sub(1);
        if let Some((d_throw, at)) = (cool == 0).then(|| self.troll_aim(i)).flatten() {
            self.cells[i] = El::Troll { dir: d, cool: TROLL_COOL, rest };
            self.put(at, if d_throw == Dir::Down { El::BoulderFalling } else { El::Thrown(d_throw) });
            self.events.push(Event::TrollThrew);
            return;
        }
        if rest {
            self.cells[i] = El::Troll { dir: d, cool, rest: false };
            return;
        }
        // too heavy to climb: with nothing under it, it drops; on the ground it walks
        // on, and turns round at anything in its way (that costs its step)
        let fall = self.step(i, Dir::Down).filter(|&t| self.cells[t] == El::Space);
        let walk = if d.horizontal() { d } else { Dir::Left };
        let ahead = self.step(i, walk).filter(|&t| self.cells[t] == El::Space);
        match fall.or(ahead) {
            Some(t) => {
                self.cells[i] = El::Space;
                self.put(t, El::Troll { dir: walk, cool, rest: true });
            }
            None => self.cells[i] = El::Troll { dir: walk.left().left(), cool, rest: true },
        }
    }

    /// Where a troll throws, if the player is straight below it or level with it,
    /// with nothing but space between (up to `TROLL_REACH` cells): the direction and
    /// the cell the stone starts in.
    fn troll_aim(&self, i: usize) -> Option<(Dir, usize)> {
        for d in [Dir::Down, Dir::Left, Dir::Right] {
            let first = self.step(i, d)?;
            let mut c = first;
            for _ in 0..TROLL_REACH {
                match self.cells[c] {
                    El::Player(_) if c != first => return Some((d, first)),
                    El::Space => {}
                    _ => break,
                }
                match self.step(c, d) {
                    Some(n) => c = n,
                    None => break,
                }
            }
        }
        None
    }

    /// A thrown stone: on into space, into the player it hits, or down as a boulder.
    fn thrown(&mut self, i: usize, d: Dir) {
        let Some(t) = self.step(i, d) else {
            self.cells[i] = El::BoulderFalling;
            return;
        };
        match self.cells[t] {
            El::Space => {
                self.cells[i] = El::Space;
                self.put(t, El::Thrown(d));
            }
            El::Player(_) => {
                self.cells[i] = El::Space;
                self.explode(t, false, i);
            }
            _ => self.cells[i] = El::BoulderFalling,
        }
    }

    fn amoeba(&mut self, i: usize, a: &mut Amoeba) {
        if let Some(to) = a.to {
            self.cells[i] = to;
            return;
        }
        a.count += 1;
        if Dir::ALL.iter().any(|&n| matches!(self.get(self.step(i, n)), El::Space | El::Dirt)) {
            a.could_grow = true;
        }
        // grow if (rand AND mask) < 4: 4 in 128 slow, 4 in 16 fast; the low two bits
        // pick up, left, right or down
        let r = self.rng.byte();
        let mask = if self.amoeba_fast { 0x0F } else { 0x7F };
        if r & mask < 4 {
            let d = [Dir::Up, Dir::Left, Dir::Right, Dir::Down][(r & 3) as usize];
            if let Some(t) = self.step(i, d).filter(|&t| matches!(self.cells[t], El::Space | El::Dirt)) {
                self.put(t, El::Amoeba);
            }
        }
    }

    /// A 3x3 blast centred on `c`; everything but steel is overwritten. Cells the
    /// scan has not reached yet are marked scanned, so all nine stand at the same
    /// stage after this tick, as in the original. No chain reactions.
    fn explode(&mut self, c: usize, diamonds: bool, scan: usize) {
        self.explode_into(c, if diamonds { Leaves::Diamonds } else { Leaves::Space }, scan);
    }

    /// A blast that leaves space, diamonds or (a troll's) boulders.
    fn explode_into(&mut self, c: usize, leaves: Leaves, scan: usize) {
        let (diamonds, rubble) = (leaves == Leaves::Diamonds, leaves == Leaves::Rubble);
        let (cx, cy) = ((c % self.w) as i32, (c / self.w) as i32);
        for dy in -1..=1 {
            for dx in -1..=1 {
                let (x, y) = (cx + dx, cy + dy);
                if x < 0 || y < 0 || x as usize >= self.w || y as usize >= self.h {
                    continue;
                }
                let n = y as usize * self.w + x as usize;
                if self.cells[n] == El::Steel {
                    continue;
                }
                self.cells[n] = El::Blast { stage: 1, diamonds, rubble };
                if n > scan {
                    self.scanned[n] = true;
                }
            }
        }
        self.events.push(Event::Explosion);
    }

    /// Whether the player has been gone long enough for a press to end the cave.
    pub fn can_retry(&self) -> bool {
        self.phase == Phase::TimeUp || (self.phase == Phase::Dead && self.unseen >= GRACE_TICKS)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Leaves {
    Space,
    Diamonds,
    Rubble,
}

struct Amoeba {
    to: Option<El>,
    count: u32,
    could_grow: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Obj {
    Boulder,
    Diamond,
    Troll,
}

impl Obj {
    fn resting(self) -> El {
        match self {
            Obj::Boulder => El::Boulder,
            Obj::Diamond => El::Diamond,
            Obj::Troll => El::TrollAsleep,
        }
    }
    fn falling(self) -> El {
        match self {
            Obj::Boulder => El::BoulderFalling,
            Obj::Diamond => El::DiamondFalling,
            Obj::Troll => El::TrollFalling,
        }
    }
    fn other(self) -> Obj {
        match self {
            Obj::Boulder => Obj::Diamond,
            Obj::Diamond => Obj::Boulder,
            // trolls never reach a magic wall's far side (see `object`)
            Obj::Troll => Obj::Troll,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cave;

    const NONE: Cmd = Cmd { dir: None, snap: false };

    fn go(d: Dir) -> Cmd {
        Cmd { dir: Some(d), snap: false }
    }

    fn snap(d: Dir) -> Cmd {
        Cmd { dir: Some(d), snap: true }
    }

    /// A test cave from a grid, with no random fill. `P` is the player, already
    /// born and playing (the inbox is skipped); without a `P` the cave has none.
    fn world(grid: &str) -> World {
        world_seeded(grid, 7)
    }

    fn world_seeded(grid: &str, seed: u64) -> World {
        let grid: Vec<Vec<cave::Tile>> = grid
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .map(|l| l.chars().map(|c| cave::Tile::from_char(c).unwrap()).collect())
            .collect();
        let c = cave::Cave {
            name: "test".into(),
            about: String::new(),
            value: 10,
            extra_value: 20,
            quotas: [2; 5],
            times: [100; 5],
            seeds: [0; 5],
            fill: Vec::new(),
            magic_secs: 3,
            amoeba_secs: 1000,
            // no thaw unless a test sets one
            troll_secs: 0,
            mire: 256,
            scroll: 0,
            intermission: false,
            w: grid[0].len(),
            h: grid.len(),
            grid,
            author: String::new(),
            levels: Vec::new(),
        };
        let mut w = World::new(&c, 1, seed);
        if let Some(inbox) = w.cells.iter().position(|&e| e == El::Inbox) {
            w.cells[inbox] = El::Player(0);
            w.heroes[0].pos = Some(inbox);
            w.heroes[0].born = true;
            w.born = true;
        }
        w.phase = Phase::Playing;
        w
    }

    fn find(w: &World, el: El) -> Option<(usize, usize)> {
        w.cells.iter().position(|&e| e == el).map(|i| (i % w.w, i / w.w))
    }

    #[test]
    fn c64_generator_matches_a_hand_run() {
        // seed1 = 0, seed2 = 0 worked by hand through the published algorithm:
        // r = 0 + 0 = 0, c 0; r = 0 + 0 + 0x13 = 0x13, s2 = 0x13; s1 = 0 + 0 + 0 = 0,
        // then 0 + 0 + t2 (0) = 0. Second call: t1 0, t2 = 0x13 >> 1 = 9;
        // r = 0x13 + 0x80 = 0x93, c 0; r = 0x93 + 0x13 = 0xA6; s1 = 0 + 0 + 0 + 9 = 9
        let mut r = C64Rng::new(0);
        assert_eq!(r.next(), 0);
        assert_eq!(r.next(), 9);
    }

    #[test]
    fn a_boulder_falls_one_cell_per_tick() {
        let mut w = world("WWWWW\nW r W\nW   W\nW   W\nWWWWW");
        w.tick(NONE);
        assert_eq!(w.at(2, 2), El::BoulderFalling);
        w.tick(NONE);
        assert_eq!(w.at(2, 3), El::BoulderFalling);
        w.tick(NONE);
        assert_eq!(w.at(2, 3), El::Boulder, "lands on steel and rests");
    }

    #[test]
    fn frost_grows_a_cell_a_tick_one_side_at_a_time() {
        let mut w = world("WWWWWWW\nW  x  W\nWWWWWWW");
        w.tick(NONE);
        // left first, and the new piece waits for the next tick
        assert_eq!((w.at(2, 1), w.at(1, 1), w.at(4, 1)), (El::Frost(Grow::Across), El::Space, El::Space));
        assert!(w.events.contains(&Event::Frost));
        w.tick(NONE);
        assert_eq!(w.at(1, 1), El::Frost(Grow::Across));
        // left is full: now the right
        for _ in 0..3 {
            w.tick(NONE);
        }
        assert!((1..6).all(|x| w.at(x, 1) == El::Frost(Grow::Across)));
    }

    #[test]
    fn frost_growing_every_way_fills_its_room_and_stops_at_the_hero() {
        let mut w = world("WWWWW\nW   W\nW e W\nW  PW\nWWWWW");
        for _ in 0..6 {
            w.tick(NONE);
        }
        assert_eq!(w.at(3, 3), El::Player(0), "it grows only into space");
        assert_eq!(w.cells.iter().filter(|&&e| e == El::Frost(Grow::All)).count(), 8);
        assert!(!El::Frost(Grow::All).rounded(), "nothing rolls off it");
    }

    #[test]
    fn a_stone_sinks_through_mire_into_the_space_below() {
        let mut w = world("WWWWW\nW r W\nW s W\nW   W\nW   W\nWWWWW");
        w.tick(NONE);
        assert_eq!((w.at(2, 1), w.at(2, 3)), (El::Space, El::BoulderFalling));
        assert!(w.events.contains(&Event::Sank));
        // not when the way below is blocked, and only by chance when mire is thick
        let mut w = world("WWWWW\nW d W\nW s W\nW r W\nWWWWW");
        w.tick(NONE);
        assert_eq!(w.at(2, 1), El::Diamond);
        let mut w = world("WWWWW\nW r W\nW s W\nW   W\nW   W\nWWWWW");
        w.mire = 32;
        let mut ticks = 0;
        while w.at(2, 1) == El::Boulder {
            w.tick(NONE);
            ticks += 1;
        }
        assert!(ticks > 1, "thick mire held it a while");
    }

    #[test]
    fn a_rune_key_opens_its_own_door_and_no_other() {
        let mut w = world("WWWWWWW\nWP15  W\nWWWWWWW");
        // the wrong door is a wall
        w.tick(go(Dir::Right));
        assert!(w.keys[0] == 1 && w.events.contains(&Event::Key));
        w.tick(go(Dir::Right));
        assert_eq!(w.at(3, 1), El::Door(1), "key 1 does not open door 5");
        let mut w = world("WWWWWWW\nWP14  W\nWWWWWWW");
        w.tick(go(Dir::Right));
        w.tick(go(Dir::Right));
        assert_eq!(w.at(3, 1), El::Player(0));
        assert!(w.events.contains(&Event::DoorOpened));
        assert_eq!(w.keys[0], 0, "the door used the key up");
        // and without the key it stays shut
        let mut w = world("WWWWW\nWP4 W\nWWWWW");
        w.tick(go(Dir::Right));
        assert_eq!(w.at(2, 1), El::Door(0));
    }

    #[test]
    fn ice_flow_carries_stones_gems_and_the_hero() {
        let mut w = world("WWWWWWW\nW r d W\nW>>>>>W\nWWWWWWW");
        w.tick(NONE);
        assert_eq!((w.at(3, 1), w.at(5, 1)), (El::Boulder, El::Diamond));
        w.tick(NONE);
        assert_eq!(w.at(4, 1), El::Boulder);
        let mut w = world("WWWWWW\nW P  W\nW<<<<W\nWWWWWW");
        w.tick(NONE);
        assert_eq!(w.at(1, 1), El::Player(0), "the hero rides it too");
        assert_eq!(w.player(), Some(w.w + 1));
    }

    #[test]
    fn the_flow_lever_turns_every_flow_once_a_press() {
        let mut w = world("WWWWWWW\nW%P r W\nW>>>>>W\nWWWWWWW");
        w.tick(go(Dir::Left));
        assert!(w.flow_reversed);
        // held, it does not flip back every tick
        w.tick(go(Dir::Left));
        w.tick(go(Dir::Left));
        assert!(w.flow_reversed);
        let stone = find(&w, El::Boulder).unwrap();
        assert!(stone.0 < 4, "the stone went left: {stone:?}");
        w.tick(NONE);
        w.tick(go(Dir::Left));
        assert!(!w.flow_reversed);
    }

    #[test]
    fn the_lodestone_turns_the_fall_the_way_it_was_pushed() {
        let mut w = world("WWWWWWW\nW  r  W\nW  .  W\nW@P   W\nWWWWWWW");
        w.tick(go(Dir::Left));
        assert_eq!(w.gravity, Dir::Left);
        assert!(w.events.contains(&Event::GravityTurned));
        for _ in 0..4 {
            w.tick(NONE);
        }
        assert_eq!(w.at(1, 1), El::Boulder, "it fell left to the wall");
        // up: stones fall to the ceiling, and are pushed sideways no more but up and down
        let mut w = world("WWWWWW\nW    W\nW r  W\nW .@ W\nW  P W\nWWWWWW");
        w.tick(go(Dir::Up));
        assert_eq!(w.gravity, Dir::Up);
        for _ in 0..3 {
            w.tick(NONE);
        }
        assert_eq!(w.at(2, 1), El::Boulder);
    }

    #[test]
    fn under_a_sideways_fall_stones_roll_off_round_things_and_are_pushed_up_or_down() {
        let mut w = world("WWWWWW\nW    W\nWw rPW\nW    W\nWWWWWW");
        w.gravity = Dir::Left;
        w.tick(NONE);
        w.tick(NONE);
        // landed against the brick, then rolled off it (towards the fall's left: up)
        let stone = find(&w, El::Boulder).or_else(|| find(&w, El::BoulderFalling)).unwrap();
        assert_ne!(stone, (2, 2), "it rolled off the brick");
        let mut w = world("WWWWW\nW   W\nW r W\nW P W\nWWWWW");
        w.gravity = Dir::Left;
        w.cells[w.w * 2 + 2] = El::Boulder;
        // pushing up across a sideways fall works (in time)
        for _ in 0..40 {
            w.tick(go(Dir::Up));
        }
        assert_ne!(w.at(2, 2), El::Boulder);
    }

    #[test]
    fn a_glitch_tile_is_wall_then_dirt_and_dug_as_dirt_it_is_gone() {
        let mut w = world("WWWWW\nWP? W\nWWWWW");
        let mut states = Vec::new();
        for _ in 0..30 {
            w.tick(NONE);
            states.push(w.at(2, 1));
        }
        assert!(states.contains(&El::Glitch(true)) && states.contains(&El::Glitch(false)));
        // walk into it until it is dirt: then it is dug
        for _ in 0..30 {
            w.tick(go(Dir::Right));
        }
        assert_eq!(find(&w, El::Player(0)), Some((3, 1)));
        assert!(!w.cells.iter().any(|e| matches!(e, El::Glitch(_))));
    }

    #[test]
    fn the_cursor_types_boulders_and_goes_back_at_the_end_of_the_line() {
        let mut w = world("WWWWWWWWWWWW\nW_         W\nW          W\nW          W\nWWWWWWWWWWWW");
        let mut typed = 0;
        let mut returned = false;
        for _ in 0..200 {
            w.tick(NONE);
            typed += w.events.iter().filter(|&&e| e == Event::Typed).count();
            returned |= w.events.contains(&Event::CarriageReturn);
        }
        assert!(typed > 5 && returned, "typed {typed}, returned {returned}");
        // the boulders fell and piled below the line
        assert!(w.cells[w.w * 3..w.w * 4].iter().any(|&e| e == El::Boulder));
        // once the exit is open it stops
        w.diamonds = w.quota;
        let before = w.cells.clone();
        w.tick(NONE);
        let cursor = |c: &[El]| c.iter().position(|e| matches!(e, El::Cursor { .. }));
        assert_eq!(cursor(&w.cells), cursor(&before));
    }

    #[test]
    fn the_cave_scrolls_up_a_line_and_the_top_line_is_lost() {
        let mut w = world("WWWWW\nW d W\nW P W\nW r W\nWWXWW");
        w.scroll = 3;
        w.scroll_left = 3;
        for _ in 0..3 {
            w.tick(NONE);
        }
        assert!(w.events.contains(&Event::Scrolled));
        // the gem was lost off the top, the hero moved up with his line, the stone too,
        // and the frame (the exit in it) stayed
        assert_eq!(find(&w, El::Diamond), None);
        assert_eq!(find(&w, El::Player(0)), Some((2, 1)));
        assert_eq!(w.player(), Some(w.w + 2));
        assert_eq!(w.at(2, 4), El::Outbox);
        // the next line takes him off the top
        for _ in 0..3 {
            w.tick(NONE);
        }
        assert_eq!(w.player(), None);
        for _ in 0..3 {
            w.tick(NONE);
        }
        assert_eq!(w.phase, Phase::Dead);
    }

    #[test]
    fn a_falling_boulder_moves_once_per_scan_not_down_the_whole_column() {
        // the scanned mark stops it being met again further down the same scan
        let mut w = world("WWW\nWrW\nW W\nW W\nW W\nWWW");
        w.tick(NONE);
        assert_eq!(w.at(1, 2), El::BoulderFalling);
        assert_eq!(w.at(1, 3), El::Space);
    }

    #[test]
    fn dirt_holds_a_boulder_up() {
        let mut w = world("WWWWW\nW r W\nW . W\nWWWWW");
        for _ in 0..5 {
            w.tick(NONE);
        }
        assert_eq!(w.at(2, 1), El::Boulder);
    }

    #[test]
    fn rolling_off_rounded_things_tries_left_first() {
        let mut w = world("WWWWWWW\nW  r  W\nW  w  W\nW     W\nWWWWWWW");
        w.tick(NONE);
        assert_eq!(w.at(2, 1), El::BoulderFalling, "rolled left");
        // blocked on the left: rolls right
        let mut w = world("WWWWWWW\nW  r  W\nW .w  W\nW     W\nWWWWWWW");
        w.tick(NONE);
        assert_eq!(w.at(4, 1), El::BoulderFalling, "rolled right");
        // both sides blocked below: stays
        let mut w = world("WWWWWWW\nW  r  W\nW .w. W\nW     W\nWWWWWWW");
        w.tick(NONE);
        assert_eq!(w.at(3, 1), El::Boulder);
    }

    #[test]
    fn nothing_rolls_off_steel_or_dirt() {
        let mut w = world("WWWWWWW\nW  r  W\nW  W  W\nW     W\nWWWWWWW");
        w.tick(NONE);
        assert_eq!(w.at(3, 1), El::Boulder);
    }

    #[test]
    fn a_falling_boulder_kills_the_player_a_resting_one_does_not() {
        let mut w = world("WWWWW\nW r W\nW P W\nW   W\nWWWWW");
        for _ in 0..30 {
            w.tick(NONE);
        }
        assert_eq!(w.phase, Phase::Playing, "a boulder resting on the player's head is harmless");
        let mut w = world("WWWWW\nW r W\nW   W\nW P W\nWWWWW");
        w.tick(NONE);
        w.tick(NONE);
        assert!(matches!(w.at(2, 3), El::Blast { diamonds: false, .. }));
        w.tick(NONE);
        assert_eq!(w.phase, Phase::Dead);
    }

    #[test]
    fn blasts_last_four_ticks_and_spare_steel() {
        let mut w = world("WWWWWWW\nW  r  W\nW     W\nW  f  W\nWWWWWWW");
        // a firefly boxed in under a boulder that is about to fall
        w.set(3, 3, El::Firefly(Dir::Left));
        w.set(2, 3, El::Brick);
        w.set(4, 3, El::Brick);
        w.tick(NONE); // boulder starts falling into row 2
        w.tick(NONE); // lands on the firefly: blast
        assert!(matches!(w.at(3, 3), El::Blast { .. }));
        assert_eq!(w.at(3, 4), El::Steel, "steel survives");
        assert!(matches!(w.at(2, 3), El::Blast { .. }), "brick does not");
        let mut n = 0;
        while matches!(w.at(3, 3), El::Blast { .. }) {
            w.tick(NONE);
            n += 1;
        }
        assert_eq!(n, 3, "solid on the tick it went off and three more (stage 1d..1f)");
        assert_eq!(w.at(3, 3), El::Space);
    }

    #[test]
    fn a_butterfly_crushed_leaves_diamonds() {
        let mut w = world("WWWWWWW\nW  r  W\nW     W\nWw b wW\nWwwwwwW\nWWWWWWW");
        w.set(3, 3, El::Butterfly(Dir::Down));
        w.set(2, 3, El::Brick);
        w.set(4, 3, El::Brick);
        w.tick(NONE);
        w.tick(NONE);
        for _ in 0..4 {
            w.tick(NONE);
        }
        let diamonds = w.cells.iter().filter(|&&e| matches!(e, El::Diamond | El::DiamondFalling)).count();
        assert_eq!(diamonds, 9);
    }

    #[test]
    fn the_player_digs_and_collects_only_resting_diamonds() {
        let mut w = world("WWWWWW\nWP.d W\nWWWWWW");
        w.tick(go(Dir::Right));
        assert_eq!(find(&w, El::Player(0)), Some((2, 1)));
        w.tick(go(Dir::Right));
        assert_eq!(w.diamonds, 1);
        assert_eq!(w.score, 10);
        // a falling diamond is a wall to the player
        let mut w = world("WWWWW\nWPd W\nW   W\nWWWWW");
        w.set(2, 1, El::DiamondFalling);
        w.tick(go(Dir::Right));
        assert_eq!(w.diamonds, 0);
    }

    #[test]
    fn snapping_takes_without_moving() {
        let mut w = world("WWWWWW\nWP.d W\nWWWWWW");
        w.tick(snap(Dir::Right));
        assert_eq!(find(&w, El::Player(0)), Some((1, 1)));
        assert_eq!(w.at(2, 1), El::Space);
        w.tick(go(Dir::Right));
        w.tick(snap(Dir::Right));
        assert_eq!(find(&w, El::Player(0)), Some((2, 1)));
        assert_eq!(w.diamonds, 1);
    }

    #[test]
    fn the_quota_opens_the_exit_and_raises_the_value() {
        let mut w = world("WWWWWWW\nWPddd X\nWWWWWWW");
        w.tick(go(Dir::Right));
        w.tick(go(Dir::Right));
        assert!(w.events.contains(&Event::ExitOpened));
        assert!(w.flash > 0);
        w.tick(go(Dir::Right));
        assert_eq!(w.score, 10 + 10 + 20, "the third diamond is worth the extra value");
        assert_eq!(w.at(6, 1), El::OutboxOpen, "the exit opened when the scan reached it");
        w.tick(go(Dir::Right));
        w.tick(go(Dir::Right));
        assert_eq!(w.phase, Phase::Won);
    }

    #[test]
    fn pushes_work_one_try_in_four() {
        let mut ok = 0;
        let tries = 4000;
        for seed in 0..tries {
            let mut w = world_seeded("WWWWWW\nWPr  W\nWWWWWW", seed);
            w.tick(go(Dir::Right));
            if w.at(3, 1) == El::Boulder {
                ok += 1;
                assert_eq!(find(&w, El::Player(0)), Some((2, 1)));
            }
        }
        let rate = ok as f64 / tries as f64;
        assert!((0.22..0.28).contains(&rate), "push rate {rate}");
    }

    #[test]
    fn a_pushed_boulder_does_not_fall_in_the_same_tick() {
        // a hole beyond: the boulder lands over it scanned, and falls next tick
        let mut seed = 0;
        loop {
            let mut w = world_seeded("WWWWWW\nWPr  W\nWWW WW\nWWWWWW", seed);
            w.tick(go(Dir::Right));
            if w.at(3, 1) == El::Boulder {
                w.tick(NONE);
                assert_eq!(w.at(3, 2), El::BoulderFalling);
                break;
            }
            seed += 1;
        }
    }

    #[test]
    fn snap_push_moves_the_boulder_but_not_the_player() {
        let mut seed = 0;
        loop {
            let mut w = world_seeded("WWWWWW\nWPr  W\nWWWWWW", seed);
            w.tick(snap(Dir::Right));
            if w.at(3, 1) == El::Boulder {
                assert_eq!(find(&w, El::Player(0)), Some((1, 1)));
                assert_eq!(w.at(2, 1), El::Space);
                break;
            }
            seed += 1;
        }
    }

    #[test]
    fn boulders_cannot_be_pushed_up_or_down() {
        for seed in 0..50 {
            let mut w = world_seeded("WWW\nW W\nWrW\nWPW\nWWW", seed);
            w.tick(go(Dir::Up));
            assert_eq!(w.at(1, 2), El::Boulder);
        }
    }

    #[test]
    fn a_firefly_turns_left_for_free_and_right_at_a_cost() {
        // facing left in a corridor, wall below: goes ahead
        let mut w = world("WWWWWW\nW   fW\nWWWWWW");
        w.tick(NONE);
        assert_eq!(w.at(3, 1), El::Firefly(Dir::Left));
        // facing left with an opening below (its left): turns and moves in one tick
        let mut w = world("WWWWW\nW  fW\nWWW W\nWWWWW");
        w.tick(NONE);
        assert_eq!(w.at(3, 2), El::Firefly(Dir::Down));
        // dead end: turns right on the spot, moving nothing
        let mut w = world("WWWW\nWWfW\nWWWW\nWWWW");
        w.tick(NONE);
        assert_eq!(w.at(2, 1), El::Firefly(Dir::Up));
    }

    #[test]
    fn a_butterfly_is_the_mirror_image() {
        // facing down, its right is west: an opening there is taken at once
        let mut w = world("WWWWW\nW bWW\nWWWWW");
        w.set(2, 1, El::Butterfly(Dir::Down));
        w.tick(NONE);
        assert_eq!(w.at(1, 1), El::Butterfly(Dir::Left));
    }

    #[test]
    fn a_firefly_circles_its_ring_forever() {
        let mut w = world("WWWWWWW\nW     W\nW www W\nW     W\nWWWWWWW");
        w.set(1, 1, El::Firefly(Dir::Left));
        let mut seen = std::collections::HashSet::new();
        for _ in 0..60 {
            w.tick(NONE);
            seen.insert(w.cells.iter().position(|e| matches!(e, El::Firefly(_))).unwrap());
        }
        assert_eq!(seen.len(), 12, "visits every corridor cell");
    }

    #[test]
    fn touching_the_player_blows_the_fly_up_and_kills() {
        let mut w = world("WWWWWW\nWP f W\nWWWWWW");
        w.set(3, 1, El::Firefly(Dir::Left));
        w.tick(NONE); // fly moves next to the player
        w.tick(NONE); // touches: explodes
        assert!(w.events.contains(&Event::Explosion));
        w.tick(NONE);
        assert_eq!(w.phase, Phase::Dead);
    }

    #[test]
    fn diagonal_contact_is_safe() {
        let mut w = world("WWWWW\nWPWWW\nWWfWW\nWWWWW");
        w.set(2, 2, El::Firefly(Dir::Left));
        for _ in 0..10 {
            w.tick(NONE);
        }
        assert_eq!(w.phase, Phase::Playing);
    }

    #[test]
    fn enclosed_amoeba_turns_to_diamonds() {
        let mut w = world("WWWWW\nWwwwW\nWwawW\nWwwwW\nWWWWW");
        w.tick(NONE); // counted: enclosed
        w.tick(NONE); // converted
        assert_eq!(w.at(2, 2), El::Diamond);
        assert!(w.events.contains(&Event::AmoebaToDiamonds));
    }

    #[test]
    fn amoeba_grows_and_turns_to_boulders_at_the_threshold() {
        let mut w = world("WWWWWWWWWW\nWa       W\nW        W\nW        W\nWWWWWWWWWW");
        w.amoeba_fast = true;
        // 50 cells: the threshold scales to 11 (200 of 880 in a full cave)
        assert_eq!(w.amoeba_threshold, 11);
        let mut boulders = false;
        for _ in 0..500 {
            w.tick(NONE);
            if w.events.contains(&Event::AmoebaToBoulders) {
                boulders = true;
                break;
            }
        }
        assert!(boulders);
        assert!(!w.cells.contains(&El::Amoeba));
    }

    #[test]
    fn a_falling_boulder_does_not_kill_amoeba() {
        let mut w = world("WWWWW\nW r W\nW   W\nWwawW\nWwwwW\nWWWWW");
        w.tick(NONE);
        w.tick(NONE);
        assert!(!w.events.contains(&Event::Explosion));
    }

    #[test]
    fn magic_wall_turns_boulders_to_diamonds_until_it_expires() {
        let mut w = world("WWWWW\nW r W\nW   W\nWwmwW\nW   W\nW   W\nWWWWW");
        w.tick(NONE); // falls to row 2
        w.tick(NONE); // hits the wall: comes out two down as a falling diamond
        assert_eq!(w.magic, MagicState::Active);
        assert_eq!(w.at(2, 4), El::DiamondFalling);
        assert_eq!(w.at(2, 2), El::Space);
        // after three seconds it's spent, and things just vanish into it
        while w.magic == MagicState::Active {
            w.tick(NONE);
        }
        w.set(2, 2, El::BoulderFalling);
        w.tick(NONE);
        assert_eq!(w.at(2, 2), El::Space);
        assert_eq!(w.cells.iter().filter(|&&e| e == El::Boulder || e == El::BoulderFalling).count(), 0);
    }

    #[test]
    fn a_resting_boulder_on_magic_wall_does_nothing() {
        let mut w = world("WWWWW\nW r W\nWwmwW\nW   W\nWWWWW");
        for _ in 0..5 {
            w.tick(NONE);
        }
        assert_eq!(w.magic, MagicState::Dormant);
        assert_eq!(w.at(2, 1), El::Boulder);
    }

    #[test]
    fn scan_order_decides_races() {
        // the boulder, earlier in the scan, falls into the cell before the player
        // below-right of it can walk there
        let mut w = world("WWWWW\nW r W\nW  PW\nW...W\nWWWWW");
        w.tick(go(Dir::Left));
        assert_eq!(w.at(2, 2), El::BoulderFalling);
        assert_eq!(find(&w, El::Player(0)), Some((3, 2)));
        // left alone, this boulder rolls off the brick into the gap at (2,2) ...
        let race = "WWWWW\nW   W\nWP rW\nWW wW\nWWWWW";
        let mut w = world(race);
        w.tick(NONE);
        assert_eq!(w.at(2, 2), El::BoulderFalling);
        // ... but the player, earlier in the scan, gets there first
        let mut w = world(race);
        w.tick(go(Dir::Right));
        assert_eq!(find(&w, El::Player(0)), Some((2, 2)));
        assert_eq!(w.at(3, 2), El::Boulder);
    }

    #[test]
    fn the_inbox_hatches_after_four_seconds_then_three_stages() {
        let c = cave::parse("name: t\nvalue: 1 2\nquota: 1 1 1 1 1\ntime: 9 9 9 9 9\nseed: 0 0 0 0 0\ngrid:\nWWWWW\nWP dX\nWWWWW\n").unwrap();
        let mut w = World::new(&c, 1, 1);
        let mut t = 0;
        while w.phase == Phase::Hatching {
            w.tick(NONE);
            t += 1;
        }
        assert_eq!(t, (HATCH_SECS * SECOND_MS).div_ceil(TICK_MS[0]) as i32);
        assert_eq!(w.player(), None);
        for n in 1..=3 {
            w.tick(NONE);
            assert_eq!(w.at(1, 1), El::Hatching(n));
        }
        w.tick(NONE);
        assert_eq!(w.at(1, 1), El::Player(0));
        assert!(w.events.contains(&Event::Born));
    }

    #[test]
    fn the_clock_runs_out() {
        let mut w = world("WWWWW\nWP  W\nWWWWW");
        w.time_left = 2;
        let mut pings = 0;
        while w.phase == Phase::Playing {
            w.tick(NONE);
            pings += w.events.iter().filter(|&&e| e == Event::TimePing).count();
        }
        assert_eq!(w.phase, Phase::TimeUp);
        assert_eq!(pings, 1);
        assert!(w.can_retry());
    }

    #[test]
    fn a_death_needs_sixteen_ticks_before_a_retry() {
        let mut w = world("WWWWW\nW r W\nW   W\nW P W\nWWWWW");
        while w.phase != Phase::Dead {
            w.tick(NONE);
        }
        let mut n = 0;
        while !w.can_retry() {
            w.tick(NONE);
            n += 1;
        }
        assert_eq!(n, GRACE_TICKS - 1);
    }

    #[test]
    fn same_seed_same_game() {
        let c = cave::load(0);
        let run = |seed| {
            let mut w = World::new(&c, 3, seed);
            for t in 0..400u32 {
                let d = [Dir::Right, Dir::Down, Dir::Left, Dir::Down][(t / 7 % 4) as usize];
                w.tick(go(d));
            }
            w.cells.clone()
        };
        assert_eq!(run(42), run(42));
    }

    #[test]
    fn the_random_fill_only_lands_on_plain_dirt() {
        let c = cave::load(0);
        for level in 1..=5 {
            let w = World::new(&c, level, 0);
            for y in 0..c.h {
                for x in 0..c.w {
                    if c.grid[y][x] != cave::Tile::Dirt {
                        assert_eq!(w.at(x, y), c.grid[y][x].element(), "level {level} at {x},{y}");
                    }
                }
            }
        }
    }

    /// Diamonds a cave can give at a level, roughly: loose ones, nine per
    /// butterfly, a boulder for every one above a magic wall, and the cells of each
    /// amoeba pocket small enough to be enclosed.
    fn diamonds_available(w: &World) -> u32 {
        let mut n = 0;
        let mut magic_cols = vec![false; w.w];
        for (i, &e) in w.cells.iter().enumerate() {
            match e {
                El::Diamond => n += 1,
                El::Butterfly(_) => n += 9,
                El::Magic => magic_cols[i % w.w] = true,
                _ => {}
            }
        }
        if w.magic_secs > 0 {
            for (i, &e) in w.cells.iter().enumerate() {
                let (x, y) = (i % w.w, i / w.w);
                if e == El::Boulder && magic_cols[x] && (y + 1..w.h).any(|yy| w.at(x, yy) == El::Magic) {
                    n += 1;
                }
            }
        }
        let mut seen = vec![false; w.cells.len()];
        for start in 0..w.cells.len() {
            if w.cells[start] != El::Amoeba || seen[start] {
                continue;
            }
            let mut stack = vec![start];
            let mut size = 0;
            seen[start] = true;
            while let Some(i) = stack.pop() {
                size += 1;
                for d in Dir::ALL {
                    if let Some(j) = w.step(i, d).filter(|&j| !seen[j] && matches!(w.cells[j], El::Space | El::Dirt | El::Amoeba)) {
                        seen[j] = true;
                        stack.push(j);
                    }
                }
            }
            if size < w.amoeba_threshold {
                n += size;
            }
        }
        n
    }

    /// Whether the exit can be reached from the inbox at all: anything but steel,
    /// brick and magic wall counts as passable (boulders move, flies die).
    fn exit_reachable(w: &World) -> bool {
        let start = w.cells.iter().position(|&e| e == El::Inbox).unwrap();
        let mut seen = vec![false; w.cells.len()];
        let mut stack = vec![start];
        seen[start] = true;
        while let Some(i) = stack.pop() {
            if w.cells[i] == El::Outbox {
                return true;
            }
            for d in Dir::ALL {
                if let Some(j) = w.step(i, d).filter(|&j| !seen[j] && !matches!(w.cells[j], El::Steel | El::Brick | El::Magic)) {
                    seen[j] = true;
                    stack.push(j);
                }
            }
        }
        false
    }

    #[test]
    fn every_cave_is_playable_at_every_level() {
        let mut problems = Vec::new();
        for i in 0..cave::FILES.len() {
            let c = cave::load(i);
            let mut line = format!("{:2} {:12}", i + 1, c.name);
            for level in 1..=5 {
                let w = World::new(&c, level, 0);
                let have = diamonds_available(&w);
                let need = w.quota;
                line += &format!(" L{level} {need:>2}/{have:<3}");
                // slack: a quarter more than the quota, so one lost butterfly or a
                // crushed diamond doesn't end the cave (a scrolling cave brings its
                // gems in line by line; the route bot proves those)
                if c.scroll == 0 && have * 4 < need * 5 {
                    problems.push(format!("{} level {level}: {have} diamonds for a quota of {need}", c.name));
                }
                if !exit_reachable(&w) {
                    problems.push(format!("{} level {level}: the exit is walled off", c.name));
                }
                let inbox = w.cells.iter().position(|&e| e == El::Inbox).unwrap();
                let (ix, iy) = ((inbox % w.w) as i32, (inbox / w.w) as i32);
                for (j, &e) in w.cells.iter().enumerate() {
                    let (x, y) = ((j % w.w) as i32, (j / w.w) as i32);
                    if matches!(e, El::Firefly(_) | El::Butterfly(_)) && (x - ix).abs() + (y - iy).abs() <= 4 {
                        problems.push(format!("{} level {level}: a fly starts next to the inbox", c.name));
                    }
                    // the first dig must not wake one
                    if e == El::TrollAsleep && (x - ix).abs() + (y - iy).abs() <= 4 {
                        problems.push(format!("{} level {level}: a troll sleeps next to the inbox", c.name));
                    }
                }
            }
            println!("{line}");
        }
        assert!(problems.is_empty(), "\n{}", problems.join("\n"));
    }

    fn awake(cool: u8, rest: bool) -> El {
        El::Troll { dir: Dir::Left, cool, rest }
    }

    fn is_troll(e: El) -> bool {
        matches!(e, El::Troll { .. })
    }

    #[test]
    fn a_sleeping_troll_falls_and_lands_like_a_boulder() {
        let mut w = world("WWWWW\nW t W\nW   W\nW   W\nWWWWW");
        w.tick(NONE);
        assert_eq!(w.at(2, 2), El::TrollFalling);
        w.tick(NONE);
        assert_eq!(w.at(2, 3), El::TrollFalling);
        w.tick(NONE);
        assert_eq!(w.at(2, 3), El::TrollAsleep, "rests on the floor");
    }

    #[test]
    fn a_boulder_rolls_off_a_sleeping_troll() {
        let mut w = world("WWWWW\nW r W\nW t W\nWWWWW");
        w.tick(NONE);
        assert_eq!(w.at(2, 1), El::Space);
        assert_eq!(w.at(1, 1), El::BoulderFalling);
        assert_eq!(w.at(2, 2), El::TrollAsleep);
    }

    #[test]
    fn the_thaw_wakes_the_trolls() {
        let mut w = world("WWWWW\nW t W\nWWWWW");
        w.tick(NONE);
        assert_eq!(w.at(2, 1), El::TrollAsleep, "no thaw yet");
        w.troll_wake_secs = w.time_left;
        w.tick(NONE);
        assert!(is_troll(w.at(2, 1)));
    }

    #[test]
    fn an_awake_troll_walks_every_other_tick() {
        let mut w = world("WWWWWWWWW\nW       W\nWWWWWWWWW");
        w.set(6, 1, awake(200, false));
        for _ in 0..4 {
            w.tick(NONE);
        }
        assert!(is_troll(w.at(4, 1)), "two cells in four ticks: {:?}", w.cells);
    }

    #[test]
    fn an_awake_troll_cannot_climb_but_drops_off_a_ledge() {
        // a slot with space above: it stays on its floor
        let mut w = world("WWWWW\nW:::W\nW: :W\nW: :W\nWWWWW");
        w.set(2, 3, awake(200, false));
        for _ in 0..8 {
            w.tick(NONE);
        }
        assert!(is_troll(w.at(2, 3)), "it never climbs");
        // off the end of a ledge it falls
        let mut w = world("WWWWWW\nW    W\nWw   W\nW    W\nWWWWWW");
        w.set(1, 1, awake(200, false));
        w.dir_right_for_test(1, 1);
        for _ in 0..10 {
            w.tick(NONE);
        }
        assert!(w.cells.iter().enumerate().any(|(i, &e)| is_troll(e) && i / w.w == 3), "it reached the floor");
    }

    #[test]
    fn a_troll_throws_down_at_the_player_below() {
        let mut w = world("WWWWW\nW   W\nW   W\nW   W\nW P W\nWWWWW");
        w.set(2, 1, awake(1, true));
        w.tick(NONE);
        assert!(w.events.contains(&Event::TrollThrew));
        assert_eq!(w.at(2, 2), El::BoulderFalling);
        for _ in 0..20 {
            w.tick(NONE);
        }
        assert_eq!(w.phase, Phase::Dead);
    }

    #[test]
    fn a_troll_throws_sideways_and_the_stone_kills() {
        let mut w = world("WWWWWWWW\nW     PW\nWWWWWWWW");
        w.set(1, 1, awake(1, true));
        w.tick(NONE);
        assert_eq!(w.at(2, 1), El::Thrown(Dir::Right));
        for _ in 0..30 {
            w.tick(NONE);
        }
        assert_eq!(w.phase, Phase::Dead);
    }

    #[test]
    fn a_thrown_stone_drops_as_a_boulder_against_a_wall() {
        let mut w = world("WWWWWWWW\nW     PW\nWWWWWWWW");
        w.set(1, 1, awake(1, true));
        w.tick(NONE);
        w.set(4, 1, El::Brick);
        for _ in 0..4 {
            w.tick(NONE);
        }
        assert!(matches!(w.at(3, 1), El::Boulder | El::BoulderFalling), "{:?}", w.at(3, 1));
        assert_eq!(w.phase, Phase::Playing);
    }

    #[test]
    fn a_trolls_touch_kills_and_leaves_rubble() {
        let mut w = world("WWWWWW\nW P  W\nWWWWWW");
        w.set(3, 1, awake(200, true));
        w.tick(NONE);
        assert!(w.cells.iter().any(|e| matches!(e, El::Blast { rubble: true, .. })));
        for _ in 0..20 {
            w.tick(NONE);
        }
        assert_eq!(w.phase, Phase::Dead);
    }

    #[test]
    fn daylight_from_the_open_exit_turns_trolls_back_to_stone() {
        let mut w = world("WWWWWWW\nW     W\nWWWWWWW");
        w.set(3, 1, awake(200, false));
        w.diamonds = w.quota;
        w.tick(NONE);
        assert!(w.events.contains(&Event::TrollFroze));
        assert!(find(&w, El::TrollAsleep).is_some());
        // and the thaw no longer wakes them
        w.troll_wake_secs = 1000;
        w.tick(NONE);
        assert!(!w.cells.iter().any(|&e| is_troll(e)));
    }

    #[test]
    fn a_troll_lands_on_a_magic_wall_as_on_rock() {
        let mut w = world("WWWWW\nW t W\nW   W\nW m W\nW   W\nWWWWW");
        for _ in 0..6 {
            w.tick(NONE);
        }
        assert_eq!(w.at(2, 2), El::TrollAsleep);
        assert_eq!(w.magic, MagicState::Dormant);
        assert_eq!(w.at(2, 4), El::Space);
    }




    #[test]
    fn coming_close_wakes_a_sleeping_troll() {
        let mut w = world("WWWWWWWW\nWP   t W\nWWWWWWWW");
        w.tick(NONE);
        assert_eq!(w.at(5, 1), El::TrollAsleep, "four away: asleep");
        w.tick(go(Dir::Right));
        w.tick(NONE);
        assert_eq!(w.at(5, 1), El::TrollAsleep, "three away: still asleep");
        w.tick(go(Dir::Right));
        w.tick(NONE);
        assert!(is_troll(w.at(5, 1)), "two away: awake");
    }

    #[test]
    fn a_falling_stone_kills_a_troll_and_leaves_a_boulder() {
        for troll in [El::TrollAsleep, awake(200, true)] {
            let mut w = world("WWWWW\nW r W\nW   W\nWW WW\nWWWWW");
            w.set(2, 3, troll);
            let mut crushed = false;
            for _ in 0..6 {
                w.tick(NONE);
                crushed |= w.events.contains(&Event::TrollCrushed);
                if crushed {
                    assert_eq!(w.shouts.len(), 1, "OOF!");
                }
            }
            assert!(crushed, "{troll:?}");
            assert_eq!(w.at(2, 3), El::Boulder);
            assert!(!w.cells.iter().any(|e| matches!(e, El::Blast { .. })), "no blast");
        }
    }

    #[test]
    fn the_caves_perch_crushes_a_caged_troll_from_safety() {
        // brick ledge, troll, space, dirt, stone; dirt cages its sides
        let mut w = world("WWWWWWW\nW  :  W\nW  r  W\nW P:  W\nW : : W\nW :t: W\nW  w  W\nWWWWWWW");
        w.tick(snap(Dir::Right));
        for _ in 0..6 {
            w.tick(NONE);
        }
        assert_eq!(w.at(3, 5), El::Boulder, "the troll is a plain boulder now");
        assert_eq!(w.phase, Phase::Playing, "and the digger lives");
    }


    // ---------------------------------------------------------------- two diggers

    /// A cave for two, played from the start: the inbox hatches both.
    fn coop(grid: &str, quota: u32, time: u32) -> World {
        let text = format!("name: t\nvalue: 10 20\nquota: {q} {q} {q} {q} {q}\ntime: {t} {t} {t} {t} {t}\nseed: 1 2 3 4 5\ngrid:\n{grid}\n", q = quota, t = time);
        let c = cave::parse(&text).unwrap();
        let mut w = World::new(&c, 1, 3);
        w.set_heroes(2);
        for _ in 0..400 {
            if w.heroes.iter().all(|h| h.born) {
                break;
            }
            w.tick_all(&[NONE, NONE]);
        }
        w
    }

    #[test]
    fn two_diggers_hatch_side_by_side_and_dig_on_their_own() {
        let mut w = coop("WWWWWWWW\nW::P:::W\nW::::::W\nW:::::XW\nWWWWWWWW", 1, 99);
        assert_eq!(find(&w, El::Player(0)), Some((3, 1)));
        assert_eq!(find(&w, El::Player(1)), Some((4, 1)), "the second steps out to the right");
        w.tick_all(&[go(Dir::Left), go(Dir::Down)]);
        assert_eq!(find(&w, El::Player(0)), Some((2, 1)));
        assert_eq!(find(&w, El::Player(1)), Some((4, 2)));
        assert_eq!(w.heroes[1].pos, Some(2 * w.w + 4));
        // the view keeps both in sight: the cell between them
        assert_eq!(w.focus(), Some(w.w + 3));
    }

    #[test]
    fn with_no_room_beside_the_inbox_the_second_comes_out_of_it() {
        let mut w = coop("WWWWW\nWwPwW\nWwdwW\nWwXwW\nWWWWW", 1, 99);
        assert!(w.heroes[1].born == false, "nowhere to stand yet");
        w.tick_all(&[go(Dir::Down), NONE]);
        w.tick_all(&[NONE, NONE]);
        assert_eq!(find(&w, El::Player(1)), Some((2, 1)), "out of the inbox once the first has left it");
        assert_eq!(w.phase, Phase::Playing);
    }

    #[test]
    fn the_gems_are_shared_and_the_exit_waits_for_both() {
        let mut w = coop("WWWWWWW\nWd:P:dW\nW:::::W\nWWWXWWW\nWWWWWWW", 2, 99);
        // each takes a gem: the shared quota of two opens the exit
        w.tick_all(&[go(Dir::Left), go(Dir::Right)]);
        w.tick_all(&[go(Dir::Left), go(Dir::Right)]);
        assert_eq!(w.diamonds, 2);
        assert!(w.exit_open());
        w.tick_all(&[NONE, NONE]);
        // the first goes down to the exit and out; the cave goes on
        for c in [go(Dir::Down), go(Dir::Right), go(Dir::Right)] {
            w.tick_all(&[c, NONE]);
        }
        w.tick_all(&[go(Dir::Down), NONE]);
        assert!(w.heroes[0].out, "{:?}", w.heroes[0]);
        assert_eq!(w.phase, Phase::Playing, "the other is still in");
        assert!(w.events.contains(&Event::HeroOut));
        assert_eq!(w.at(3, 3), El::OutboxOpen, "the exit stays open for the second");
        for c in [go(Dir::Down), go(Dir::Left), go(Dir::Left), go(Dir::Down)] {
            w.tick_all(&[NONE, c]);
        }
        assert_eq!(w.phase, Phase::Won);
        assert_eq!(w.lost(), 0);
    }

    #[test]
    fn one_lost_the_other_digs_on_and_can_still_win() {
        let mut w = coop("WWWWWWWW\nW  P:::W\nW  ::::W\nW  ::::W\nWWWXWWWW", 0, 99);
        // the first walks off to the left, then a firefly turns up by the second
        w.tick_all(&[go(Dir::Left), NONE]);
        w.tick_all(&[go(Dir::Left), NONE]);
        let i = w.heroes[1].pos.unwrap();
        w.cells[i + w.w] = El::Firefly(Dir::Left);
        w.tick_all(&[NONE, NONE]);
        for _ in 0..8 {
            w.tick_all(&[NONE, NONE]);
        }
        assert!(w.heroes[1].lost);
        assert_eq!(w.phase, Phase::Playing, "the first digs on");
        for c in [go(Dir::Down), go(Dir::Down), go(Dir::Right), go(Dir::Right), go(Dir::Down)] {
            w.tick_all(&[c, NONE]);
        }
        assert_eq!(w.phase, Phase::Won, "{:?}", w.heroes);
        assert_eq!(w.lost(), 1);
    }

    #[test]
    fn both_lost_is_a_lost_cave() {
        let mut w = coop("WWWWWWW\nW  P  W\nW     W\nW     W\nWWWXWWW", 5, 99);
        let (a, b) = (w.heroes[0].pos.unwrap(), w.heroes[1].pos.unwrap());
        w.cells[a + w.w] = El::Firefly(Dir::Left);
        w.cells[b + w.w + 1] = El::Firefly(Dir::Left);
        for _ in 0..10 {
            w.tick_all(&[NONE, NONE]);
        }
        assert_eq!(w.phase, Phase::Dead);
        assert_eq!(w.lost(), 2);
    }

    #[test]
    fn the_clock_running_out_with_one_out_still_wins() {
        let mut w = coop("WWWWWWW\nW  P  W\nWwww  W\nW   X W\nWWWWWWW", 0, 3);
        w.tick_all(&[NONE, NONE]);
        for c in [go(Dir::Down), go(Dir::Down)] {
            w.tick_all(&[NONE, c]);
        }
        assert!(w.heroes[1].out, "{:?}", w.heroes);
        while w.phase == Phase::Playing {
            w.tick_all(&[NONE, NONE]);
        }
        assert_eq!(w.phase, Phase::Won);
        assert_eq!(w.lost(), 1, "the one left behind");
    }

    #[test]
    fn one_digger_plays_as_before() {
        let mut w = world("WWWWW\nWP dW\nWWWWW");
        w.tick_all(&[go(Dir::Right), go(Dir::Left)]);
        assert_eq!(w.heroes.len(), 1);
        assert_eq!(find(&w, El::Player(0)), Some((2, 1)));
    }

    /// Two copies of a busy cave fed the same commands stay the same, tick for
    /// tick: what a race's copy of the rival's cave relies on.
    #[test]
    fn the_same_commands_make_the_same_cave() {
        for i in [0, 12, 27, 38, 41] {
            let c = cave::load(i);
            let (mut a, mut b) = (World::new(&c, 3, 99), World::new(&c, 3, 99));
            let mut r = Rng::new(5);
            for _ in 0..1500 {
                let d = [None, Some(Dir::Up), Some(Dir::Down), Some(Dir::Left), Some(Dir::Right)][(r.next() % 5) as usize];
                let cmd = Cmd { dir: d, snap: r.next() % 9 == 0 };
                a.tick(cmd);
                b.tick(cmd);
                assert_eq!(a.digest(), b.digest(), "cave {i} at tick {}", a.ticks);
            }
            let mut c2 = World::new(&c, 3, 99);
            c2.tick(Cmd { dir: Some(Dir::Up), snap: false });
            let mut c3 = World::new(&c, 3, 98);
            c3.tick(Cmd { dir: Some(Dir::Up), snap: false });
            assert_ne!(c2.digest(), c3.digest(), "another seed is another cave");
        }
    }
}
