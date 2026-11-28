//! The cave editor: draw a cave in the terminal and save it in our own text
//! format (`cave.rs`), in the state folder's `caves` folder, where OTHER CAVES
//! finds it. A cave can be test-played from here and is checked as it is
//! drawn: the same checks the game makes when it loads one.
//!
//! Keys: arrows move the cursor (Shift+arrows paint as they go); typing an
//! element's character (as the file writes it: `W w m . : r d f b a t P X x v e s`
//! and space) picks it and paints it; Enter paints the brush, Tab and
//! Shift+Tab change it. Ctrl+B marks a corner and Ctrl+F fills the box from
//! there to the cursor; Ctrl+Z and Ctrl+Y undo and redo; Ctrl+P edits the
//! cave's settings; Ctrl+S saves; Ctrl+T plays it. The mouse paints with the
//! left button and picks up the element under it with the right.

use crate::cave::{self, Cave, Tile};
use crate::engine::{Dir, Grow, World};
use crate::glyph;
use ratatui::buffer::Buffer;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};

const AMBER: Color = Color::Rgb(255, 176, 0);
const GREEN: Color = Color::Rgb(80, 255, 120);
const DIM: Color = Color::Rgb(120, 120, 130);
const RED: Color = Color::Rgb(220, 90, 70);
const DIRT: Color = Color::Rgb(122, 86, 52);

/// The brushes, in the order Tab steps through them.
const BRUSHES: [(Tile, &str); 31] = [
    (Tile::Dirt, "dirt (takes the fill)"),
    (Tile::Earth, "dirt (never filled)"),
    (Tile::Space, "space"),
    (Tile::Brick, "brick wall"),
    (Tile::Steel, "steel wall"),
    (Tile::Magic, "rune-stone (magic wall)"),
    (Tile::Boulder, "boulder"),
    (Tile::Diamond, "gem"),
    (Tile::Firefly(Dir::Left), "firefly"),
    (Tile::Butterfly(Dir::Down), "butterfly"),
    (Tile::Amoeba, "amoeba"),
    (Tile::Troll, "stone troll (asleep)"),
    (Tile::Inbox, "inbox (the start)"),
    (Tile::Exit, "exit (the hall doors)"),
    (Tile::Frost(Grow::Across), "frost, grows across"),
    (Tile::Frost(Grow::Upright), "frost, grows up/down"),
    (Tile::Frost(Grow::All), "frost, grows every way"),
    (Tile::Mire, "mire (stones sink)"),
    (Tile::Key(0), "rune key, red"),
    (Tile::Key(1), "rune key, green"),
    (Tile::Key(2), "rune key, blue"),
    (Tile::Door(0), "rune door, red"),
    (Tile::Door(1), "rune door, green"),
    (Tile::Door(2), "rune door, blue"),
    (Tile::Flow(Dir::Left), "ice flow, runs left"),
    (Tile::Flow(Dir::Right), "ice flow, runs right"),
    (Tile::FlowLever, "flow lever (turns the flows)"),
    (Tile::Lodestone, "lodestone (turns the fall)"),
    (Tile::Glitch, "glitch (wall, then dirt)"),
    (Tile::Cursor, "typing cursor"),
    (Tile::Steel, ""),
];

/// The cave's settings, as the header lines of our format.
const FIELDS: [(&str, &str); 15] = [
    ("name", "the cave's name"),
    ("about", "one line for its card"),
    ("author", "who made it"),
    ("quota", "gems to open the doors, levels 1 to 5"),
    ("time", "seconds, levels 1 to 5"),
    ("value", "a gem's worth, then past the quota"),
    ("seed", "the fill's seed per level, 0 to 255"),
    ("fill", "e.g. boulder 50, diamond 8 (chance in 256)"),
    ("magic", "seconds the rune-stone runs"),
    ("amoeba", "seconds of slow amoeba growth"),
    ("trolls", "seconds left when the thaw wakes the trolls"),
    ("mire", "chance in 256 a tick that mire lets a stone through"),
    ("scroll", "ticks between the cave scrolling up a line, 0 still"),
    ("intermission", "yes or no"),
    ("size", "width and height, walls included"),
];

pub enum Out {
    Stay,
    /// Leave the editor.
    Leave,
    /// Test-play this cave.
    Play(Cave),
}

pub struct Editor {
    pub cave: Cave,
    cx: usize,
    cy: usize,
    brush: usize,
    mark: Option<(usize, usize)>,
    undo: Vec<Vec<Vec<Tile>>>,
    redo: Vec<Vec<Vec<Tile>>>,
    saved: bool,
    /// The settings list, when open: which field, and the text being typed.
    settings: Option<(usize, Option<String>)>,
    note: Option<(String, Color)>,
    /// Esc pressed once with unsaved changes.
    leaving: bool,
    /// The view's top-left tile.
    cam: (usize, usize),
    /// Where the cave was last drawn: its rectangle and the cells per tile.
    drawn: Option<Rect>,
    frames: u64,
}

/// A new cave: 40x22, steel all round, dirt inside, an inbox and an exit.
pub fn blank() -> Cave {
    let (w, h) = (40, 22);
    let mut grid = vec![vec![Tile::Dirt; w]; h];
    for (y, row) in grid.iter_mut().enumerate() {
        for (x, t) in row.iter_mut().enumerate() {
            if x == 0 || y == 0 || x + 1 == w || y + 1 == h {
                *t = Tile::Steel;
            }
        }
    }
    grid[2][2] = Tile::Inbox;
    grid[h - 3][w - 3] = Tile::Exit;
    Cave {
        name: "My Cave".into(),
        about: String::new(),
        value: 10,
        extra_value: 15,
        quotas: [10, 11, 12, 13, 14],
        times: [150, 140, 130, 120, 110],
        seeds: [1, 2, 3, 4, 5],
        fill: vec![(Tile::Boulder, 40), (Tile::Diamond, 10)],
        magic_secs: 0,
        amoeba_secs: 0,
        troll_secs: crate::engine::TROLL_SECS,
        mire: 256,
        scroll: 0,
        intermission: false,
        w,
        h,
        grid,
        author: String::new(),
        levels: Vec::new(),
    }
}

/// A file name from a cave's name: `Little Pit` is `little-pit.cave`.
pub fn file_name(name: &str) -> String {
    let mut s: String = name.chars().map(|c| if c.is_alphanumeric() { c.to_ascii_lowercase() } else { '-' }).collect();
    while s.contains("--") {
        s = s.replace("--", "-");
    }
    let s = s.trim_matches('-');
    format!("{}.cave", if s.is_empty() { "cave" } else { s })
}

impl Editor {
    pub fn new(mut cave: Cave) -> Editor {
        // an imported cave is edited as its level 1 drawing, without a fill
        if let Some(g) = cave.levels.first().cloned() {
            cave.grid = g;
            cave.levels.clear();
            cave.fill.clear();
            cave.seeds = [0; 5];
        }
        let (cx, cy) = (1.min(cave.w - 1), 1.min(cave.h - 1));
        Editor { cave, cx, cy, brush: 0, mark: None, undo: Vec::new(), redo: Vec::new(), saved: true, settings: None, note: None, leaving: false, cam: (0, 0), drawn: None, frames: 0 }
    }

    fn brush(&self) -> Tile {
        BRUSHES[self.brush].0
    }

    /// What is wrong with the cave as it stands, as the game would say on loading it.
    pub fn problem(&self) -> Option<String> {
        cave::parse(&cave::to_text(&self.cave)).err()
    }

    fn snapshot(&mut self) {
        self.undo.push(self.cave.grid.clone());
        if self.undo.len() > 500 {
            self.undo.remove(0);
        }
        self.redo.clear();
        self.saved = false;
    }

    fn paint(&mut self, x: usize, y: usize, t: Tile) {
        if x < self.cave.w && y < self.cave.h && self.cave.grid[y][x] != t {
            self.snapshot();
            self.cave.grid[y][x] = t;
        }
    }

    fn step(&mut self, d: Dir) {
        let (w, h) = (self.cave.w, self.cave.h);
        match d {
            Dir::Up => self.cy = self.cy.saturating_sub(1),
            Dir::Down => self.cy = (self.cy + 1).min(h - 1),
            Dir::Left => self.cx = self.cx.saturating_sub(1),
            Dir::Right => self.cx = (self.cx + 1).min(w - 1),
        }
    }

    pub fn key(&mut self, k: KeyEvent) -> Out {
        if k.kind == KeyEventKind::Release {
            return Out::Stay;
        }
        if self.settings.is_some() {
            self.settings_key(k);
            return Out::Stay;
        }
        let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
        let shift = k.modifiers.contains(KeyModifiers::SHIFT);
        if k.code != KeyCode::Esc {
            self.leaving = false;
        }
        self.note = None;
        let dir = match k.code {
            KeyCode::Up => Some(Dir::Up),
            KeyCode::Down => Some(Dir::Down),
            KeyCode::Left => Some(Dir::Left),
            KeyCode::Right => Some(Dir::Right),
            _ => None,
        };
        if let Some(d) = dir {
            if shift {
                self.paint(self.cx, self.cy, self.brush());
                self.step(d);
                self.paint(self.cx, self.cy, self.brush());
            } else {
                self.step(d);
            }
            return Out::Stay;
        }
        if ctrl {
            match k.code {
                KeyCode::Char('s') => self.save(),
                KeyCode::Char('z') => {
                    if let Some(g) = self.undo.pop() {
                        self.redo.push(std::mem::replace(&mut self.cave.grid, g));
                        self.saved = false;
                    }
                }
                KeyCode::Char('y') => {
                    if let Some(g) = self.redo.pop() {
                        self.undo.push(std::mem::replace(&mut self.cave.grid, g));
                        self.saved = false;
                    }
                }
                KeyCode::Char('b') => {
                    self.mark = Some((self.cx, self.cy));
                    self.note = Some(("corner marked: move, then Ctrl+F fills the box".into(), GREEN));
                }
                KeyCode::Char('f') => match self.mark.take() {
                    Some((mx, my)) => {
                        self.snapshot();
                        let t = self.brush();
                        for y in my.min(self.cy)..=my.max(self.cy) {
                            for x in mx.min(self.cx)..=mx.max(self.cx) {
                                self.cave.grid[y][x] = t;
                            }
                        }
                    }
                    None => self.note = Some(("Ctrl+B first marks a corner".into(), DIM)),
                },
                KeyCode::Char('p') => self.settings = Some((0, None)),
                KeyCode::Char('t') => {
                    return match self.problem() {
                        None => Out::Play(cave::parse(&cave::to_text(&self.cave)).expect("checked")),
                        Some(e) => {
                            self.note = Some((format!("not playable yet: {e}"), RED));
                            Out::Stay
                        }
                    };
                }
                _ => {}
            }
            return Out::Stay;
        }
        match k.code {
            KeyCode::Esc => {
                if self.saved || self.leaving {
                    return Out::Leave;
                }
                self.leaving = true;
                self.note = Some(("not saved: Esc again leaves without saving, Ctrl+S saves".into(), AMBER));
            }
            KeyCode::Enter => self.paint(self.cx, self.cy, self.brush()),
            KeyCode::Tab => self.brush = (self.brush + 1) % (BRUSHES.len() - 1),
            KeyCode::BackTab => self.brush = (self.brush + BRUSHES.len() - 2) % (BRUSHES.len() - 1),
            KeyCode::Char(c) => {
                if let Some(t) = Tile::from_char(c) {
                    if let Some(i) = BRUSHES.iter().position(|(b, _)| b.to_char() == t.to_char()) {
                        self.brush = i;
                    }
                    self.paint(self.cx, self.cy, t);
                }
            }
            _ => {}
        }
        Out::Stay
    }

    pub fn mouse(&mut self, m: MouseEvent) {
        let Some(r) = self.drawn else { return };
        if self.settings.is_some() || m.column < r.x || m.row < r.y || m.column >= r.x + r.width || m.row >= r.y + r.height {
            return;
        }
        let (x, y) = (self.cam.0 + ((m.column - r.x) / 2) as usize, self.cam.1 + (m.row - r.y) as usize);
        if x >= self.cave.w || y >= self.cave.h {
            return;
        }
        match m.kind {
            MouseEventKind::Down(MouseButton::Left) | MouseEventKind::Drag(MouseButton::Left) => {
                (self.cx, self.cy) = (x, y);
                self.paint(x, y, self.brush());
            }
            MouseEventKind::Down(MouseButton::Right) => {
                let t = self.cave.grid[y][x];
                if let Some(i) = BRUSHES.iter().position(|(b, _)| b.to_char() == t.to_char()) {
                    self.brush = i;
                }
                (self.cx, self.cy) = (x, y);
            }
            MouseEventKind::Moved => (self.cx, self.cy) = (x, y),
            _ => {}
        }
    }

    /// A setting's text as the file writes it.
    fn field(&self, i: usize) -> String {
        let c = &self.cave;
        let five = |v: &[u32; 5]| v.iter().map(u32::to_string).collect::<Vec<_>>().join(" ");
        match FIELDS[i].0 {
            "name" => c.name.clone(),
            "about" => c.about.clone(),
            "author" => c.author.clone(),
            "quota" => five(&c.quotas),
            "time" => five(&c.times),
            "value" => format!("{} {}", c.value, c.extra_value),
            "seed" => c.seeds.iter().map(u8::to_string).collect::<Vec<_>>().join(" "),
            "fill" => c.fill.iter().map(|(t, n)| format!("{} {n}", t.name())).collect::<Vec<_>>().join(", "),
            "magic" => c.magic_secs.to_string(),
            "amoeba" => c.amoeba_secs.to_string(),
            "trolls" => c.troll_secs.to_string(),
            "mire" => c.mire.to_string(),
            "scroll" => c.scroll.to_string(),
            "intermission" => if c.intermission { "yes" } else { "no" }.into(),
            "size" => format!("{} {}", c.w, c.h),
            _ => String::new(),
        }
    }

    /// Set one setting from typed text, checked by reading the cave back.
    fn set_field(&mut self, i: usize, v: &str) -> Result<(), String> {
        let key = FIELDS[i].0;
        if key == "size" {
            let n: Vec<usize> = v.split_whitespace().filter_map(|p| p.parse().ok()).collect();
            let [w, h] = n[..] else { return Err("size: two numbers, width and height".into()) };
            if !(5..=128).contains(&w) || !(5..=128).contains(&h) {
                return Err("size: 5 to 128 each way".into());
            }
            self.snapshot();
            self.resize(w, h);
            return Ok(());
        }
        // write the cave with this one line changed and read it back
        let text = cave::to_text(&self.cave);
        let (head, grid) = text.split_once("grid:\n").expect("to_text writes a grid");
        let mut lines: Vec<String> = head.lines().filter(|l| !l.starts_with(&format!("{key}:"))).map(String::from).collect();
        if !v.trim().is_empty() && !(key == "intermission" && v.trim() == "no") {
            lines.push(format!("{key}: {}", v.trim()));
        }
        let new = format!("{}\ngrid:\n{grid}", lines.join("\n"));
        // the grid's own problems (no inbox yet, say) are not this field's
        match cave::parse(&new) {
            Ok(c) => {
                self.cave = Cave { grid: self.cave.grid.clone(), ..c };
                self.saved = false;
                Ok(())
            }
            Err(e) if e.starts_with("grid") => {
                // check the header alone against a small valid grid
                let probe = format!("{}\ngrid:\nWWWWW\nWP.XW\nWWWWW\n", lines.join("\n"));
                let c = cave::parse(&probe)?;
                self.cave = Cave { grid: self.cave.grid.clone(), w: self.cave.w, h: self.cave.h, ..c };
                self.saved = false;
                Ok(())
            }
            Err(e) => Err(e),
        }
    }

    /// Change the cave's size, keeping its top-left and walling the new edge in steel.
    fn resize(&mut self, w: usize, h: usize) {
        let old = &self.cave.grid;
        let mut grid = vec![vec![Tile::Dirt; w]; h];
        for (y, row) in grid.iter_mut().enumerate() {
            for (x, t) in row.iter_mut().enumerate() {
                if x == 0 || y == 0 || x + 1 == w || y + 1 == h {
                    *t = Tile::Steel;
                } else if y + 1 < old.len() && x + 1 < old[0].len() {
                    *t = old[y][x];
                }
            }
        }
        self.cave.grid = grid;
        (self.cave.w, self.cave.h) = (w, h);
        self.cx = self.cx.min(w - 1);
        self.cy = self.cy.min(h - 1);
    }

    fn settings_key(&mut self, k: KeyEvent) {
        let Some((sel, typing)) = self.settings.clone() else { return };
        match typing {
            Some(mut t) => match k.code {
                KeyCode::Enter => match self.set_field(sel, &t) {
                    Ok(()) => {
                        self.settings = Some((sel, None));
                        self.note = None;
                    }
                    Err(e) => self.note = Some((e, RED)),
                },
                KeyCode::Esc => self.settings = Some((sel, None)),
                KeyCode::Backspace => {
                    t.pop();
                    self.settings = Some((sel, Some(t)));
                }
                KeyCode::Char(c) if !k.modifiers.contains(KeyModifiers::CONTROL) => {
                    t.push(c);
                    self.settings = Some((sel, Some(t)));
                }
                _ => {}
            },
            None => match k.code {
                KeyCode::Up => self.settings = Some(((sel + FIELDS.len() - 1) % FIELDS.len(), None)),
                KeyCode::Down => self.settings = Some(((sel + 1) % FIELDS.len(), None)),
                KeyCode::Enter => {
                    self.note = None;
                    self.settings = Some((sel, Some(self.field(sel))));
                }
                KeyCode::Esc => self.settings = None,
                KeyCode::Char('p') if k.modifiers.contains(KeyModifiers::CONTROL) => self.settings = None,
                _ => {}
            },
        }
    }

    pub fn save(&mut self) {
        let Some(dir) = crate::browse::folder() else {
            self.note = Some(("there is no state folder to save in".into(), RED));
            return;
        };
        let path = dir.join(file_name(&self.cave.name));
        let r = std::fs::create_dir_all(&dir).and_then(|_| std::fs::write(&path, cave::to_text(&self.cave)));
        match r {
            Ok(()) => {
                log::info!("cave {:?} saved to {}", self.cave.name, path.display());
                self.saved = true;
                self.note = Some(match self.problem() {
                    None => (format!("saved: {}", path.display()), GREEN),
                    Some(e) => (format!("saved, but not playable yet: {e}"), AMBER),
                });
            }
            Err(e) => self.note = Some((format!("could not save: {e}"), RED)),
        }
    }

    pub fn draw(&mut self, area: Rect, buf: &mut Buffer) {
        self.frames += 1;
        let amber = Style::new().fg(AMBER).add_modifier(Modifier::BOLD);
        let dim = Style::new().fg(DIM);
        let green = Style::new().fg(GREEN);
        let bottom = area.y + area.height;
        // the palette and keys on the right when there is room, the cave in the rest
        let panel_w = 30u16;
        let side = area.width >= 60 + panel_w;
        let cave_room = Rect::new(area.x, area.y + 1, if side { area.width - panel_w - 1 } else { area.width }, area.height.saturating_sub(3));
        let (vw, vh) = ((cave_room.width / 2) as usize, cave_room.height as usize);
        let (w, h) = (self.cave.w, self.cave.h);
        // keep the cursor in view
        let follow = |cam: usize, pos: usize, view: usize, size: usize| {
            if view >= size {
                0
            } else if pos < cam {
                pos
            } else if pos >= cam + view {
                pos + 1 - view
            } else {
                cam
            }
        };
        self.cam = (follow(self.cam.0, self.cx, vw, w), follow(self.cam.1, self.cy, vh, h));
        let mut shown = self.cave.clone();
        shown.fill.clear();
        let world = World::new(&shown, 1, 1);
        let r = Rect::new(cave_room.x, cave_room.y, (vw.min(w) * 2) as u16, vh.min(h) as u16);
        self.drawn = Some(r);
        for vy in 0..r.height as usize {
            for vx in 0..(r.width / 2) as usize {
                let (tx, ty) = (self.cam.0 + vx, self.cam.1 + vy);
                let i = ty * w + tx;
                let (g, mut st) = match self.cave.grid[ty][tx] {
                    // dirt that takes the fill, and dirt that never does
                    Tile::Dirt => ("░░", Style::new().fg(DIRT)),
                    Tile::Earth => ("::", Style::new().fg(DIRT)),
                    Tile::Inbox => ("IN", Style::new().fg(Color::White).bg(Color::Rgb(60, 60, 70)).add_modifier(Modifier::BOLD)),
                    Tile::Exit => ("EX", Style::new().fg(AMBER).bg(Color::Rgb(60, 60, 70)).add_modifier(Modifier::BOLD)),
                    _ => glyph::look(&world, i),
                };
                let marked = self.mark.is_some_and(|(mx, my)| (mx.min(self.cx)..=mx.max(self.cx)).contains(&tx) && (my.min(self.cy)..=my.max(self.cy)).contains(&ty));
                if marked {
                    st = st.bg(Color::Rgb(50, 50, 90));
                }
                if (tx, ty) == (self.cx, self.cy) && self.frames / 20 % 2 == 0 {
                    st = st.add_modifier(Modifier::REVERSED);
                }
                buf.set_string(r.x + (vx * 2) as u16, r.y + vy as u16, g, st);
            }
        }
        // the top line: name, size, saved or not, where the cursor is
        let title = format!("EDITOR  {}  {}x{}{}   at {},{}", self.cave.name.to_uppercase(), w, h, if self.saved { "" } else { "  (not saved)" }, self.cx, self.cy);
        buf.set_string(area.x, area.y, &title, amber);
        // the panel
        let px = if side { area.x + area.width - panel_w } else { area.x };
        let mut y = if side { area.y + 1 } else { bottom.saturating_sub(2) };
        let put = |buf: &mut Buffer, y: u16, s: &str, st: Style| {
            if y < bottom {
                let s: String = s.chars().take(panel_w as usize).collect();
                buf.set_string(px, y, s, st);
            }
        };
        if side {
            put(buf, y, "BRUSH", dim);
            y += 1;
            // the brushes, scrolled to keep the chosen one in view when they don't all fit
            let n = BRUSHES.len() - 1;
            let room = (bottom.saturating_sub(y + 12) as usize).clamp(3, n);
            let first = self.brush.saturating_sub(room / 2).min(n - room);
            for (k, (t, name)) in BRUSHES.iter().enumerate().take(n).skip(first).take(room) {
                let sel = k == self.brush;
                put(buf, y, &format!("{} {}  {}", if sel { ">" } else { " " }, if t.to_char() == ' ' { "sp".to_string() } else { t.to_char().to_string() }, name), if sel { amber } else { green });
                y += 1;
            }
            y += 1;
            for line in [
                "arrows move, Shift paints",
                "a key picks and paints",
                "Enter paint  Tab brush",
                "Ctrl+B mark  Ctrl+F fill box",
                "Ctrl+Z undo  Ctrl+Y redo",
                "Ctrl+P settings",
                "Ctrl+S save  Ctrl+T play",
                "mouse: left paints,",
                "  right picks up",
                "Esc leave",
            ] {
                put(buf, y, line, dim);
                y += 1;
            }
        } else {
            let (t, name) = BRUSHES[self.brush];
            put(buf, y, &format!("brush {} {}   Tab brush  Ctrl+P settings  Ctrl+S save  Ctrl+T play  Esc", t.to_char(), name), dim);
        }
        // the settings over the cave
        if let Some((sel, typing)) = &self.settings {
            let pw = 64.min(area.width);
            let ph = (FIELDS.len() as u16 + 4).min(area.height);
            let (x0, y0) = (area.x + (area.width - pw) / 2, area.y + (area.height - ph) / 2);
            let bg = Style::new().bg(Color::Rgb(16, 14, 22));
            for yy in y0..y0 + ph {
                buf.set_string(x0, yy, " ".repeat(pw as usize), bg);
            }
            buf.set_string(x0 + 2, y0, "SETTINGS   Enter edit   Esc done", amber.bg(Color::Rgb(16, 14, 22)));
            for (k, (key, help)) in FIELDS.iter().enumerate() {
                let yy = y0 + 2 + k as u16;
                if yy >= y0 + ph {
                    break;
                }
                let v = match (k == *sel, typing) {
                    (true, Some(t)) => format!("{t}_"),
                    _ => self.field(k),
                };
                let st = if k == *sel { Style::new().fg(AMBER).bg(Color::Rgb(16, 14, 22)) } else { Style::new().fg(GREEN).bg(Color::Rgb(16, 14, 22)) };
                let line: String = format!("{} {:<13}{}", if k == *sel { ">" } else { " " }, key, v).chars().take(pw as usize - 2).collect();
                buf.set_string(x0 + 1, yy, line, st);
                if k == *sel && typing.is_none() {
                    let hint: String = help.chars().take(pw as usize - 2).collect();
                    buf.set_string(x0 + 1, y0 + ph - 1, hint, Style::new().fg(DIM).bg(Color::Rgb(16, 14, 22)));
                }
            }
        }
        // the bottom line: a note, or what keeps the cave from being played
        let (msg, col) = match (&self.note, self.problem()) {
            (Some((n, c)), _) => (n.clone(), *c),
            (None, Some(e)) => (format!("not playable yet: {e}"), RED),
            (None, None) => ("playable".into(), GREEN),
        };
        buf.set_string(area.x, bottom - 1, msg.chars().take(area.width as usize).collect::<String>(), Style::new().fg(col));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::crossterm::event::KeyEventState;

    fn key(code: KeyCode, m: KeyModifiers) -> KeyEvent {
        KeyEvent { code, modifiers: m, kind: KeyEventKind::Press, state: KeyEventState::NONE }
    }

    #[test]
    fn a_new_cave_is_playable_and_survives_saving_as_text() {
        let e = Editor::new(blank());
        assert_eq!(e.problem(), None);
        let back = cave::parse(&cave::to_text(&e.cave)).unwrap();
        assert_eq!(back.grid, e.cave.grid);
    }

    #[test]
    fn typing_paints_undo_takes_it_back_and_a_box_fills() {
        let mut e = Editor::new(blank());
        let none = KeyModifiers::NONE;
        e.key(key(KeyCode::Right, none));
        e.key(key(KeyCode::Down, none));
        e.key(key(KeyCode::Char('r'), none));
        assert_eq!(e.cave.grid[2][2], Tile::Boulder, "the inbox was painted over");
        assert!(e.problem().unwrap().contains("inbox"));
        e.key(key(KeyCode::Char('z'), KeyModifiers::CONTROL));
        assert_eq!(e.cave.grid[2][2], Tile::Inbox);
        e.key(key(KeyCode::Char('d'), none));
        e.key(key(KeyCode::Char('z'), KeyModifiers::CONTROL));
        // a box of gems from (4,4) to (6,5)
        for _ in 0..2 {
            e.key(key(KeyCode::Right, none));
            e.key(key(KeyCode::Down, none));
        }
        e.key(key(KeyCode::Char('b'), KeyModifiers::CONTROL));
        e.key(key(KeyCode::Right, none));
        e.key(key(KeyCode::Right, none));
        e.key(key(KeyCode::Down, none));
        e.key(key(KeyCode::Tab, none));
        let brush = e.brush();
        e.key(key(KeyCode::Char('f'), KeyModifiers::CONTROL));
        for y in 4..=5 {
            for x in 4..=6 {
                assert_eq!(e.cave.grid[y][x], brush);
            }
        }
    }

    #[test]
    fn settings_are_checked_as_they_are_typed_in() {
        let mut e = Editor::new(blank());
        assert!(e.set_field(3, "5 6 7 8 9").is_ok());
        assert_eq!(e.cave.quotas, [5, 6, 7, 8, 9]);
        assert!(e.set_field(3, "5 6").unwrap_err().contains("five"));
        assert!(e.set_field(7, "boulder 50, gold 3").unwrap_err().contains("gold"));
        assert!(e.set_field(0, "Little Pit").is_ok());
        assert_eq!(file_name(&e.cave.name), "little-pit.cave");
        assert!(e.set_field(FIELDS.iter().position(|f| f.0 == "size").unwrap(), "30 15").is_ok());
        assert_eq!((e.cave.w, e.cave.h, e.cave.grid.len(), e.cave.grid[0].len()), (30, 15, 15, 30));
        // the inbox is kept; the exit was cut off with the edge
        assert!(e.problem().unwrap().contains("exit"));
    }

    #[test]
    fn test_play_needs_a_playable_cave() {
        let mut e = Editor::new(blank());
        assert!(matches!(e.key(key(KeyCode::Char('t'), KeyModifiers::CONTROL)), Out::Play(_)));
        e.cave.grid[2][2] = Tile::Dirt;
        assert!(matches!(e.key(key(KeyCode::Char('t'), KeyModifiers::CONTROL)), Out::Stay));
    }
}
