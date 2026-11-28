//! A pixel font of our own, 3 by 5, and a small pixel sheet that draws into
//! terminal cells with half blocks (two pixels a cell, as the caves are drawn).
//! The HUD uses it at its own size, the title and the results screens at two
//! and three times.

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Color;

pub type Rgb = [u8; 3];

pub const W: i32 = 3;
pub const H: i32 = 5;

/// One letter, five rows of three; `#` is ink. Unknown characters are blank.
pub fn glyph(c: char) -> [&'static str; 5] {
    match c.to_ascii_uppercase() {
        'A' => [".#.", "#.#", "###", "#.#", "#.#"],
        'B' => ["##.", "#.#", "##.", "#.#", "##."],
        'C' => [".##", "#..", "#..", "#..", ".##"],
        'D' => ["##.", "#.#", "#.#", "#.#", "##."],
        'E' => ["###", "#..", "##.", "#..", "###"],
        'F' => ["###", "#..", "##.", "#..", "#.."],
        'G' => [".##", "#..", "#.#", "#.#", ".##"],
        'H' => ["#.#", "#.#", "###", "#.#", "#.#"],
        'I' => ["###", ".#.", ".#.", ".#.", "###"],
        'J' => ["..#", "..#", "..#", "#.#", ".#."],
        'K' => ["#.#", "#.#", "##.", "#.#", "#.#"],
        'L' => ["#..", "#..", "#..", "#..", "###"],
        'M' => ["#.#", "###", "###", "#.#", "#.#"],
        'N' => ["##.", "#.#", "#.#", "#.#", "#.#"],
        'O' => [".#.", "#.#", "#.#", "#.#", ".#."],
        'P' => ["##.", "#.#", "##.", "#..", "#.."],
        'Q' => [".#.", "#.#", "#.#", "##.", ".##"],
        'R' => ["##.", "#.#", "##.", "#.#", "#.#"],
        'S' => [".##", "#..", ".#.", "..#", "##."],
        'T' => ["###", ".#.", ".#.", ".#.", ".#."],
        'U' => ["#.#", "#.#", "#.#", "#.#", "###"],
        'V' => ["#.#", "#.#", "#.#", "#.#", ".#."],
        'W' => ["#.#", "#.#", "###", "###", "#.#"],
        'X' => ["#.#", "#.#", ".#.", "#.#", "#.#"],
        'Y' => ["#.#", "#.#", ".#.", ".#.", ".#."],
        'Z' => ["###", "..#", ".#.", "#..", "###"],
        '0' => ["###", "#.#", "#.#", "#.#", "###"],
        '1' => [".#.", "##.", ".#.", ".#.", "###"],
        '2' => ["##.", "..#", ".#.", "#..", "###"],
        '3' => ["##.", "..#", ".#.", "..#", "##."],
        '4' => ["#.#", "#.#", "###", "..#", "..#"],
        '5' => ["###", "#..", "##.", "..#", "##."],
        '6' => [".##", "#..", "###", "#.#", "###"],
        '7' => ["###", "..#", ".#.", ".#.", ".#."],
        '8' => ["###", "#.#", "###", "#.#", "###"],
        '9' => ["###", "#.#", "###", "..#", "##."],
        '/' => ["..#", "..#", ".#.", "#..", "#.."],
        ':' => ["...", ".#.", "...", ".#.", "..."],
        '.' => ["...", "...", "...", "...", ".#."],
        ',' => ["...", "...", "...", ".#.", "#.."],
        '!' => [".#.", ".#.", ".#.", "...", ".#."],
        '?' => ["##.", "..#", ".#.", "...", ".#."],
        '-' => ["...", "...", "###", "...", "..."],
        '+' => ["...", ".#.", "###", ".#.", "..."],
        '*' => ["...", "#.#", ".#.", "#.#", "..."],
        '\'' => [".#.", ".#.", "...", "...", "..."],
        '<' => ["..#", ".#.", "#..", ".#.", "..#"],
        '>' => ["#..", ".#.", "..#", ".#.", "#.."],
        _ => ["...", "...", "...", "...", "..."],
    }
}

/// How wide `text` is in pixels at `scale`, with a pixel of space between letters.
pub fn width(text: &str, scale: i32) -> i32 {
    let n = text.chars().count() as i32;
    if n == 0 { 0 } else { (n * (W + 1) - 1) * scale }
}

/// A sheet of pixels, `w` by `h`, `None` where nothing is drawn.
pub struct Sheet {
    pub w: i32,
    pub h: i32,
    px: Vec<Option<Rgb>>,
}

impl Sheet {
    pub fn new(w: i32, h: i32) -> Sheet {
        Sheet { w, h, px: vec![None; (w.max(0) * h.max(0)) as usize] }
    }

    pub fn set(&mut self, x: i32, y: i32, c: Rgb) {
        if x >= 0 && y >= 0 && x < self.w && y < self.h {
            self.px[(y * self.w + x) as usize] = Some(c);
        }
    }

    pub fn get(&self, x: i32, y: i32) -> Option<Rgb> {
        if x >= 0 && y >= 0 && x < self.w && y < self.h { self.px[(y * self.w + x) as usize] } else { None }
    }

    pub fn rect(&mut self, x: i32, y: i32, w: i32, h: i32, c: Rgb) {
        for yy in y..y + h {
            for xx in x..x + w {
                self.set(xx, yy, c);
            }
        }
    }

    /// Letters at (`x`, `y`), each pixel `scale` square; `ink(px, py)` colours
    /// a pixel by its place inside the letter (for shading big letters).
    pub fn text(&mut self, x: i32, y: i32, text: &str, scale: i32, ink: impl Fn(i32, i32) -> Rgb) -> i32 {
        let mut cx = x;
        for ch in text.chars() {
            for (row, line) in glyph(ch).iter().enumerate() {
                for (col, b) in line.bytes().enumerate() {
                    if b == b'#' {
                        let c = ink(col as i32 * scale, row as i32 * scale);
                        self.rect(cx + col as i32 * scale, y + row as i32 * scale, scale, scale, c);
                    }
                }
            }
            cx += (W + 1) * scale;
        }
        cx - scale
    }

    /// Draw into the buffer with its top-left at cell (`x`, `y`); pixels left
    /// empty keep what the cell already shows (its background).
    pub fn blit(&self, x: u16, y: u16, clip: Rect, buf: &mut Buffer) {
        for cy in 0..(self.h + 1) / 2 {
            for cx in 0..self.w {
                let (bx, by) = (x as i32 + cx, y as i32 + cy);
                if bx < clip.x as i32 || by < clip.y as i32 || bx >= (clip.x + clip.width) as i32 || by >= (clip.y + clip.height) as i32 {
                    continue;
                }
                let (top, bot) = (self.get(cx, cy * 2), self.get(cx, cy * 2 + 1));
                if top.is_none() && bot.is_none() {
                    continue;
                }
                let cell = &mut buf[(bx as u16, by as u16)];
                let under = match cell.bg {
                    Color::Rgb(r, g, b) => [r, g, b],
                    _ => [0, 0, 0],
                };
                let (t, b) = (top.unwrap_or(under), bot.unwrap_or(under));
                cell.set_symbol("▀");
                cell.set_fg(Color::Rgb(t[0], t[1], t[2]));
                cell.set_bg(Color::Rgb(b[0], b[1], b[2]));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_glyph_is_three_by_five() {
        for c in ('A'..='Z').chain('0'..='9').chain("/:.,!?-+*'<> ".chars()) {
            let g = glyph(c);
            assert!(g.iter().all(|r| r.len() == 3), "{c:?}");
        }
        assert_eq!(width("AB", 1), 7);
        assert_eq!(width("AB", 2), 14);
    }

    #[test]
    fn a_sheet_blits_half_blocks() {
        let mut s = Sheet::new(4, 5);
        let end = s.text(0, 0, "1", 1, |_, _| [255, 0, 0]);
        assert_eq!(end, 3);
        let area = Rect::new(0, 0, 4, 3);
        let mut buf = Buffer::empty(area);
        s.blit(0, 0, area, &mut buf);
        // "1" has its stem in the middle column: ink on top and bottom of row 0
        assert_eq!(buf[(1, 0)].symbol(), "▀");
        assert_eq!(buf[(1, 0)].fg, Color::Rgb(255, 0, 0));
        assert_eq!(buf[(3, 0)].symbol(), " ");
    }
}
