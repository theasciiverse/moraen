//! Other people's caves: plays the cave files a player already has, without
//! shipping any. Three kinds are read:
//!
//! - **BDCFF**, the Boulder Dash Common File Format (Broadribb, Stridmann; a
//!   text file of `[cave]` sections with `[map]` grids or `[objects]` drawing
//!   instructions), and **GDash's `.bd` files**, which are BDCFF with GDash's
//!   extensions. Both are read by `bdcff`.
//! - **Rocks'n'Diamonds level sets**: a folder with a `levelinfo.conf` and one
//!   `NNN.level` file a level, in either of R'n'D's two native formats (the
//!   chunked `RND1` files and the older `ROCKSNDIAMONDS_LEVEL_FILE_VERSION`
//!   ones), or a set holding a `.bd` file (R'n'D's own BD sets). Read by `rnd`.
//!
//! Every cave becomes one of ours (`Cave`), drawn out once per difficulty
//! level with its random fill (the 1984 game's C64 generator, as GDash draws
//! it), so the engine plays it like any other. Our engine is the 1984 one:
//! a cave that needs an element it does not have (slime, expanding walls,
//! R'n'D's keys and robots, ...) is listed but skipped, with the reason.
//! Imported caves are never written anywhere; they are read where they lie.

use crate::cave::{Cave, Tile};
use crate::engine::{C64Rng, Dir, Grow};
use std::path::{Path, PathBuf};

/// A set of caves read from one file or folder.
#[derive(Clone, Debug)]
pub struct Set {
    pub name: String,
    pub author: String,
    /// Where it was read from, for the log and the browser.
    pub source: PathBuf,
    pub caves: Vec<Cave>,
    /// Caves that could not be played, with the reason.
    pub skipped: Vec<(String, String)>,
}

/// An element while a cave is drawn: one of ours, or one we lack (by name).
#[derive(Clone, PartialEq, Eq, Debug)]
enum E {
    T(Tile),
    X(String),
}

/// A BDCFF element name, as GDash writes them (and the older converters'
/// aliases). `None` for a name nobody uses.
fn bd_element(name: &str) -> Option<E> {
    let n = name.trim();
    let t = |t: Tile| Some(E::T(t));
    let up = n.to_ascii_uppercase();
    // the flies carry their facing in a lowercase last letter
    let fly = |base: &str| -> Option<Dir> {
        let rest = n.get(base.len()..)?;
        if !n[..base.len()].eq_ignore_ascii_case(base) {
            return None;
        }
        match rest {
            "l" | "L" => Some(Dir::Left),
            "u" | "U" => Some(Dir::Up),
            "r" | "R" => Some(Dir::Right),
            "d" | "D" => Some(Dir::Down),
            "" => Some(if base == "FIREFLY" { Dir::Left } else { Dir::Down }),
            _ => None,
        }
    };
    if let Some(d) = fly("FIREFLY") {
        return t(Tile::Firefly(d));
    }
    if let Some(d) = fly("BUTTERFLY") {
        return t(Tile::Butterfly(d));
    }
    match up.as_str() {
        "SPACE" | "EXPLOSION0" | "EXPLOSION1" | "EXPLOSION2" | "EXPLOSION3" | "EXPLOSION4" | "EXPLOSION5" | "EXPLOSION1S" | "EXPLOSION2S" | "EXPLOSION3S" | "EXPLOSION4S" | "EXPLOSION5S" => t(Tile::Space),
        "DIRT" | "DIRT2" => t(Tile::Earth),
        "WALL" | "WALLNONSLOPED" => t(Tile::Brick),
        "STEELWALL" => t(Tile::Steel),
        "MAGICWALL" => t(Tile::Magic),
        "BOULDER" | "BOULDERF" | "FALLING_BOULDER" => t(Tile::Boulder),
        "DIAMOND" | "DIAMONDF" | "FALLING_DIAMOND" => t(Tile::Diamond),
        "AMOEBA" => t(Tile::Amoeba),
        "HEXPANDINGWALL" | "HEXPANDING_WALL" => t(Tile::Frost(Grow::Across)),
        "VEXPANDINGWALL" => t(Tile::Frost(Grow::Upright)),
        "EXPANDINGWALL" => t(Tile::Frost(Grow::All)),
        "SLIME" => t(Tile::Mire),
        "KEY1" => t(Tile::Key(0)),
        "KEY2" => t(Tile::Key(1)),
        "KEY3" => t(Tile::Key(2)),
        "DOOR1" => t(Tile::Door(0)),
        "DOOR2" => t(Tile::Door(1)),
        "DOOR3" => t(Tile::Door(2)),
        // belts that run from the start; a power switch has no match here
        "CONVEYORLEFT" => t(Tile::Flow(Dir::Left)),
        "CONVEYORRIGHT" => t(Tile::Flow(Dir::Right)),
        "CONVEYORDIRECTIONSWITCH" => t(Tile::FlowLever),
        "INBOX" => t(Tile::Inbox),
        // a hidden exit shows itself only when it opens; ours is always seen
        "OUTBOX" | "HIDDENOUTBOX" | "PRE_OUTBOX" | "PREOUTBOX" => t(Tile::Exit),
        _ if !up.is_empty() && up.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') => Some(E::X(up)),
        _ => None,
    }
}

/// GDash's map characters (and the BDCFF ones it keeps).
fn bd_char(c: char) -> Option<E> {
    Some(match c {
        ' ' => E::T(Tile::Space),
        '.' => E::T(Tile::Earth),
        'w' => E::T(Tile::Brick),
        'W' => E::T(Tile::Steel),
        'M' => E::T(Tile::Magic),
        'r' | 'R' => E::T(Tile::Boulder),
        'd' | 'D' => E::T(Tile::Diamond),
        'a' => E::T(Tile::Amoeba),
        'P' => E::T(Tile::Inbox),
        'X' | 'H' => E::T(Tile::Exit),
        'Q' => E::T(Tile::Firefly(Dir::Left)),
        'o' => E::T(Tile::Firefly(Dir::Up)),
        'O' => E::T(Tile::Firefly(Dir::Right)),
        'q' => E::T(Tile::Firefly(Dir::Down)),
        'C' => E::T(Tile::Butterfly(Dir::Left)),
        'b' => E::T(Tile::Butterfly(Dir::Up)),
        'B' => E::T(Tile::Butterfly(Dir::Right)),
        'c' => E::T(Tile::Butterfly(Dir::Down)),
        'E' => E::X("STEELWALLDESTRUCTABLE".into()),
        'x' => E::T(Tile::Frost(Grow::Across)),
        'v' => E::T(Tile::Frost(Grow::Upright)),
        'e' => E::T(Tile::Frost(Grow::All)),
        's' => E::T(Tile::Mire),
        'G' => E::X("GRAVESTONE".into()),
        'F' => E::X("DUMMY".into()),
        'g' => E::X("GHOST".into()),
        _ => return None,
    })
}

/// A cave being drawn, before it becomes one of ours.
struct Draft {
    name: String,
    about: String,
    author: String,
    intermission: bool,
    w: i32,
    h: i32,
    /// The visible part (x1, y1, x2, y2), when smaller than the whole.
    visible: Option<(i32, i32, i32, i32)>,
    times: [u32; 5],
    quotas: [u32; 5],
    seeds: [i32; 5],
    value: u32,
    extra: Option<u32>,
    magic: u32,
    amoeba: u32,
    /// Mire's chance in 256 a tick (GDash: SlimePermeability, 1.0 always).
    mire: u16,
    border: E,
    fill: E,
    random: Vec<(E, u8)>,
}

impl Draft {
    fn new() -> Draft {
        // GDash's defaults for a new cave
        Draft {
            name: String::new(),
            about: String::new(),
            author: String::new(),
            intermission: false,
            w: 40,
            h: 22,
            visible: None,
            times: [999; 5],
            quotas: [10; 5],
            seeds: [0, 1, 2, 3, 4],
            value: 0,
            extra: None,
            magic: 999,
            amoeba: 999,
            mire: 256,
            border: E::T(Tile::Steel),
            fill: E::T(Tile::Earth),
            random: Vec::new(),
        }
    }

    /// One `Key=value` line of a `[game]` or `[cave]` section; false when the
    /// key means nothing to us (colours, timing, sounds and so on).
    fn property(&mut self, key: &str, v: &str) -> bool {
        let nums: Vec<i64> = v.split_whitespace().filter_map(|p| p.parse().ok()).collect();
        // up to five numbers, one per level; missing ones repeat the last
        let levels = |out: &mut [u32; 5]| {
            for i in 0..5 {
                if let Some(&n) = nums.get(i).or(nums.last()) {
                    out[i] = n.clamp(0, u32::MAX as i64) as u32;
                }
            }
        };
        match key.to_ascii_lowercase().as_str() {
            "name" => self.name = v.to_string(),
            "description" | "remark" if self.about.is_empty() => self.about = v.to_string(),
            "author" => self.author = v.to_string(),
            "intermission" => self.intermission = matches!(v.trim().to_ascii_lowercase().as_str(), "true" | "yes" | "on" | "1"),
            "size" | "cavesize" => {
                if nums.len() >= 2 {
                    (self.w, self.h) = (nums[0].clamp(3, 255) as i32, nums[1].clamp(3, 255) as i32);
                }
                if nums.len() >= 6 {
                    self.visible = Some((nums[2] as i32, nums[3] as i32, nums[4] as i32, nums[5] as i32));
                }
            }
            "cavetime" => levels(&mut self.times),
            "diamondsrequired" => levels(&mut self.quotas),
            "randseed" => {
                let mut s = [0u32; 5];
                levels(&mut s);
                for (i, n) in s.iter().enumerate() {
                    self.seeds[i] = *n as i32;
                }
            }
            "diamondvalue" => {
                if let Some(&a) = nums.first() {
                    self.value = a.max(0) as u32;
                }
                self.extra = nums.get(1).map(|&b| b.max(0) as u32);
            }
            "magicwalltime" => self.magic = nums.first().map_or(self.magic, |&n| n.max(0) as u32),
            "amoebatime" => self.amoeba = nums.first().map_or(self.amoeba, |&n| n.max(0) as u32),
            // a probability, 0 to 1 (GDash also writes it per level: the first is used)
            "slimepermeability" => {
                if let Some(p) = v.split_whitespace().next().and_then(|p| p.parse::<f32>().ok()) {
                    self.mire = (p.clamp(0.0, 1.0) * 256.0).round() as u16;
                }
            }
            // the 1980s' way: a stone passes when (random AND pattern) is 0,
            // one chance in two for each bit set
            "slimepermeabilityc64" => {
                if let Some(&n) = nums.first() {
                    self.mire = (256u32 >> (n as u8).count_ones()) as u16;
                }
            }
            "initialborder" => {
                if let Some(e) = bd_element(v) {
                    self.border = e;
                }
            }
            "initialfill" => {
                if let Some(e) = bd_element(v) {
                    self.fill = e;
                }
            }
            "randomfill" => {
                self.random.clear();
                let words: Vec<&str> = v.split_whitespace().collect();
                for pair in words.chunks(2) {
                    if let [e, p] = pair
                        && let (Some(e), Ok(p)) = (bd_element(e), p.parse::<u32>())
                    {
                        self.random.push((e, p.min(255) as u8));
                    }
                }
            }
            _ => return false,
        }
        true
    }
}

/// A cave's map being drawn out, at one level.
struct Grid {
    w: i32,
    h: i32,
    cells: Vec<E>,
    /// Which object last drew each cell (for BoundaryFill).
    owner: Vec<usize>,
}

impl Grid {
    fn get(&self, x: i32, y: i32) -> Option<&E> {
        (x >= 0 && y >= 0 && x < self.w && y < self.h).then(|| &self.cells[(y * self.w + x) as usize])
    }

    fn put(&mut self, x: i32, y: i32, e: &E, owner: usize) {
        if x >= 0 && y >= 0 && x < self.w && y < self.h {
            let i = (y * self.w + x) as usize;
            self.cells[i] = e.clone();
            self.owner[i] = owner;
        }
    }
}

/// One BDCFF drawing instruction, and the levels it is seen on.
#[derive(Clone, Debug)]
enum Obj {
    Point(i32, i32, E),
    Line(i32, i32, i32, i32, E),
    Rect(i32, i32, i32, i32, E),
    FillRect(i32, i32, i32, i32, E, E),
    Raster(i32, i32, i32, i32, i32, i32, E),
    Add(i32, i32, E, E, bool),
    BoundaryFill(i32, i32, E, E),
    FloodFill(i32, i32, E, E),
    CopyPaste(i32, i32, i32, i32, i32, i32, bool, bool),
}

/// Read one `[objects]` line; `Err` names an instruction we cannot draw.
fn object(line: &str) -> Result<Option<Obj>, String> {
    let Some((kind, rest)) = line.split_once('=') else { return Ok(None) };
    let w: Vec<&str> = rest.split_whitespace().collect();
    let n = |i: usize| w.get(i).and_then(|v| v.parse::<i32>().ok());
    let el = |i: usize| w.get(i).and_then(|v| bd_element(v));
    let kind = kind.trim();
    let o = match kind.to_ascii_lowercase().as_str() {
        "point" => (|| Some(Obj::Point(n(0)?, n(1)?, el(2)?)))(),
        "line" => (|| Some(Obj::Line(n(0)?, n(1)?, n(2)?, n(3)?, el(4)?)))(),
        "rectangle" => (|| Some(Obj::Rect(n(0)?, n(1)?, n(2)?, n(3)?, el(4)?)))(),
        "fillrect" => (|| {
            let e = el(4)?;
            Some(Obj::FillRect(n(0)?, n(1)?, n(2)?, n(3)?, e.clone(), el(5).unwrap_or(e)))
        })(),
        // Raster=x y count_x count_y step_x step_y element
        "raster" => (|| {
            let (x, y, cx, cy, dx, dy) = (n(0)?, n(1)?, n(2)?, n(3)?, n(4)?, n(5)?);
            Some(Obj::Raster(x, y, x + (cx - 1) * dx, y + (cy - 1) * dy, dx.max(1), dy.max(1), el(6)?))
        })(),
        "add" | "join" | "addbackward" => (|| Some(Obj::Add(n(0)?, n(1)?, el(2)?, el(3)?, kind.eq_ignore_ascii_case("AddBackward"))))(),
        "boundaryfill" => (|| Some(Obj::BoundaryFill(n(0)?, n(1)?, el(2)?, el(3)?)))(),
        "floodfill" => (|| Some(Obj::FloodFill(n(0)?, n(1)?, el(2)?, el(3)?)))(),
        "copypaste" => (|| {
            let flag = |i: usize, yes: &str| w.get(i).is_some_and(|v| v.eq_ignore_ascii_case(yes));
            Some(Obj::CopyPaste(n(0)?, n(1)?, n(2)?, n(3)?, n(4)?, n(5)?, flag(6, "mirror"), flag(7, "flip")))
        })(),
        // these use GDash's own random generator (a GLib one), not the 1984 one
        "maze" | "randomfill" => return Err(format!("draws with a {kind}, which takes GDash's own random numbers")),
        _ => return Ok(None),
    };
    o.map(Some).ok_or_else(|| format!("has a {kind} that cannot be read"))
}

fn draw(g: &mut Grid, o: &Obj, id: usize) {
    match o {
        Obj::Point(x, y, e) => g.put(*x, *y, e, id),
        Obj::Line(x1, y1, x2, y2, e) => {
            // Bresenham, as GDash draws it
            let (mut x1, mut y1, mut x2, mut y2) = (*x1, *y1, *x2, *y2);
            let steep = (y2 - y1).abs() > (x2 - x1).abs();
            if steep {
                std::mem::swap(&mut x1, &mut y1);
                std::mem::swap(&mut x2, &mut y2);
            }
            if x1 > x2 {
                std::mem::swap(&mut x1, &mut x2);
                std::mem::swap(&mut y1, &mut y2);
            }
            let dx = x2 - x1;
            let dy = (y2 - y1).abs();
            let mut err = dx / 2;
            let ystep = if y1 < y2 { 1 } else { -1 };
            let mut y = y1;
            for x in x1..=x2 {
                if steep { g.put(y, x, e, id) } else { g.put(x, y, e, id) }
                err -= dy;
                if err < 0 {
                    y += ystep;
                    err += dx;
                }
            }
        }
        Obj::Rect(x1, y1, x2, y2, e) => {
            let (xa, xb, ya, yb) = ((*x1).min(*x2), (*x1).max(*x2), (*y1).min(*y2), (*y1).max(*y2));
            for x in xa..=xb {
                g.put(x, ya, e, id);
                g.put(x, yb, e, id);
            }
            for y in ya..=yb {
                g.put(xa, y, e, id);
                g.put(xb, y, e, id);
            }
        }
        Obj::FillRect(x1, y1, x2, y2, e, f) => {
            let (xa, xb, ya, yb) = ((*x1).min(*x2), (*x1).max(*x2), (*y1).min(*y2), (*y1).max(*y2));
            for y in ya..=yb {
                for x in xa..=xb {
                    let edge = y == ya || y == yb || x == xa || x == xb;
                    g.put(x, y, if edge { e } else { f }, id);
                }
            }
        }
        Obj::Raster(x1, y1, x2, y2, dx, dy, e) => {
            let (xa, xb, ya, yb) = ((*x1).min(*x2), (*x1).max(*x2), (*y1).min(*y2), (*y1).max(*y2));
            let mut y = ya;
            while y <= yb {
                let mut x = xa;
                while x <= xb {
                    g.put(x, y, e, id);
                    x += dx;
                }
                y += dy;
            }
        }
        Obj::Add(dx, dy, search, put, backwards) => {
            let cells: Vec<(i32, i32)> = (0..g.h).flat_map(|y| (0..g.w).map(move |x| (x, y))).collect();
            let order: Box<dyn Iterator<Item = &(i32, i32)>> = if *backwards { Box::new(cells.iter().rev()) } else { Box::new(cells.iter()) };
            for &(x, y) in order {
                if g.get(x, y) == Some(search) {
                    g.put(x + dx, y + dy, put, id);
                }
            }
        }
        Obj::FloodFill(x, y, fill, search) => {
            if g.get(*x, *y).is_none() || fill == search {
                return;
            }
            let mut stack = vec![(*x, *y)];
            g.put(*x, *y, fill, id);
            while let Some((x, y)) = stack.pop() {
                for (nx, ny) in [(x - 1, y), (x, y - 1), (x + 1, y), (x, y + 1)] {
                    if g.get(nx, ny) == Some(search) {
                        g.put(nx, ny, fill, id);
                        stack.push((nx, ny));
                    }
                }
            }
        }
        Obj::BoundaryFill(x, y, fill, border) => {
            if g.get(*x, *y).is_none() {
                return;
            }
            // mark the area with the border element, then turn the marked cells to the fill
            let mark = usize::MAX - id;
            let mut stack = vec![(*x, *y)];
            g.put(*x, *y, border, mark);
            while let Some((x, y)) = stack.pop() {
                for (nx, ny) in [(x - 1, y), (x, y - 1), (x + 1, y), (x, y + 1)] {
                    if g.get(nx, ny).is_some_and(|e| e != border) {
                        g.put(nx, ny, border, mark);
                        stack.push((nx, ny));
                    }
                }
            }
            for i in 0..g.cells.len() {
                if g.owner[i] == mark {
                    g.cells[i] = fill.clone();
                    g.owner[i] = id;
                }
            }
        }
        Obj::CopyPaste(x1, y1, x2, y2, dx, dy, mirror, flip) => {
            let (xa, xb, ya, yb) = ((*x1).min(*x2), (*x1).max(*x2), (*y1).min(*y2), (*y1).max(*y2));
            let (w, h) = (xb - xa + 1, yb - ya + 1);
            let clip: Vec<Option<E>> = (0..h).flat_map(|y| (0..w).map(move |x| (x, y))).map(|(x, y)| g.get(xa + x, ya + y).cloned()).collect();
            for y in 0..h {
                for x in 0..w {
                    let (sx, sy) = (if *mirror { w - 1 - x } else { x }, if *flip { h - 1 - y } else { y });
                    if let Some(e) = &clip[(sy * w + sx) as usize] {
                        g.put(dx + x, dy + y, e, id);
                    }
                }
            }
        }
    }
}

/// The sections of one BDCFF file's cave.
#[derive(Default)]
struct RawCave {
    props: Vec<String>,
    objects: Vec<String>,
    map: Vec<String>,
}

/// Read a BDCFF or GDash `.bd` file into a set.
pub fn bdcff(text: &str, source: &Path) -> Result<Set, String> {
    #[derive(PartialEq, Clone, Copy)]
    enum At {
        Out,
        Bdcff,
        Game,
        Cave,
        Objects,
        Map,
        Skip,
        MapCodes,
    }
    let text = text.trim_start_matches('\u{feff}');
    if !text.trim_start().to_ascii_lowercase().starts_with("[bdcff]") {
        return Err("not a BDCFF file (it does not start with [BDCFF])".into());
    }
    let mut at = At::Out;
    let mut back = At::Out;
    let mut game: Vec<String> = Vec::new();
    let mut codes: Vec<(char, String)> = Vec::new();
    let mut caves: Vec<RawCave> = Vec::new();
    let mut version = String::from("0.32");
    for raw in text.lines() {
        let line = raw.trim_end_matches('\r');
        let t = line.trim();
        if t.starts_with('[') && t.ends_with(']') && at != At::Map || (at == At::Map && t.eq_ignore_ascii_case("[/map]")) {
            let tag = t[1..t.len() - 1].to_ascii_lowercase();
            match tag.as_str() {
                "bdcff" => at = At::Bdcff,
                "game" => at = At::Game,
                "cave" | "intermission" => {
                    caves.push(RawCave::default());
                    if tag == "intermission" {
                        caves.last_mut().unwrap().props.push("Intermission=true".into());
                    }
                    at = At::Cave;
                }
                "objects" if at == At::Cave => at = At::Objects,
                "map" if at == At::Cave => at = At::Map,
                "/objects" | "/map" => at = At::Cave,
                "/cave" | "/intermission" => at = At::Game,
                "/game" => at = At::Bdcff,
                "/bdcff" => at = At::Out,
                "mapcodes" => {
                    back = at;
                    at = At::MapCodes;
                }
                "/mapcodes" => at = back,
                _ if tag.starts_with("level=") || tag == "/level" => {
                    if at == At::Objects {
                        caves.last_mut().unwrap().objects.push(format!("[{tag}]"));
                    }
                }
                _ if tag.starts_with('/') => {
                    if at == At::Skip {
                        at = back;
                    }
                }
                // highscores, replays, demos, colours: not ours to read
                _ => {
                    if at != At::Skip {
                        back = at;
                    }
                    at = At::Skip;
                }
            }
            continue;
        }
        match at {
            At::Map => {
                if let Some(c) = caves.last_mut() {
                    c.map.push(line.to_string());
                }
            }
            _ if t.is_empty() || t.starts_with(';') => {}
            At::Bdcff => {
                if let Some(v) = t.strip_prefix("Version=").or_else(|| t.strip_prefix("version=")) {
                    version = v.trim().to_string();
                }
            }
            At::Game => game.push(t.to_string()),
            At::Cave => caves.last_mut().unwrap().props.push(t.to_string()),
            At::Objects => caves.last_mut().unwrap().objects.push(t.to_string()),
            At::MapCodes => {
                if let Some((k, v)) = t.split_once('=')
                    && let Some(c) = k.chars().next()
                    && k.chars().count() == 1
                {
                    codes.push((c, v.trim().to_string()));
                }
            }
            At::Out | At::Skip => {}
        }
    }
    let mut set = Set { name: String::new(), author: String::new(), source: source.to_path_buf(), caves: Vec::new(), skipped: Vec::new() };
    let mut defaults = Draft::new();
    for p in &game {
        if let Some((k, v)) = p.split_once('=') {
            match k.trim().to_ascii_lowercase().as_str() {
                "name" => set.name = v.trim().to_string(),
                "author" => set.author = v.trim().to_string(),
                "caves" | "levels" | "description" | "remark" | "date" | "www" | "story" => {}
                _ => {
                    defaults.property(k.trim(), v.trim());
                }
            }
        }
    }
    if set.name.is_empty() {
        set.name = source.file_stem().map_or("Caves".into(), |s| s.to_string_lossy().replace('_', " "));
    }
    let old_intermissions = version == "0.32";
    for (n, raw) in caves.iter().enumerate() {
        let mut d = Draft { name: String::new(), author: set.author.clone(), ..Draft::new() };
        d.times = defaults.times;
        d.quotas = defaults.quotas;
        d.value = defaults.value;
        d.extra = defaults.extra;
        d.magic = defaults.magic;
        d.amoeba = defaults.amoeba;
        d.mire = defaults.mire;
        d.border = defaults.border.clone();
        d.fill = defaults.fill.clone();
        (d.w, d.h, d.visible) = (defaults.w, defaults.h, defaults.visible);
        let mut engine = None;
        for p in &raw.props {
            if let Some((k, v)) = p.split_once('=') {
                if k.trim().eq_ignore_ascii_case("engine") {
                    engine = Some(v.trim().to_string());
                }
                d.property(k.trim(), v.trim());
            }
        }
        if d.name.is_empty() {
            d.name = format!("Cave {}", n + 1);
        }
        // BDCFF 0.32 drew intermissions in a whole cave, showing the top-left 20x12
        if old_intermissions && d.intermission && raw.map.is_empty() && d.visible.is_none() {
            (d.w, d.h, d.visible) = (40, 22, Some((0, 0, 19, 11)));
        }
        if raw.map.is_empty() && raw.props.iter().all(|p| !p.to_ascii_lowercase().starts_with("size")) && d.intermission && !old_intermissions && d.visible.is_none() {
            // newer files without a size: intermissions are 20x12
            (d.w, d.h) = (20, 12);
        }
        if !raw.map.is_empty() && !raw.props.iter().any(|p| p.to_ascii_lowercase().starts_with("size")) {
            d.h = raw.map.len() as i32;
            d.w = raw.map.iter().map(|l| l.chars().count()).max().unwrap_or(0) as i32;
        }
        let mut objs: Vec<(Obj, [bool; 5])> = Vec::new();
        let mut seen = [true; 5];
        let mut problem = None;
        for line in &raw.objects {
            let l = line.to_ascii_lowercase();
            if l == "[/level]" {
                seen = [true; 5];
            } else if let Some(v) = l.strip_prefix("[level=").and_then(|v| v.strip_suffix(']')) {
                seen = [false; 5];
                for n in v.split(',').filter_map(|n| n.trim().parse::<usize>().ok()) {
                    if (1..=5).contains(&n) {
                        seen[n - 1] = true;
                    }
                }
            } else {
                match object(line) {
                    Ok(Some(o)) => objs.push((o, seen)),
                    Ok(None) => {}
                    Err(e) => problem = Some(e),
                }
            }
        }
        let mut map: Vec<(char, E)> = Vec::new();
        for (c, name) in &codes {
            if let Some(e) = bd_element(name) {
                map.push((*c, e));
            }
        }
        let result = problem.map_or_else(|| finish(&d, &raw.map, &map, &objs), Err);
        match result {
            Ok(mut cave) => {
                if let Some(e) = engine.filter(|e| !e.eq_ignore_ascii_case("BD1")) {
                    cave.about = if cave.about.is_empty() { format!("made for the {e} engine") } else { format!("{} ({e} engine)", cave.about) };
                }
                set.caves.push(cave)
            }
            Err(why) => set.skipped.push((d.name.clone(), why)),
        }
    }
    if set.caves.is_empty() && set.skipped.is_empty() {
        return Err("no caves in it".into());
    }
    Ok(set)
}

/// Draw a cave out at each level and make it one of ours.
fn finish(d: &Draft, map: &[String], codes: &[(char, E)], objs: &[(Obj, [bool; 5])]) -> Result<Cave, String> {
    let mut levels = Vec::new();
    for li in 0..5 {
        let mut g = Grid { w: d.w, h: d.h, cells: vec![d.border.clone(); (d.w * d.h) as usize], owner: vec![0; (d.w * d.h) as usize] };
        if map.is_empty() {
            // the random fill, as the 1984 game scattered it: rows 1 to h-2,
            // every column, one roll a cell
            let mut rng = C64Rng::from_seed16(d.seeds[li].clamp(0, 65535) as u16);
            for y in 1..d.h - 1 {
                for x in 0..d.w {
                    let r = rng.next();
                    let mut e = &d.fill;
                    for (f, p) in &d.random {
                        if r < *p {
                            e = f;
                        }
                    }
                    g.put(x, y, e, 0);
                }
            }
            for y in 0..d.h {
                g.put(0, y, &d.border, 0);
                g.put(d.w - 1, y, &d.border, 0);
            }
            for x in 0..d.w {
                g.put(x, 0, &d.border, 0);
                g.put(x, d.h - 1, &d.border, 0);
            }
        } else {
            for (y, line) in map.iter().enumerate().take(d.h as usize) {
                for (x, c) in line.chars().enumerate().take(d.w as usize) {
                    let e = codes.iter().find(|(k, _)| *k == c).map(|(_, e)| e.clone()).or_else(|| bd_char(c));
                    match e {
                        Some(e) => g.put(x as i32, y as i32, &e, 0),
                        None => return Err(format!("has an unknown map character {c:?}")),
                    }
                }
            }
        }
        for (k, (o, seen)) in objs.iter().enumerate() {
            if seen[li] {
                draw(&mut g, o, k + 1);
            }
        }
        // only the visible part is played
        let (x1, y1, x2, y2) = d.visible.map_or((0, 0, d.w - 1, d.h - 1), |(a, b, c, e)| (a.clamp(0, d.w - 1), b.clamp(0, d.h - 1), c.clamp(0, d.w - 1), e.clamp(0, d.h - 1)));
        let mut rows: Vec<Vec<Tile>> = Vec::new();
        for y in y1..=y2 {
            let mut row = Vec::new();
            for x in x1..=x2 {
                match g.get(x, y).unwrap() {
                    E::T(t) => row.push(*t),
                    E::X(name) => return Err(format!("needs {}, not in our engine yet", name.to_ascii_lowercase())),
                }
            }
            rows.push(row);
        }
        levels.push(settle(rows)?);
    }
    let grid = levels[0].clone();
    let (w, h) = (grid[0].len(), grid.len());
    let extra = d.extra.unwrap_or(d.value);
    Ok(Cave {
        name: d.name.clone(),
        about: d.about.clone(),
        value: if d.value == 0 && extra == 0 { 10 } else { d.value },
        extra_value: if d.value == 0 && extra == 0 { 15 } else { extra },
        quotas: d.quotas.map(|q| q.max(1)),
        times: d.times.map(|t| t.clamp(1, 999)),
        seeds: [0; 5],
        fill: Vec::new(),
        magic_secs: d.magic,
        amoeba_secs: d.amoeba,
        troll_secs: crate::engine::TROLL_SECS,
        mire: d.mire,
        scroll: 0,
        intermission: d.intermission,
        w,
        h,
        grid,
        author: d.author.clone(),
        levels,
    })
}

/// Make a drawn cave fit for our engine: exactly one inbox (the first; any
/// more become space), and a steel wall all round (one more ring of steel
/// when its own edge is not steel).
fn settle(mut rows: Vec<Vec<Tile>>) -> Result<Vec<Vec<Tile>>, String> {
    if rows.len() < 3 || rows[0].len() < 3 {
        return Err("is too small".into());
    }
    let mut inbox = false;
    for row in rows.iter_mut() {
        for t in row.iter_mut() {
            if *t == Tile::Inbox {
                if inbox {
                    *t = Tile::Space;
                }
                inbox = true;
            }
        }
    }
    if !inbox {
        return Err("has no place to start (no inbox)".into());
    }
    if !rows.iter().flatten().any(|&t| t == Tile::Exit) {
        return Err("has no exit".into());
    }
    let (w, h) = (rows[0].len(), rows.len());
    let walled = (0..h).all(|y| (0..w).all(|x| x != 0 && y != 0 && x + 1 != w && y + 1 != h || matches!(rows[y][x], Tile::Steel | Tile::Exit)));
    if !walled {
        let mut out = vec![vec![Tile::Steel; w + 2]];
        for row in rows {
            let mut r = vec![Tile::Steel];
            r.extend(row);
            r.push(Tile::Steel);
            out.push(r);
        }
        out.push(vec![Tile::Steel; w + 2]);
        rows = out;
    }
    Ok(rows)
}

// ---- Rocks'n'Diamonds --------------------------------------------------------

/// An R'n'D element number as one of ours (the 1984 game's subset of R'n'D's
/// elements, and R'n'D's own BD elements); `Err` with its name otherwise.
fn rnd_element(n: u16) -> Result<Tile, String> {
    Ok(match n {
        0 => Tile::Space,
        1 => Tile::Earth,
        2 | 3 | 105 => Tile::Brick,
        4 | 106 => Tile::Boulder,
        6 | 14 | 56 => Tile::Diamond,
        7 | 107 | 822 => Tile::Exit,
        8 | 80..=83 => Tile::Inbox,
        // an invisible steel wall is shown: our caves have nothing hidden
        13 | 62 => Tile::Steel,
        20 | 61 => Tile::Magic,
        52 => Tile::Amoeba,
        70 => Tile::Butterfly(Dir::Right),
        71 => Tile::Butterfly(Dir::Up),
        72 => Tile::Butterfly(Dir::Left),
        73 | 78 => Tile::Butterfly(Dir::Down),
        74 => Tile::Firefly(Dir::Right),
        75 => Tile::Firefly(Dir::Up),
        76 | 79 => Tile::Firefly(Dir::Left),
        77 => Tile::Firefly(Dir::Down),
        9 => return Err("bugs".into()),
        10 => return Err("spaceships".into()),
        11 => return Err("yam-yams".into()),
        12 => return Err("robots".into()),
        15 | 23 | 24 | 51 => return Err("R'n'D's own amoeba".into()),
        16 | 17 => return Err("quicksand".into()),
        19 => return Err("bombs".into()),
        22 => return Err("acid".into()),
        63..=69 => return Err("Sokoban pieces".into()),
        _ => return Err(format!("R'n'D element {n}")),
    })
}

/// One native R'n'D level file.
pub fn rnd_level(bytes: &[u8], fallback_name: &str) -> Result<Cave, String> {
    let be16 = |b: &[u8], i: usize| b.get(i..i + 2).map(|s| u16::from_be_bytes([s[0], s[1]]));
    let be32 = |b: &[u8], i: usize| b.get(i..i + 4).map(|s| u32::from_be_bytes([s[0], s[1], s[2], s[3]]) as usize);
    let cstr = |b: &[u8]| String::from_utf8_lossy(b.split(|&c| c == 0).next().unwrap_or(&[])).trim().to_string();
    let (mut w, mut h, mut time, mut gems) = (0usize, 0usize, 100u32, 0u32);
    let mut name = String::new();
    let mut author = String::new();
    let mut body: Option<&[u8]> = None;
    if bytes.starts_with(b"RND1") {
        if bytes.get(8..12) != Some(b"CAVE") {
            return Err("an R'n'D file that is not a level".into());
        }
        let mut i = 12;
        while let (Some(id), Some(size)) = (bytes.get(i..i + 4), be32(bytes, i + 4)) {
            let data = bytes.get(i + 8..(i + 8 + size).min(bytes.len())).unwrap_or(&[]);
            match id {
                b"HEAD" if data.len() >= 38 => {
                    (w, h) = (data[0] as usize, data[1] as usize);
                    time = be16(data, 2).unwrap_or(100) as u32;
                    gems = be16(data, 4).unwrap_or(0) as u32;
                    name = cstr(&data[6..38]);
                }
                b"NAME" => name = cstr(data),
                b"AUTH" => author = cstr(data),
                b"INFO" => {
                    // micro chunks: a type byte, then 1, 2 or 4 bytes (or a
                    // 16-bit length and that many bytes)
                    let mut j = 0;
                    while j < data.len() {
                        let ty = data[j];
                        j += 1;
                        let len = match ty & 0xc0 {
                            0x00 => 1,
                            0x40 => 2,
                            0x80 => 4,
                            _ => {
                                let n = be16(data, j).unwrap_or(0) as usize;
                                j += 2;
                                n
                            }
                        };
                        let v = match len {
                            1 => data.get(j).map(|&b| b as u32),
                            2 => be16(data, j).map(u32::from),
                            4 => be32(data, j).map(|v| v as u32),
                            _ => None,
                        };
                        match (ty, v) {
                            (0x41, Some(v)) => w = v as usize,
                            (0x42, Some(v)) => h = v as usize,
                            (0x43, Some(v)) => time = v,
                            (0x44, Some(v)) => gems = v,
                            _ => {}
                        }
                        j += len;
                    }
                }
                b"BODY" => body = Some(data),
                _ => {}
            }
            // HEAD chunks say 80 bytes, but R'n'D writes (and reads) 112
            let next = i + 8 + size;
            let is_id = |at: usize| bytes.get(at..at + 4).is_some_and(|b| b.iter().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit()));
            i = if id == b"HEAD" && !is_id(next) && is_id(i + 8 + 112) { i + 8 + 112 } else { next };
        }
    } else if bytes.starts_with(b"ROCKSNDIAMONDS_LEVEL_FILE_VERSION") {
        // the old format: a cookie line, a header, then the field a byte a cell
        let start = bytes.iter().position(|&b| b == b'\n').ok_or("a broken R'n'D level file")? + 1;
        let head = bytes.get(start..start + 38).ok_or("a broken R'n'D level file")?;
        (w, h) = (head[0] as usize, head[1] as usize);
        time = be16(head, 2).unwrap_or(100) as u32;
        gems = be16(head, 4).unwrap_or(0) as u32;
        name = cstr(&head[6..38]);
        body = bytes.len().checked_sub(w * h).map(|at| &bytes[at..]);
    } else {
        return Err("not an R'n'D level file".into());
    }
    if w < 3 || h < 3 {
        return Err("no playfield".into());
    }
    let body = body.ok_or("no playfield")?;
    let wide = body.len() >= 2 * w * h;
    if body.len() < w * h {
        return Err("a playfield cut short".into());
    }
    let mut rows = Vec::with_capacity(h);
    let mut diamonds = 0;
    for y in 0..h {
        let mut row = Vec::with_capacity(w);
        for x in 0..w {
            let i = y * w + x;
            let n = if wide { u16::from_be_bytes([body[2 * i], body[2 * i + 1]]) } else { body[i] as u16 };
            let t = rnd_element(n).map_err(|e| format!("needs {e}, not in our engine"))?;
            diamonds += (t == Tile::Diamond) as u32;
            row.push(t);
        }
        rows.push(row);
    }
    if diamonds == 0 && !rows.iter().flatten().any(|t| matches!(t, Tile::Butterfly(_) | Tile::Amoeba | Tile::Magic)) {
        return Err("has no gems to gather".into());
    }
    let grid = settle(rows)?;
    let (w, h) = (grid[0].len(), grid.len());
    let quota = if gems == 0 { diamonds.max(1) } else { gems };
    Ok(Cave {
        name: if name.is_empty() { fallback_name.to_string() } else { name },
        about: String::new(),
        value: 10,
        extra_value: 15,
        quotas: [quota; 5],
        times: [if time == 0 { 999 } else { time.min(999) }; 5],
        seeds: [0; 5],
        fill: Vec::new(),
        magic_secs: 20,
        amoeba_secs: 60,
        troll_secs: crate::engine::TROLL_SECS,
        mire: 256,
        scroll: 0,
        intermission: false,
        w,
        h,
        levels: vec![grid.clone(); 5],
        grid,
        author,
    })
}

/// `key: value` from a `levelinfo.conf`.
fn conf(text: &str, key: &str) -> Option<String> {
    text.lines().find_map(|l| {
        let (k, v) = l.split_once(':')?;
        (k.trim() == key).then(|| v.trim().to_string())
    })
}

/// A Rocks'n'Diamonds level set folder (one with a `levelinfo.conf`); a
/// level group folder gives one set for each set inside it.
pub fn rnd_set(dir: &Path) -> Vec<Result<Set, (PathBuf, String)>> {
    let info = std::fs::read_to_string(dir.join("levelinfo.conf")).unwrap_or_default();
    if conf(&info, "level_group").is_some_and(|v| v == "true") {
        let mut subs: Vec<PathBuf> = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.join("levelinfo.conf").is_file()).collect();
        subs.sort();
        return subs.iter().flat_map(|s| rnd_set(s)).collect();
    }
    let name = conf(&info, "name").unwrap_or_else(|| dir.file_name().map_or("Levels".into(), |n| n.to_string_lossy().into_owned()));
    let author = conf(&info, "author").unwrap_or_default();
    // R'n'D's own BD sets keep their caves in a .bd file
    let mut bds: Vec<PathBuf> = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("bd"))).collect();
    bds.sort();
    if let Some(bd) = bds.first() {
        return vec![std::fs::read_to_string(bd).map_err(|e| e.to_string()).and_then(|t| bdcff(&t, bd)).map(|mut s| {
            s.name = name.clone();
            if s.author.is_empty() {
                s.author = author.clone();
            }
            s
        }).map_err(|e| (bd.clone(), e))];
    }
    // the levels are the NNN.level files, in order
    let mut files: Vec<(usize, PathBuf)> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter_map(|p| {
            let f = p.file_name()?.to_str()?;
            let n = f.strip_suffix(".level")?;
            (n.len() == 3 && n.bytes().all(|b| b.is_ascii_digit())).then(|| (n.parse().ok().unwrap_or(0), p.clone()))
        })
        .collect();
    files.sort();
    if files.is_empty() {
        let others = std::fs::read_dir(dir).into_iter().flatten().flatten().any(|e| e.path().is_file() && e.file_name() != "levelinfo.conf");
        let why = if others { "its levels are in another game's own format (Emerald Mine, Supaplex, ...), which Moraen does not read" } else { "no levels in it" };
        return vec![Err((dir.to_path_buf(), why.into()))];
    }
    let mut set = Set { name, author: author.clone(), source: dir.to_path_buf(), caves: Vec::new(), skipped: Vec::new() };
    for (n, path) in files {
        let Ok(bytes) = std::fs::read(&path) else { continue };
        let fallback = format!("Level {n}");
        match rnd_level(&bytes, &fallback) {
            Ok(mut c) => {
                if c.author.is_empty() {
                    c.author = author.clone();
                }
                set.caves.push(c)
            }
            Err(e) => set.skipped.push((fallback, e)),
        }
    }
    if set.caves.is_empty() && set.skipped.is_empty() {
        return vec![Err((dir.to_path_buf(), "no levels in it".into()))];
    }
    vec![Ok(set)]
}

/// Whatever is at `path`: a BDCFF or `.bd` file, an R'n'D level file or set,
/// one of our own cave files, or a folder of any of these. Each set found,
/// or what went wrong with it.
pub fn load(path: &Path) -> Vec<Result<Set, (PathBuf, String)>> {
    if path.is_dir() {
        if path.join("levelinfo.conf").is_file() {
            return rnd_set(path);
        }
        let mut entries: Vec<PathBuf> = std::fs::read_dir(path).into_iter().flatten().flatten().map(|e| e.path()).collect();
        entries.sort();
        let mut out = Vec::new();
        // our own cave files in the folder make one set together
        let mut mine = Set { name: path.file_name().map_or("My caves".into(), |n| n.to_string_lossy().into_owned()), author: String::new(), source: path.to_path_buf(), caves: Vec::new(), skipped: Vec::new() };
        for e in &entries {
            if e.is_dir() {
                if e.join("levelinfo.conf").is_file() {
                    out.extend(rnd_set(e));
                } else {
                    out.extend(load(e).into_iter().filter(|r| r.is_ok()));
                }
                continue;
            }
            let ext = e.extension().map(|x| x.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
            if ext == "cave" {
                match std::fs::read_to_string(e).map_err(|x| x.to_string()).and_then(|t| crate::cave::parse(&t)) {
                    Ok(c) => mine.caves.push(c),
                    Err(why) => mine.skipped.push((e.file_name().unwrap().to_string_lossy().into_owned(), why)),
                }
            } else if matches!(ext.as_str(), "bd" | "bdcff" | "txt") {
                let r = load(e);
                // a stray .txt that is not a cave file is not worth a word
                out.extend(r.into_iter().filter(|r| r.is_ok() || ext != "txt"));
            }
        }
        if !mine.caves.is_empty() || !mine.skipped.is_empty() {
            out.insert(0, Ok(mine));
        }
        return out;
    }
    let bytes = match std::fs::read(path) {
        Ok(b) => b,
        Err(e) => return vec![Err((path.to_path_buf(), e.to_string()))],
    };
    let name = path.file_stem().map_or(String::new(), |s| s.to_string_lossy().into_owned());
    if bytes.starts_with(b"RND1") || bytes.starts_with(b"ROCKSNDIAMONDS_LEVEL_FILE_VERSION") {
        return vec![rnd_level(&bytes, &name).map(|c| Set { name: name.clone(), author: c.author.clone(), source: path.to_path_buf(), caves: vec![c], skipped: Vec::new() }).map_err(|e| (path.to_path_buf(), e))];
    }
    let text = String::from_utf8_lossy(&bytes);
    if text.trim_start_matches('\u{feff}').trim_start().to_ascii_lowercase().starts_with("[bdcff]") {
        return vec![bdcff(&text, path).map_err(|e| (path.to_path_buf(), e))];
    }
    if let Ok(c) = crate::cave::parse(&text) {
        return vec![Ok(Set { name: c.name.clone(), author: c.author.clone(), source: path.to_path_buf(), caves: vec![c], skipped: Vec::new() })];
    }
    vec![Err((path.to_path_buf(), "not a cave file Moraen knows (BDCFF, GDash .bd, R'n'D, or its own)".into()))]
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAPPED: &str = "[BDCFF]
Version=0.5
[game]
Name=Test Set
Author=Asciiverse
[cave]
Name=Map Cave
CaveTime=120 110 100 90 80
DiamondsRequired=3
DiamondValue=5 8
[map]
WWWWWWWWWW
WP..r..dXW
W.Q...C..W
W..dd.a.MW
WWWWWWWWWW
[/map]
[/cave]
[/game]
[/BDCFF]
";

    #[test]
    fn a_mapped_bdcff_cave_reads_as_drawn() {
        let set = bdcff(MAPPED, Path::new("t.bd")).unwrap();
        assert_eq!((set.name.as_str(), set.author.as_str()), ("Test Set", "Asciiverse"));
        let c = &set.caves[0];
        assert_eq!(c.name, "Map Cave");
        assert_eq!(c.times, [120, 110, 100, 90, 80]);
        assert_eq!(c.quotas, [3; 5], "one value fills every level");
        assert_eq!((c.value, c.extra_value), (5, 8));
        assert_eq!((c.w, c.h), (10, 5));
        assert_eq!(c.levels.len(), 5);
        let g = &c.levels[0];
        assert_eq!(g[1][1], Tile::Inbox);
        assert_eq!(g[1][4], Tile::Boulder);
        assert_eq!(g[1][8], Tile::Exit);
        assert_eq!(g[2][2], Tile::Firefly(Dir::Left));
        assert_eq!(g[2][6], Tile::Butterfly(Dir::Left));
        assert_eq!(g[3][6], Tile::Amoeba);
        assert_eq!(g[3][8], Tile::Magic);
        // and it plays
        let mut w = crate::engine::World::new(c, 1, 1);
        for _ in 0..40 {
            w.tick(crate::engine::Cmd::default());
        }
        assert!(w.player().is_some(), "the hero hatched");
    }

    #[test]
    fn an_object_cave_is_drawn_with_its_fill_per_level() {
        let text = "[BDCFF]
[game]
[cave]
Name=Objects
Size=20 12
RandSeed=1 2 3 4 5
InitialFill=DIRT
RandomFill=BOULDER 60 DIAMOND 20
[objects]
FillRect=1 1 18 10 DIRT SPACE
Line=2 2 10 2 WALL
Rectangle=12 3 16 7 STEELWALL
Raster=3 5 3 2 2 2 DIAMOND
Point=1 1 INBOX
Point=18 10 OUTBOX
[Level=4,5]
Point=5 9 FIREFLYr
[/Level]
Add=0 1 WALL BOULDER
[/objects]
[/cave]
[/game]
[/BDCFF]
";
        let set = bdcff(text, Path::new("o.bd")).unwrap();
        assert!(set.skipped.is_empty(), "{:?}", set.skipped);
        let c = &set.caves[0];
        assert_eq!((c.w, c.h), (20, 12));
        let g1 = &c.levels[0];
        assert_eq!(g1[1][1], Tile::Inbox);
        assert_eq!(g1[10][18], Tile::Exit);
        // the FillRect's border is dirt, its inside space: the fill is gone there
        assert_eq!(g1[1][5], Tile::Earth);
        assert_eq!(g1[4][5], Tile::Space);
        assert_eq!(g1[2][2], Tile::Brick);
        assert_eq!(g1[3][2], Tile::Boulder, "Add put a boulder under the wall");
        assert_eq!(g1[3][12], Tile::Steel);
        assert_eq!((g1[5][3], g1[5][5], g1[5][7], g1[7][3]), (Tile::Diamond, Tile::Diamond, Tile::Diamond, Tile::Diamond));
        assert_eq!(g1[9][5], Tile::Space, "no firefly on level 1");
        assert_eq!(c.levels[3][9][5], Tile::Firefly(Dir::Right), "but on level 4");
        // the random fill is there outside the FillRect, on the border's row 0? no: rows 1 to 10 only
        assert!(g1[0].iter().all(|&t| t == Tile::Steel));
    }

    #[test]
    fn caves_with_elements_we_lack_are_listed_with_the_reason() {
        let text = "[BDCFF]\n[game]\n[cave]\nName=Voodoo\n[map]\nWWWWW\nWPFXW\nWWWWW\n[/map]\n[/cave]\n[cave]\nName=Slimy\nSlimePermeabilityC64=3\n[map]\nWWWWW\nWPsXW\nWWWWW\n[/map]\n[/cave]\n[/game]\n[/BDCFF]\n";
        let set = bdcff(text, Path::new("s.bd")).unwrap();
        assert_eq!(set.caves.len(), 1);
        assert_eq!(set.skipped[0].0, "Voodoo");
        assert!(set.skipped[0].1.contains("dummy"), "{:?}", set.skipped);
        // slime is our mire, and two bits set in the pattern pass one time in four
        assert_eq!(set.caves[0].levels[0][1][2], Tile::Mire);
        assert_eq!(set.caves[0].mire, 64);
    }

    #[test]
    fn keys_doors_and_belts_come_in_as_rune_keys_doors_and_ice_flow() {
        let text = "[BDCFF]\n[game]\n[cave]\nName=Keys\n[objects]\nPoint=1 1 INBOX\nPoint=2 1 KEY2\nPoint=3 1 DOOR2\nPoint=4 1 OUTBOX\nLine=1 2 3 2 CONVEYORRIGHT\nPoint=4 2 CONVEYORDIRECTIONSWITCH\n[/objects]\n[/cave]\n[/game]\n[/BDCFF]\n";
        let set = bdcff(text, Path::new("k.bd")).unwrap();
        assert!(set.skipped.is_empty(), "{:?}", set.skipped);
        let g = &set.caves[0].levels[0];
        assert_eq!((g[1][2], g[1][3]), (Tile::Key(1), Tile::Door(1)));
        assert_eq!((g[2][1], g[2][3], g[2][4]), (Tile::Flow(Dir::Right), Tile::Flow(Dir::Right), Tile::FlowLever));
    }

    #[test]
    fn an_old_intermission_shows_its_top_left_corner() {
        let text = "[BDCFF]\n[game]\n[cave]\nName=Small\nIntermission=true\nRandomFill=DIAMOND 30\n[objects]\nPoint=1 1 INBOX\nPoint=18 10 OUTBOX\n[/objects]\n[/cave]\n[/game]\n[/BDCFF]\n";
        let set = bdcff(text, Path::new("i.bd")).unwrap();
        let c = &set.caves[0];
        assert!(c.intermission);
        // 20x12 visible, its right and bottom edge not steel, so walled in again
        assert_eq!((c.w, c.h), (22, 14));
    }

    /// A chunked R'n'D level, as R'n'D 3 and later write them.
    fn rnd1(w: u8, h: u8, field: &[u8], gems: u16) -> Vec<u8> {
        let mut chunks: Vec<u8> = Vec::new();
        let chunk = |id: &[u8], data: &[u8], out: &mut Vec<u8>| {
            out.extend_from_slice(id);
            out.extend_from_slice(&(data.len() as u32).to_be_bytes());
            out.extend_from_slice(data);
        };
        chunk(b"VERS", &[3, 0, 0, 0, 3, 0, 0, 0], &mut chunks);
        let mut name = b"Little Room".to_vec();
        name.resize(32, 0);
        chunk(b"NAME", &name, &mut chunks);
        let mut info = vec![0x41];
        info.extend_from_slice(&(w as u16).to_be_bytes());
        info.push(0x42);
        info.extend_from_slice(&(h as u16).to_be_bytes());
        info.push(0x43);
        info.extend_from_slice(&90u16.to_be_bytes());
        info.push(0x44);
        info.extend_from_slice(&gems.to_be_bytes());
        chunk(b"INFO", &info, &mut chunks);
        let body: Vec<u8> = field.iter().flat_map(|&e| (e as u16).to_be_bytes()).collect();
        chunk(b"BODY", &body, &mut chunks);
        let mut out = b"RND1".to_vec();
        out.extend_from_slice(&((chunks.len() + 4) as u32).to_be_bytes());
        out.extend_from_slice(b"CAVE");
        out.extend(chunks);
        out
    }

    #[test]
    fn an_rnd_level_reads_in_both_formats() {
        #[rustfmt::skip]
        let field: [u8; 25] = [
            13, 13, 13, 13, 13,
            13, 80, 1, 56, 13,
            13, 106, 74, 6, 13,
            13, 1, 0, 7, 13,
            13, 13, 13, 13, 13,
        ];
        let c = rnd_level(&rnd1(5, 5, &field, 2), "x").unwrap();
        assert_eq!(c.name, "Little Room");
        assert_eq!((c.quotas[0], c.times[0]), (2, 90));
        let g = &c.levels[0];
        assert_eq!((g[1][1], g[1][3], g[2][1], g[2][2], g[3][3]), (Tile::Inbox, Tile::Diamond, Tile::Boulder, Tile::Firefly(Dir::Right), Tile::Exit));
        // the old format: cookie, header, a byte a cell
        let mut old = b"ROCKSNDIAMONDS_LEVEL_FILE_VERSION_1.0\n".to_vec();
        let mut head = vec![5u8, 5, 0, 60, 0, 1];
        let mut name = b"Old Room".to_vec();
        name.resize(32, 0);
        head.extend(name);
        head.resize(112, 0);
        old.extend(head);
        old.extend_from_slice(&field);
        let c = rnd_level(&old, "x").unwrap();
        assert_eq!((c.name.as_str(), c.quotas[0], c.times[0]), ("Old Room", 1, 60));
        assert_eq!(c.levels[0][2][2], Tile::Firefly(Dir::Right));
        // R'n'D's own creatures are not ours
        let mut robots = field;
        robots[12] = 12;
        assert!(rnd_level(&rnd1(5, 5, &robots, 2), "x").unwrap_err().contains("robots"));
    }

    #[test]
    fn a_level_set_folder_reads_its_levels() {
        let dir = std::env::temp_dir().join(format!("moraen-rnd-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("levelinfo.conf"), "name: Two Rooms\nauthor: Someone\nlevels: 2\nfirst_level: 0\n").unwrap();
        #[rustfmt::skip]
        let field: [u8; 25] = [13, 13, 13, 13, 13, 13, 80, 1, 56, 13, 13, 1, 1, 1, 13, 13, 1, 0, 7, 13, 13, 13, 13, 13, 13];
        std::fs::write(dir.join("000.level"), rnd1(5, 5, &field, 1)).unwrap();
        let mut bad = field;
        bad[12] = 9;
        std::fs::write(dir.join("001.level"), rnd1(5, 5, &bad, 1)).unwrap();
        let sets = load(&dir);
        let set = sets[0].as_ref().unwrap();
        assert_eq!((set.name.as_str(), set.author.as_str(), set.caves.len(), set.skipped.len()), ("Two Rooms", "Someone", 1, 1));
        assert_eq!(set.caves[0].author, "Someone");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
