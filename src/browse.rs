//! The other caves: a list of the cave sets found in the state folder's
//! `caves` folder and on the command line (BDCFF, GDash `.bd`, R'n'D level
//! sets, the player's own caves from the editor), then the caves of one set,
//! to play from any of them on.

use crate::engine::Dir;
use crate::import::{self, Set};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::OnceLock;

const AMBER: Color = Color::Rgb(255, 176, 0);
const GREEN: Color = Color::Rgb(80, 255, 120);
const DIM: Color = Color::Rgb(120, 120, 130);
const RED: Color = Color::Rgb(220, 90, 70);

/// Cave files and folders named on the command line.
pub static PATHS: OnceLock<Vec<PathBuf>> = OnceLock::new();

/// The folder in the state folder where players put cave files.
pub fn folder() -> Option<PathBuf> {
    crate::save::dir().map(|d| d.join("caves"))
}

pub enum Pick {
    Stay,
    /// Out of the browser, to the start menu.
    Leave,
    /// Play this set from this cave, at this level.
    Play(Rc<Set>, usize, u32),
}

pub struct Browser {
    pub sets: Vec<Result<Rc<Set>, (PathBuf, String)>>,
    sel: usize,
    /// The set whose caves are listed, if one is open.
    open: Option<usize>,
    cave_sel: usize,
    pub level: u32,
    /// A note under the list (a skipped cave's reason, say).
    note: Option<String>,
}

impl Browser {
    /// Read every set there is: the state folder's `caves` first, then the
    /// command line's paths.
    pub fn load(level: u32) -> Browser {
        let mut sets = Vec::new();
        if let Some(dir) = folder() {
            if let Err(e) = std::fs::create_dir_all(&dir) {
                log::warn!("could not make {}: {e}", dir.display());
            }
            sets.extend(import::load(&dir));
        }
        for p in PATHS.get().into_iter().flatten() {
            sets.extend(import::load(p));
        }
        let mine = folder();
        let sets: Vec<_> = sets
            .into_iter()
            .map(|r| {
                r.map(|mut s| {
                    if mine.as_ref() == Some(&s.source) {
                        s.name = "My caves".into();
                    }
                    Rc::new(s)
                })
            })
            .collect();
        for s in &sets {
            match s {
                Ok(s) => log::info!("cave set {:?} from {}: {} caves, {} skipped", s.name, s.source.display(), s.caves.len(), s.skipped.len()),
                Err((p, e)) => log::info!("not read: {}: {e}", p.display()),
            }
        }
        // open a set at once when there is only one to choose
        let only = (sets.len() == 1 && sets[0].is_ok()).then_some(0);
        Browser { sets, sel: 0, open: only, cave_sel: 0, level, note: None }
    }

    /// The caves of the open set as listed: playable ones, then skipped ones.
    fn rows(set: &Set) -> usize {
        set.caves.len() + set.skipped.len()
    }

    pub fn input(&mut self, dir: Option<Dir>, go: bool, back: bool) -> Pick {
        if dir.is_some() || go {
            self.note = None;
        }
        match self.open {
            None => {
                if back {
                    return Pick::Leave;
                }
                let n = self.sets.len();
                match dir {
                    Some(Dir::Up) if n > 0 => self.sel = (self.sel + n - 1) % n,
                    Some(Dir::Down) if n > 0 => self.sel = (self.sel + 1) % n,
                    _ => {}
                }
                if go {
                    match self.sets.get(self.sel) {
                        Some(Ok(_)) => {
                            self.open = Some(self.sel);
                            self.cave_sel = 0;
                        }
                        Some(Err((_, e))) => self.note = Some(e.clone()),
                        None => {}
                    }
                }
                Pick::Stay
            }
            Some(k) => {
                if back {
                    self.open = None;
                    return if self.sets.len() == 1 { Pick::Leave } else { Pick::Stay };
                }
                let Some(Ok(set)) = self.sets.get(k) else { return Pick::Stay };
                let n = Browser::rows(set);
                match dir {
                    Some(Dir::Up) if n > 0 => self.cave_sel = (self.cave_sel + n - 1) % n,
                    Some(Dir::Down) if n > 0 => self.cave_sel = (self.cave_sel + 1) % n,
                    Some(Dir::Left) => self.level = (self.level - 1).max(1),
                    Some(Dir::Right) => self.level = (self.level + 1).min(5),
                    _ => {}
                }
                if go {
                    if self.cave_sel < set.caves.len() {
                        return Pick::Play(set.clone(), self.cave_sel, self.level);
                    }
                    let (name, why) = &set.skipped[self.cave_sel - set.caves.len()];
                    self.note = Some(format!("{name} cannot be played here: it {why}"));
                }
                Pick::Stay
            }
        }
    }

    /// The cave under the cursor in an open set, to edit.
    pub fn chosen(&self) -> Option<crate::cave::Cave> {
        let Some(Ok(set)) = self.open.and_then(|k| self.sets.get(k)) else { return None };
        set.caves.get(self.cave_sel).cloned()
    }

    pub fn draw(&self, area: Rect, buf: &mut Buffer) {
        let amber = Style::new().fg(AMBER).add_modifier(Modifier::BOLD);
        let green = Style::new().fg(GREEN);
        let dim = Style::new().fg(DIM);
        let w = area.width.min(100);
        let x0 = area.x + (area.width - w) / 2;
        let bottom = area.y + area.height;
        let put = |buf: &mut Buffer, y: u16, s: &str, st: Style| {
            if y < bottom {
                let s: String = s.chars().take(w as usize).collect();
                buf.set_string(x0, y, s, st);
            }
        };
        let mut y = area.y + 1;
        // a list of `rows`, scrolled so the selection shows, in what room is left
        let list = |buf: &mut Buffer, y: u16, rows: &[(String, Style)], sel: usize| {
            let room = bottom.saturating_sub(y + 4) as usize;
            let first = sel.saturating_sub(room.saturating_sub(1));
            for (k, (s, st)) in rows.iter().enumerate().skip(first).take(room) {
                let mark = if k == sel { "> " } else { "  " };
                let st = if k == sel { st.add_modifier(Modifier::BOLD).fg(AMBER) } else { *st };
                put(buf, y + (k - first) as u16, &format!("{mark}{s}"), st);
            }
            if rows.len() > first + room {
                put(buf, y + room as u16, "  ...", dim);
            }
        };
        match self.open.and_then(|k| self.sets.get(k)) {
            Some(Ok(set)) => {
                put(buf, y, &set.name.to_uppercase(), amber);
                y += 1;
                let mut about = format!("{} cave{}", set.caves.len(), if set.caves.len() == 1 { "" } else { "s" });
                if !set.skipped.is_empty() {
                    about += &format!(", {} not playable here", set.skipped.len());
                }
                if !set.author.is_empty() {
                    about = format!("by {}   {about}", set.author);
                }
                put(buf, y, &about, dim);
                y += 2;
                let mut rows: Vec<(String, Style)> = set.caves.iter().enumerate().map(|(i, c)| (format!("{:>3}  {}{}", i + 1, c.name, if c.intermission { "  (intermission)" } else { "" }), green)).collect();
                rows.extend(set.skipped.iter().map(|(n, why)| (format!("  -  {n}  ({why})"), dim)));
                list(buf, y, &rows, self.cave_sel);
                put(buf, bottom - 2, &format!("LEVEL < {} >   left/right level   Enter play from here   E edit   Esc back", self.level), dim);
            }
            _ => {
                put(buf, y, "OTHER CAVES", amber);
                y += 2;
                if self.sets.is_empty() {
                    put(buf, y, "No cave files yet. Moraen plays BDCFF and GDash .bd files and", green);
                    put(buf, y + 1, "Rocks'n'Diamonds level sets: put them (or folders of them) in", green);
                    put(buf, y + 2, &folder().map_or("the caves folder".into(), |f| f.display().to_string()), amber);
                    put(buf, y + 3, "or name them when you start it: moraen <file or folder>", green);
                    put(buf, y + 5, "Caves you make in the editor are kept there too.", dim);
                } else {
                    let rows: Vec<(String, Style)> = self
                        .sets
                        .iter()
                        .map(|s| match s {
                            Ok(s) => {
                                let by = if s.author.is_empty() { String::new() } else { format!("  by {}", s.author) };
                                (format!("{}{by}   {} cave{}", s.name, s.caves.len(), if s.caves.len() == 1 { "" } else { "s" }), green)
                            }
                            Err((p, _)) => (format!("{}  (cannot be read)", p.file_name().map_or(String::new(), |n| n.to_string_lossy().into_owned())), Style::new().fg(RED)),
                        })
                        .collect();
                    list(buf, y, &rows, self.sel);
                    if let Some(f) = folder() {
                        put(buf, bottom - 3, &format!("cave files are read from {}", f.display()), dim);
                    }
                }
                put(buf, bottom - 2, "up/down choose   Enter open   Esc back", dim);
            }
        }
        if let Some(n) = &self.note {
            put(buf, bottom - 1, n, Style::new().fg(RED));
        }
    }
}
