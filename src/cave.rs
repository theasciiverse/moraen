//! Caves: our own, one text file each in `caves/`, compiled in.
//!
//! Header lines, then `grid:` and the cave, every row the same length and walled in
//! steel all round (an exit may sit in the wall):
//!
//! ```text
//! name: First Thaw
//! about: one line for the cave card
//! value: 10 15             a diamond's worth, then past the quota
//! quota: 12 13 14 15 16    diamonds needed, difficulty levels 1 to 5
//! time: 150 140 130 120 110
//! seed: 3 41 97 150 222    the random fill's seed per level, 0 to 255
//! fill: boulder 50, diamond 8   up to four (element, chance in 256) pairs
//! magic: 20                magic wall seconds (optional)
//! amoeba: 40               seconds of slow amoeba growth (optional)
//! intermission: yes        optional; intermissions run faster
//! trolls: 30               optional; seconds left when the thaw wakes the trolls
//! mire: 64                 optional; chance in 256 a tick that mire lets a stone through
//! scroll: 12               optional; the cave scrolls up a line every this many ticks,
//!                          new lines dirt with the fill in it
//! grid:
//! ```
//!
//! Grid characters:
//!
//! - `W` steel (only explosions can't break it), `w` brick, `m` magic wall
//! - `.` dirt that takes the random fill, `:` dirt that never does, space is space
//! - `r` boulder, `d` diamond
//! - `f` firefly (starts facing left), `b` butterfly (starts facing down), `a` amoeba
//! - `t` a stone troll, asleep: a boulder until it wakes
//! - `x` frost wall growing left or right, `v` up or down, `e` every way (the later
//!   games' expanding walls); `s` mire (their slime)
//! - `1` `2` `3` rune keys, `4` `5` `6` the doors they open (`1` opens one `4`)
//! - `<` `>` ice flow running left or right, `%` the flow lever that turns them all
//! - `@` the lodestone: walk into it and things fall the way you pushed
//! - `?` a glitch tile, wall and dirt by turns; `_` the typing cursor
//! - `P` the inbox, where the player arrives; `X` the exit

use crate::engine::{Dir, El, Grow};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tile {
    Space,
    Dirt,
    Earth,
    Brick,
    Steel,
    Magic,
    Boulder,
    Diamond,
    /// A firefly or butterfly and the way it starts facing (our caves start
    /// fireflies facing left and butterflies down; imported caves say).
    Firefly(Dir),
    Butterfly(Dir),
    Amoeba,
    Troll,
    Inbox,
    Exit,
    /// A frost wall (the expanding wall) and which ways it grows.
    Frost(Grow),
    /// Mire (slime): stones and gems sink through it.
    Mire,
    /// A rune key (0 to 2) and the door it opens.
    Key(u8),
    Door(u8),
    /// Ice flow running left or right, and the lever that turns them.
    Flow(Dir),
    FlowLever,
    Lodestone,
    Glitch,
    Cursor,
}

impl Tile {
    pub fn from_char(c: char) -> Option<Tile> {
        Some(match c {
            ' ' => Tile::Space,
            '.' => Tile::Dirt,
            ':' => Tile::Earth,
            'w' => Tile::Brick,
            'W' => Tile::Steel,
            'm' => Tile::Magic,
            'r' => Tile::Boulder,
            'd' => Tile::Diamond,
            'f' => Tile::Firefly(Dir::Left),
            'b' => Tile::Butterfly(Dir::Down),
            'a' => Tile::Amoeba,
            't' => Tile::Troll,
            'P' => Tile::Inbox,
            'X' => Tile::Exit,
            'x' => Tile::Frost(Grow::Across),
            'v' => Tile::Frost(Grow::Upright),
            'e' => Tile::Frost(Grow::All),
            's' => Tile::Mire,
            '1' => Tile::Key(0),
            '2' => Tile::Key(1),
            '3' => Tile::Key(2),
            '4' => Tile::Door(0),
            '5' => Tile::Door(1),
            '6' => Tile::Door(2),
            '<' => Tile::Flow(Dir::Left),
            '>' => Tile::Flow(Dir::Right),
            '%' => Tile::FlowLever,
            '@' => Tile::Lodestone,
            '?' => Tile::Glitch,
            '_' => Tile::Cursor,
            _ => return None,
        })
    }

    fn from_name(s: &str) -> Option<Tile> {
        Some(match s {
            "space" => Tile::Space,
            "dirt" => Tile::Earth,
            "brick" => Tile::Brick,
            "steel" => Tile::Steel,
            "magic" => Tile::Magic,
            "boulder" => Tile::Boulder,
            "diamond" => Tile::Diamond,
            "firefly" => Tile::Firefly(Dir::Left),
            "butterfly" => Tile::Butterfly(Dir::Down),
            "amoeba" => Tile::Amoeba,
            "troll" => Tile::Troll,
            "glitch" => Tile::Glitch,
            "mire" => Tile::Mire,
            _ => return None,
        })
    }

    /// The grid character, as `from_char` reads it (a fly's facing is not kept).
    pub fn to_char(self) -> char {
        match self {
            Tile::Space => ' ',
            Tile::Dirt => '.',
            Tile::Earth => ':',
            Tile::Brick => 'w',
            Tile::Steel => 'W',
            Tile::Magic => 'm',
            Tile::Boulder => 'r',
            Tile::Diamond => 'd',
            Tile::Firefly(_) => 'f',
            Tile::Butterfly(_) => 'b',
            Tile::Amoeba => 'a',
            Tile::Troll => 't',
            Tile::Inbox => 'P',
            Tile::Exit => 'X',
            Tile::Frost(Grow::Across) => 'x',
            Tile::Frost(Grow::Upright) => 'v',
            Tile::Frost(Grow::All) => 'e',
            Tile::Mire => 's',
            Tile::Key(k) => (b'1' + k.min(2)) as char,
            Tile::Door(k) => (b'4' + k.min(2)) as char,
            Tile::Flow(Dir::Right) => '>',
            Tile::Flow(_) => '<',
            Tile::FlowLever => '%',
            Tile::Lodestone => '@',
            Tile::Glitch => '?',
            Tile::Cursor => '_',
        }
    }

    /// The fill's name for an element, as `from_name` reads it.
    pub fn name(self) -> &'static str {
        match self {
            Tile::Space => "space",
            Tile::Dirt | Tile::Earth => "dirt",
            Tile::Brick => "brick",
            Tile::Steel => "steel",
            Tile::Magic => "magic",
            Tile::Boulder => "boulder",
            Tile::Diamond => "diamond",
            Tile::Firefly(_) => "firefly",
            Tile::Butterfly(_) => "butterfly",
            Tile::Amoeba => "amoeba",
            Tile::Troll => "troll",
            Tile::Inbox => "inbox",
            Tile::Exit => "exit",
            Tile::Frost(_) => "frost",
            Tile::Mire => "mire",
            Tile::Key(_) => "key",
            Tile::Door(_) => "door",
            Tile::Flow(_) => "flow",
            Tile::FlowLever => "lever",
            Tile::Lodestone => "lodestone",
            Tile::Glitch => "glitch",
            Tile::Cursor => "cursor",
        }
    }

    pub fn element(self) -> El {
        match self {
            Tile::Space => El::Space,
            Tile::Dirt | Tile::Earth => El::Dirt,
            Tile::Brick => El::Brick,
            Tile::Steel => El::Steel,
            Tile::Magic => El::Magic,
            Tile::Boulder => El::Boulder,
            Tile::Diamond => El::Diamond,
            Tile::Firefly(d) => El::Firefly(d),
            Tile::Butterfly(d) => El::Butterfly(d),
            Tile::Amoeba => El::Amoeba,
            Tile::Troll => El::TrollAsleep,
            Tile::Inbox => El::Inbox,
            Tile::Exit => El::Outbox,
            Tile::Frost(g) => El::Frost(g),
            Tile::Mire => El::Mire,
            Tile::Key(k) => El::Key(k),
            Tile::Door(k) => El::Door(k),
            Tile::Flow(d) => El::Flow(d),
            Tile::FlowLever => El::FlowLever,
            Tile::Lodestone => El::Lodestone,
            Tile::Glitch => El::Glitch(true),
            // the world gives it its home column
            Tile::Cursor => El::Cursor { home: 0, wait: 0 },
        }
    }
}

#[derive(Clone, Debug)]
pub struct Cave {
    pub name: String,
    pub about: String,
    pub value: u32,
    pub extra_value: u32,
    pub quotas: [u32; 5],
    pub times: [u32; 5],
    pub seeds: [u8; 5],
    pub fill: Vec<(Tile, u8)>,
    pub magic_secs: u32,
    pub amoeba_secs: u32,
    pub troll_secs: u32,
    /// The chance in 256 that mire lets a stone through each tick (256: always).
    pub mire: u16,
    /// Ticks between the cave scrolling up a line; 0, it stays still.
    pub scroll: u32,
    pub intermission: bool,
    pub w: usize,
    pub h: usize,
    pub grid: Vec<Vec<Tile>>,
    /// Who made it, for imported caves and the player's own.
    pub author: String,
    /// An imported cave drawn out once per difficulty level, its random fill
    /// already in (empty for our own caves, which take the fill as they start).
    pub levels: Vec<Vec<Vec<Tile>>>,
}

/// The campaign, in play order: four caves, then an intermission, again and again.
/// The Moraine (the first 25; its last group brings the stone trolls), the Fens
/// (mire, frost, rune keys and doors, ice flow), then the Rune Engine (scrolling
/// caves, glitch tiles, the typing cursor, the lodestone).
pub const FILES: [&str; 45] = [
    include_str!("../caves/01-first-thaw.txt"),
    include_str!("../caves/02-erratic.txt"),
    include_str!("../caves/03-drumlin.txt"),
    include_str!("../caves/04-kettle.txt"),
    include_str!("../caves/05-rime.txt"),
    include_str!("../caves/06-esker.txt"),
    include_str!("../caves/07-kame.txt"),
    include_str!("../caves/08-rock-flour.txt"),
    include_str!("../caves/09-outwash.txt"),
    include_str!("../caves/10-hoarfrost.txt"),
    include_str!("../caves/11-varve.txt"),
    include_str!("../caves/12-crevasse.txt"),
    include_str!("../caves/13-nunatak.txt"),
    include_str!("../caves/14-calving.txt"),
    include_str!("../caves/15-frost-heave.txt"),
    include_str!("../caves/16-cirque.txt"),
    include_str!("../caves/17-serac.txt"),
    include_str!("../caves/18-striae.txt"),
    include_str!("../caves/19-moraine.txt"),
    include_str!("../caves/20-firn.txt"),
    include_str!("../caves/21-talus.txt"),
    include_str!("../caves/22-arete.txt"),
    include_str!("../caves/23-tarn.txt"),
    include_str!("../caves/24-bergschrund.txt"),
    include_str!("../caves/25-ablation.txt"),
    include_str!("../caves/26-fen.txt"),
    include_str!("../caves/27-pingo.txt"),
    include_str!("../caves/28-rune-hall.txt"),
    include_str!("../caves/29-ice-flow.txt"),
    include_str!("../caves/30-sump.txt"),
    include_str!("../caves/31-palsa.txt"),
    include_str!("../caves/32-undercroft.txt"),
    include_str!("../caves/33-flark.txt"),
    include_str!("../caves/34-old-halls.txt"),
    include_str!("../caves/35-meltwater.txt"),
    include_str!("../caves/36-scrollback.txt"),
    include_str!("../caves/37-bit-rot.txt"),
    include_str!("../caves/38-carriage-return.txt"),
    include_str!("../caves/39-polarity.txt"),
    include_str!("../caves/40-bell.txt"),
    include_str!("../caves/41-tail.txt"),
    include_str!("../caves/42-teletype.txt"),
    include_str!("../caves/43-core-dump.txt"),
    include_str!("../caves/44-end-of-file.txt"),
    include_str!("../caves/45-null.txt"),
];

/// Where a new game may start: the first cave after each intermission.
pub const STARTS: [usize; 9] = [0, 5, 10, 15, 20, 25, 30, 35, 40];

/// The worlds, by the place of their first cave: the moraine the ice left, the
/// fens and the clan's old halls beneath them, and under the halls the clan's rune
/// engine, still typing its output into the rock.
pub const WORLDS: [(&str, usize); 3] = [("The Moraine", 0), ("The Fens", 25), ("The Rune Engine", 35)];

/// The world a cave of the campaign is in.
pub fn world_of(i: usize) -> &'static str {
    WORLDS.iter().rev().find(|w| w.1 <= i % FILES.len()).map_or("", |w| w.0)
}

/// "CAVE 7" or "INTERMISSION 2": caves and intermissions are counted apart.
pub fn label(i: usize) -> String {
    let i = i % FILES.len();
    let inter = (0..=i).filter(|&j| load(j).intermission).count();
    if load(i).intermission { format!("INTERMISSION {inter}") } else { format!("CAVE {}", i + 1 - inter) }
}

pub fn load(i: usize) -> Cave {
    parse(FILES[i % FILES.len()]).unwrap_or_else(|e| panic!("cave {}: {e}", i + 1))
}

fn five<T: std::str::FromStr>(key: &str, v: &str) -> Result<[T; 5], String> {
    let parts: Vec<T> = v.split_whitespace().map(|p| p.parse().map_err(|_| format!("{key}: bad number {p:?}"))).collect::<Result<_, _>>()?;
    parts.try_into().map_err(|_| format!("{key}: needs five values, one per difficulty level"))
}

pub fn parse(text: &str) -> Result<Cave, String> {
    let mut cave = Cave {
        name: String::new(),
        about: String::new(),
        value: 0,
        extra_value: 0,
        quotas: [0; 5],
        times: [0; 5],
        seeds: [0; 5],
        fill: Vec::new(),
        magic_secs: 0,
        amoeba_secs: 0,
        troll_secs: crate::engine::TROLL_SECS,
        mire: 256,
        scroll: 0,
        intermission: false,
        w: 0,
        h: 0,
        grid: Vec::new(),
        author: String::new(),
        levels: Vec::new(),
    };
    let mut lines = text.lines();
    let mut seen = Vec::new();
    for line in lines.by_ref() {
        let line = line.trim_end();
        if line.trim().is_empty() || line.starts_with('#') {
            continue;
        }
        if line == "grid:" {
            break;
        }
        let (key, v) = line.split_once(':').ok_or_else(|| format!("expected `key: value`, got {line:?}"))?;
        let v = v.trim();
        let num = |v: &str| v.parse::<u32>().map_err(|_| format!("{key}: bad number {v:?}"));
        match key {
            "name" => cave.name = v.to_string(),
            "about" => cave.about = v.to_string(),
            "value" => {
                let [a, b]: [u32; 2] = v
                    .split_whitespace()
                    .map(num)
                    .collect::<Result<Vec<_>, _>>()?
                    .try_into()
                    .map_err(|_| "value: needs two numbers, normal and extra".to_string())?;
                (cave.value, cave.extra_value) = (a, b);
            }
            "quota" => cave.quotas = five(key, v)?,
            "time" => cave.times = five(key, v)?,
            "seed" => cave.seeds = five(key, v)?,
            "fill" => {
                for pair in v.split(',') {
                    let mut it = pair.split_whitespace();
                    let (Some(name), Some(chance), None) = (it.next(), it.next(), it.next()) else {
                        return Err(format!("fill: expected `element chance`, got {pair:?}"));
                    };
                    let tile = Tile::from_name(name).ok_or_else(|| format!("fill: unknown element {name:?}"))?;
                    let chance = chance.parse::<u8>().map_err(|_| format!("fill: chance {chance:?} is not 0 to 255"))?;
                    cave.fill.push((tile, chance));
                }
                if cave.fill.len() > 4 {
                    return Err("fill: at most four pairs".into());
                }
            }
            "magic" => cave.magic_secs = num(v)?,
            "amoeba" => cave.amoeba_secs = num(v)?,
            "trolls" => cave.troll_secs = num(v)?,
            "mire" => cave.mire = num(v)?.min(256) as u16,
            "scroll" => cave.scroll = num(v)?,
            "intermission" => cave.intermission = v == "yes",
            "author" => cave.author = v.to_string(),
            _ => return Err(format!("unknown key {key:?}")),
        }
        seen.push(key.to_string());
    }
    for key in ["name", "value", "quota", "time", "seed"] {
        if !seen.iter().any(|k| k == key) {
            return Err(format!("missing `{key}:`"));
        }
    }
    for (y, line) in lines.enumerate() {
        if line.is_empty() {
            continue;
        }
        let row = line
            .chars()
            .enumerate()
            .map(|(x, c)| Tile::from_char(c).ok_or_else(|| format!("grid row {y}, column {x}: unknown {c:?}")))
            .collect::<Result<Vec<_>, _>>()?;
        cave.grid.push(row);
    }
    cave.h = cave.grid.len();
    cave.w = cave.grid.first().map_or(0, Vec::len);
    if cave.w < 3 || cave.h < 3 {
        return Err("grid: too small".into());
    }
    if let Some(y) = cave.grid.iter().position(|r| r.len() != cave.w) {
        return Err(format!("grid row {y} is {} wide, not {}", cave.grid[y].len(), cave.w));
    }
    let mut inboxes = 0;
    let mut exits = 0;
    for (y, row) in cave.grid.iter().enumerate() {
        for (x, &t) in row.iter().enumerate() {
            let border = x == 0 || y == 0 || x + 1 == cave.w || y + 1 == cave.h;
            if border && !matches!(t, Tile::Steel | Tile::Exit) {
                return Err(format!("grid: the border at {x},{y} must be steel (or the exit)"));
            }
            inboxes += (t == Tile::Inbox) as u32;
            exits += (t == Tile::Exit) as u32;
        }
    }
    if inboxes != 1 {
        return Err(format!("grid: needs exactly one inbox `P`, found {inboxes}"));
    }
    if exits == 0 {
        return Err("grid: needs an exit `X`".into());
    }
    Ok(cave)
}

/// The cave in our own text format, as `parse` reads it.
pub fn to_text(c: &Cave) -> String {
    let five = |v: &[u32; 5]| v.iter().map(u32::to_string).collect::<Vec<_>>().join(" ");
    let mut out = format!("name: {}\n", c.name);
    if !c.about.is_empty() {
        out += &format!("about: {}\n", c.about);
    }
    if !c.author.is_empty() {
        out += &format!("author: {}\n", c.author);
    }
    out += &format!("value: {} {}\n", c.value, c.extra_value);
    out += &format!("quota: {}\n", five(&c.quotas));
    out += &format!("time: {}\n", five(&c.times));
    out += &format!("seed: {}\n", c.seeds.iter().map(u8::to_string).collect::<Vec<_>>().join(" "));
    if !c.fill.is_empty() {
        out += &format!("fill: {}\n", c.fill.iter().map(|(t, n)| format!("{} {n}", t.name())).collect::<Vec<_>>().join(", "));
    }
    if c.magic_secs > 0 {
        out += &format!("magic: {}\n", c.magic_secs);
    }
    if c.amoeba_secs > 0 {
        out += &format!("amoeba: {}\n", c.amoeba_secs);
    }
    if c.troll_secs != crate::engine::TROLL_SECS {
        out += &format!("trolls: {}\n", c.troll_secs);
    }
    if c.mire != 256 {
        out += &format!("mire: {}\n", c.mire);
    }
    if c.scroll > 0 {
        out += &format!("scroll: {}\n", c.scroll);
    }
    if c.intermission {
        out += "intermission: yes\n";
    }
    out += "grid:\n";
    for row in &c.grid {
        out.extend(row.iter().map(|t| t.to_char()));
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_cave_parses() {
        for (i, f) in FILES.iter().enumerate() {
            let c = parse(f).unwrap_or_else(|e| panic!("cave {}: {e}", i + 1));
            assert!(!c.name.is_empty());
            assert!(c.quotas.iter().all(|&q| q > 0), "{}: a quota of zero", c.name);
            assert!(c.times.iter().all(|&t| t > 0), "{}: no time", c.name);
        }
    }

    #[test]
    fn the_world_runs_four_caves_then_an_intermission() {
        for i in 0..FILES.len() {
            assert_eq!(load(i).intermission, i % 5 == 4, "{}", load(i).name);
        }
        assert_eq!(label(0), "CAVE 1");
        assert_eq!(label(4), "INTERMISSION 1");
        assert_eq!(label(5), "CAVE 5");
        assert_eq!(label(19), "INTERMISSION 4");
        for &s in &STARTS {
            assert!(!load(s).intermission);
        }
        assert_eq!((world_of(0), world_of(24), world_of(25), world_of(44)), ("The Moraine", "The Moraine", "The Fens", "The Rune Engine"));
        // every world opens a start
        assert!(WORLDS.iter().all(|w| STARTS.contains(&w.1)));
    }

    #[test]
    fn every_cave_survives_being_written_and_read_back() {
        for f in FILES {
            let c = parse(f).unwrap();
            let back = parse(&to_text(&c)).unwrap();
            assert_eq!(back.grid, c.grid, "{}", c.name);
            assert_eq!((back.quotas, back.times, back.seeds, back.value, back.extra_value), (c.quotas, c.times, c.seeds, c.value, c.extra_value));
            assert_eq!((back.magic_secs, back.amoeba_secs, back.troll_secs, back.intermission), (c.magic_secs, c.amoeba_secs, c.troll_secs, c.intermission));
            assert_eq!((back.mire, back.scroll), (c.mire, c.scroll), "{}", c.name);
            assert_eq!(back.fill, c.fill, "{}", c.name);
        }
    }

    #[test]
    fn rejects_broken_caves() {
        let head = "name: t\nvalue: 1 2\nquota: 1 1 1 1 1\ntime: 9 9 9 9 9\nseed: 1 2 3 4 5\ngrid:\n";
        assert!(parse(&format!("{head}WWWW\nWP.W\nWWWW\n")).unwrap_err().contains("exit"));
        assert!(parse(&format!("{head}WWWW\nwPXW\nWWWW\n")).unwrap_err().contains("border"));
        assert!(parse(&format!("{head}WWWW\nWPXW\nWWW\n")).unwrap_err().contains("wide"));
        assert!(parse(&format!("{head}WWWWW\nWP.XW\nWWWWW\n")).is_ok());
    }
}
