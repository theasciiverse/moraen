//! Controls, after uXo's: keyboard (WASD or arrows, Space or Enter to snap) and every
//! gamepad (stick or d-pad to move, any face button to snap). With one digger every
//! control drives it.
//!
//! Two diggers (co-op) share the keyboard: the first digs with WASD (Shift, or Space,
//! to snap), the second with the arrows (Shift, or Enter, to snap). Gamepads take
//! seats too: one pad drives the second digger, beside the keyboard's first; with two
//! or more, the first pad to speak is the first digger and the next the second.
//!
//! The cave reads input once per tick, as the original did, but a press is latched
//! until the next tick reads it, so a tap shorter than a tick still moves one cell.
//!
//! Snap is Shift with a direction (Shift+arrows, or capital WASD), which works in any
//! terminal. Space or Enter held works too with the kitty keyboard protocol; without
//! it a terminal only repeats the last key held, so Space instead arms one snap for
//! the next direction.
//!
//! gilrs counts any device with buttons and two axes as a gamepad, so only devices
//! that matched SDL's controller database are used; `MORAEN_ANY_PAD=1` takes all.

use crate::engine::{Cmd, Dir};
use log::{debug, info};
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use std::time::{Duration, Instant};

/// Without release events: a key's events closer together than this are OS
/// repeats of one held key (they come every 30 to 50 ms); anything slower is a
/// fresh tap, latched for exactly one step ...
const REPEAT_GAP: Duration = Duration::from_millis(100);
/// ... and while its repeats keep coming it counts as held this long after the last
/// one. So a tap never walks two cells; holding stutters for the OS's first repeat
/// delay instead (the kitty protocol has real releases and no stutter).
const HOLD_REPEAT: Duration = Duration::from_millis(120);
/// How long an armed snap (Space without the kitty protocol) waits for a direction.
const SNAP_ARMED: Duration = Duration::from_millis(600);
const STICK_DEADZONE: f32 = 0.4;

const DIRS: [Dir; 4] = [Dir::Up, Dir::Down, Dir::Left, Dir::Right];

#[derive(Clone, Copy, Default, Debug)]
struct Key {
    down: bool,
    last: Option<Instant>,
    repeats: u32,
    /// Pressed since the cave last read it.
    latched: bool,
    shift: bool,
}

impl Key {
    fn held(&self, exact: bool, now: Instant) -> bool {
        if exact {
            return self.down;
        }
        let Some(last) = self.last else { return false };
        self.repeats > 0 && now.duration_since(last) <= HOLD_REPEAT
    }
}

/// One gamepad's state.
#[derive(Clone, Copy, Default, Debug)]
struct Pad {
    /// gilrs' id for it, as a number.
    id: usize,
    dirs: [bool; 4],
    latched: [bool; 4],
    snap: bool,
    snap_latched: bool,
    stick: (f32, f32),
}

/// One digger's keys: up, down, left, right, and its snap.
#[derive(Clone, Copy, Default, Debug)]
struct Seat {
    keys: [Key; 4],
    snap_down: bool,
    snap_armed: Option<Instant>,
}

/// Which seat (digger) a pad drives: with one digger, the only one; with two,
/// a lone pad takes the second (the keyboard has the first), and two or more
/// share out in the order they first spoke.
pub fn pad_seat(order: usize, pads: usize, coop: bool) -> usize {
    match (coop, pads) {
        (false, _) => 0,
        (true, 1) => 1,
        (true, _) => order % 2,
    }
}

pub struct Input {
    exact: bool,
    /// Two diggers: WASD and the arrows drive one each, and pads take seats.
    pub coop: bool,
    /// WASD and Space; the arrows and Enter.
    seats: [Seat; 2],
    pads: Vec<Pad>,
    /// The stick pushed out of its dead zone, for menus.
    stick_latched: Option<usize>,
    /// Space or Enter (or a pad's face button) pressed since a menu last looked.
    confirm: bool,
    /// Any press at all this frame (to end a cave after dying, skip a card).
    pub pressed: bool,
    pub quit: bool,
    pub back: bool,
    pub pause: bool,
    /// Zoom steps asked for (`+` in, `-` out), and `0` for automatic.
    pub zoom: i32,
    pub zoom_auto: bool,
    /// `G`: switch between character and half-block graphics.
    pub toggle_gfx: bool,
    /// `M`: sound on and off; `N`: music on and off.
    pub mute: bool,
    pub music: bool,
    /// `E`: edit the chosen cave (in the other caves' list).
    pub edit: bool,
    #[cfg(feature = "gamepad")]
    gilrs: Option<gilrs::Gilrs>,
}

/// A movement key: its seat (0 WASD, 1 the arrows) and direction.
fn key_dir(code: KeyCode) -> Option<(usize, usize)> {
    match code {
        KeyCode::Char('w' | 'W') => Some((0, 0)),
        KeyCode::Char('s' | 'S') => Some((0, 1)),
        KeyCode::Char('a' | 'A') => Some((0, 2)),
        KeyCode::Char('d' | 'D') => Some((0, 3)),
        KeyCode::Up => Some((1, 0)),
        KeyCode::Down => Some((1, 1)),
        KeyCode::Left => Some((1, 2)),
        KeyCode::Right => Some((1, 3)),
        _ => None,
    }
}

#[cfg(feature = "gamepad")]
fn usable_pad(p: &gilrs::Gamepad) -> bool {
    p.mapping_source() == gilrs::MappingSource::SdlMappings || std::env::var("MORAEN_ANY_PAD").is_ok_and(|v| v == "1")
}

impl Input {
    pub fn new(exact: bool) -> Input {
        #[cfg(feature = "gamepad")]
        let gilrs = match gilrs::Gilrs::new() {
            Ok(g) => {
                let all: Vec<_> = g.gamepads().map(|(_, p)| (p.name().to_string(), usable_pad(&p))).collect();
                info!("gamepads at start (name, used): {all:?}");
                Some(g)
            }
            Err(e) => {
                log::warn!("gamepad support unavailable: {e}");
                None
            }
        };
        Input {
            exact,
            coop: false,
            seats: Default::default(),
            pads: Vec::new(),
            stick_latched: None,
            confirm: false,
            pressed: false,
            quit: false,
            back: false,
            pause: false,
            zoom: 0,
            zoom_auto: false,
            toggle_gfx: false,
            mute: false,
            music: false,
            edit: false,
            #[cfg(feature = "gamepad")]
            gilrs,
        }
    }

    pub fn on_key(&mut self, k: KeyEvent, now: Instant) {
        debug!("key {:?} {:?} {:?}", k.code, k.kind, k.modifiers);
        let down = k.kind != KeyEventKind::Release;
        let press = k.kind == KeyEventKind::Press;
        if k.modifiers.contains(KeyModifiers::CONTROL) && k.code == KeyCode::Char('c') {
            self.quit = true;
            return;
        }
        if let Some((seat, d)) = key_dir(k.code) {
            let shift = k.modifiers.contains(KeyModifiers::SHIFT) || matches!(k.code, KeyCode::Char(c) if c.is_ascii_uppercase());
            let exact = self.exact;
            let keys = &mut self.seats[seat].keys;
            let key = &mut keys[d];
            if exact {
                if press {
                    key.latched = true;
                }
                key.down = down;
                key.shift = shift;
            } else {
                let fresh = key.last.is_none_or(|l| now.duration_since(l) > REPEAT_GAP);
                key.repeats = if fresh { 0 } else { key.repeats + 1 };
                key.last = Some(now);
                key.shift = shift;
                if fresh {
                    key.latched = true;
                }
                // a press the other way ends this one at once
                keys[d ^ 1] = Key::default();
            }
            if press {
                self.pressed = true;
            }
            return;
        }
        match k.code {
            KeyCode::Char(' ') | KeyCode::Enter => {
                let seat = &mut self.seats[usize::from(k.code == KeyCode::Enter)];
                if self.exact {
                    seat.snap_down = down;
                }
                if press {
                    seat.snap_armed = Some(now);
                    self.pressed = true;
                    self.confirm = true;
                }
            }
            KeyCode::Esc if press => self.back = true,
            KeyCode::Char('p' | 'P') if press => self.pause = true,
            KeyCode::Char('+' | '=') if press => self.zoom += 1,
            KeyCode::Char('-') if press => self.zoom -= 1,
            KeyCode::Char('0') if press => self.zoom_auto = true,
            KeyCode::Char('g' | 'G') if press => self.toggle_gfx = true,
            KeyCode::Char('m' | 'M') if press => self.mute = true,
            KeyCode::Char('n' | 'N') if press => self.music = true,
            KeyCode::Char('e' | 'E') if press => self.edit = true,
            _ => {}
        }
    }

    /// The pad with this id, added at the end the first time it speaks.
    fn pad(&mut self, id: usize) -> &mut Pad {
        let at = match self.pads.iter().position(|p| p.id == id) {
            Some(i) => i,
            None => {
                self.pads.push(Pad { id, ..Pad::default() });
                info!("pad {id} takes place {}", self.pads.len());
                self.pads.len() - 1
            }
        };
        &mut self.pads[at]
    }

    /// A pad button, by its d-pad direction (0 to 3) or as a face button (`None`).
    /// Split out of `poll_pads` so the seats can be tried without a pad.
    fn pad_button(&mut self, id: usize, dir: Option<usize>, down: bool) {
        let p = self.pad(id);
        match dir {
            Some(d) => {
                p.dirs[d] = down;
                p.latched[d] |= down;
            }
            None => {
                p.snap = down;
                p.snap_latched |= down;
            }
        }
        if down {
            self.pressed = true;
            if dir.is_none() {
                self.confirm = true;
            }
        }
    }

    /// A pad's left stick moved (screen up is negative).
    fn pad_stick(&mut self, id: usize, s: (f32, f32)) {
        let p = self.pad(id);
        let was = p.stick.0.hypot(p.stick.1) >= STICK_DEADZONE;
        p.stick = s;
        let is = s.0.hypot(s.1) >= STICK_DEADZONE;
        if is != was {
            debug!("pad {id} stick {:.2},{:.2}", s.0, s.1);
        }
        if is && !was {
            self.pressed = true;
            self.stick_latched = Some(if s.0.abs() >= s.1.abs() {
                if s.0 < 0.0 { 2 } else { 3 }
            } else if s.1 < 0.0 {
                0
            } else {
                1
            });
        }
    }

    /// Drain gamepad events (call once per frame).
    pub fn poll_pads(&mut self) {
        #[cfg(feature = "gamepad")]
        {
            use gilrs::{Axis, Button, EventType};
            let mut events = Vec::new();
            {
                let Some(g) = &mut self.gilrs else { return };
                while let Some(ev) = g.next_event() {
                    let pad = g.gamepad(ev.id);
                    if !usable_pad(&pad) {
                        continue;
                    }
                    let id: usize = ev.id.into();
                    let stick = |pad: &gilrs::Gamepad| {
                        let axis = |a: Axis| pad.axis_data(a).map_or(0.0, |d| d.value());
                        // stick up is positive; screen up is negative
                        (axis(Axis::LeftStickX), -axis(Axis::LeftStickY))
                    };
                    events.push((id, pad.name().to_string(), ev.event, stick(&pad)));
                }
            }
            for (id, name, event, stick) in events {
                let dpad = |b: Button| match b {
                    Button::DPadUp => Some(Some(0)),
                    Button::DPadDown => Some(Some(1)),
                    Button::DPadLeft => Some(Some(2)),
                    Button::DPadRight => Some(Some(3)),
                    Button::South | Button::East | Button::West | Button::North => Some(None),
                    _ => None,
                };
                match event {
                    EventType::Connected => info!("pad {id} connected: {name}"),
                    EventType::Disconnected => {
                        info!("pad {id} disconnected: {name}");
                        self.pads.retain(|p| p.id != id);
                    }
                    EventType::ButtonPressed(b, _) => {
                        debug!("pad {id} press {b:?}");
                        match b {
                            Button::Start => {
                                self.pressed = true;
                                self.pause = true;
                            }
                            Button::Select => {
                                self.pressed = true;
                                self.back = true;
                            }
                            _ => match dpad(b) {
                                Some(d) => self.pad_button(id, d, true),
                                None => self.pressed = true,
                            },
                        }
                    }
                    EventType::ButtonReleased(b, _) => {
                        debug!("pad {id} release {b:?}");
                        if let Some(d) = dpad(b) {
                            self.pad_button(id, d, false);
                        }
                    }
                    EventType::AxisChanged(Axis::LeftStickX | Axis::LeftStickY, ..) => self.pad_stick(id, stick),
                    _ => {}
                }
            }
        }
    }

    /// For menus: a fresh direction press (one per press, not per repeat) and
    /// whether Space, Enter or a face button was pressed. Clears the latches.
    pub fn take_menu(&mut self) -> (Option<Dir>, bool) {
        let mut dir = None;
        for d in 0..4 {
            for seat in &mut self.seats {
                if seat.keys[d].latched {
                    dir = Some(DIRS[d]);
                }
                seat.keys[d].latched = false;
            }
            for p in &mut self.pads {
                if p.latched[d] {
                    dir = Some(DIRS[d]);
                }
                p.latched[d] = false;
            }
            if self.stick_latched == Some(d) {
                dir = Some(DIRS[d]);
            }
        }
        self.stick_latched = None;
        for p in &mut self.pads {
            p.snap_latched = false;
        }
        for seat in &mut self.seats {
            seat.snap_armed = None;
        }
        (dir, std::mem::take(&mut self.confirm))
    }

    /// Read the controls for one tick of the cave (the first digger's), and clear
    /// the latches.
    #[cfg(test)]
    pub fn take_cmd(&mut self, now: Instant) -> Cmd {
        self.take_cmds(now)[0]
    }

    /// Read both diggers' controls for one tick, and clear the latches. With one
    /// digger every control is its, and the second command is empty.
    pub fn take_cmds(&mut self, now: Instant) -> [Cmd; 2] {
        let coop = self.coop;
        let seat_of = |s: usize| if coop { s } else { 0 };
        let mut held = [[false; 4]; 2];
        let mut shift = [false; 2];
        let mut snap = [false; 2];
        for s in 0..2 {
            let to = seat_of(s);
            let exact = self.exact;
            let seat = &mut self.seats[s];
            for d in 0..4 {
                let k = &mut seat.keys[d];
                if k.held(exact, now) || k.latched {
                    held[to][d] = true;
                    shift[to] |= k.shift;
                }
                k.latched = false;
            }
            let armed = seat.snap_armed.is_some_and(|t| now.duration_since(t) <= SNAP_ARMED);
            snap[to] |= seat.snap_down || (!exact && armed);
        }
        let n = self.pads.len();
        for (order, p) in self.pads.iter_mut().enumerate() {
            let to = pad_seat(order, n, coop);
            for d in 0..4 {
                if p.dirs[d] || p.latched[d] {
                    held[to][d] = true;
                }
                p.latched[d] = false;
            }
            let (x, y) = p.stick;
            if x.hypot(y) >= STICK_DEADZONE {
                // the stick's diagonals hand the move to whichever axis leans further
                if x.abs() >= y.abs() {
                    held[to][if x < 0.0 { 2 } else { 3 }] = true;
                } else {
                    held[to][if y < 0.0 { 0 } else { 1 }] = true;
                }
            }
            snap[to] |= p.snap || p.snap_latched;
            p.snap_latched = false;
        }
        let mut cmds = [Cmd::default(); 2];
        for (to, cmd) in cmds.iter_mut().enumerate() {
            let h = held[to];
            // the 1984 joystick rule: on a diagonal the horizontal wins
            let dir = if h[2] != h[3] {
                Some(if h[2] { DIRS[2] } else { DIRS[3] })
            } else if h[0] != h[1] {
                Some(if h[0] { DIRS[0] } else { DIRS[1] })
            } else {
                None
            };
            *cmd = Cmd { dir, snap: shift[to] || snap[to] };
        }
        // an armed snap is spent by the move it was for
        if !self.exact {
            for s in 0..2 {
                if cmds[seat_of(s)].dir.is_some() {
                    self.seats[s].snap_armed = None;
                }
            }
        }
        cmds
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::crossterm::event::KeyEventState;

    fn key(code: KeyCode, mods: KeyModifiers) -> KeyEvent {
        KeyEvent { code, modifiers: mods, kind: KeyEventKind::Press, state: KeyEventState::NONE }
    }

    #[test]
    fn one_digger_takes_every_control() {
        let mut i = Input::new(false);
        let now = Instant::now();
        i.on_key(key(KeyCode::Left, KeyModifiers::NONE), now);
        assert_eq!(i.take_cmds(now), [Cmd { dir: Some(Dir::Left), snap: false }, Cmd::default()]);
        i.on_key(key(KeyCode::Char('d'), KeyModifiers::NONE), now + Duration::from_millis(300));
        assert_eq!(i.take_cmd(now + Duration::from_millis(300)).dir, Some(Dir::Right));
        // a lone pad drives it too
        i.pad_button(7, Some(1), true);
        assert_eq!(i.take_cmds(now + Duration::from_millis(600))[0].dir, Some(Dir::Down));
    }

    #[test]
    fn two_diggers_share_the_keyboard() {
        let mut i = Input::new(false);
        i.coop = true;
        let now = Instant::now();
        i.on_key(key(KeyCode::Char('A'), KeyModifiers::SHIFT), now);
        i.on_key(key(KeyCode::Down, KeyModifiers::NONE), now);
        let [a, b] = i.take_cmds(now);
        assert_eq!(a, Cmd { dir: Some(Dir::Left), snap: true }, "WASD, Shift snaps");
        assert_eq!(b, Cmd { dir: Some(Dir::Down), snap: false }, "the arrows");
        // Enter arms the second digger's snap, Space the first's
        let later = now + Duration::from_millis(300);
        i.on_key(key(KeyCode::Enter, KeyModifiers::NONE), later);
        i.on_key(key(KeyCode::Right, KeyModifiers::NONE), later);
        i.on_key(key(KeyCode::Char('w'), KeyModifiers::NONE), later);
        let [a, b] = i.take_cmds(later);
        assert_eq!(a, Cmd { dir: Some(Dir::Up), snap: false });
        assert_eq!(b, Cmd { dir: Some(Dir::Right), snap: true });
    }

    #[test]
    fn pads_take_seats() {
        assert_eq!((pad_seat(0, 1, false), pad_seat(0, 1, true)), (0, 1), "a lone pad: the second digger beside the keyboard");
        assert_eq!((pad_seat(0, 2, true), pad_seat(1, 2, true)), (0, 1));
        let mut i = Input::new(false);
        i.coop = true;
        let now = Instant::now();
        i.pad_button(3, Some(2), true);
        assert_eq!(i.take_cmds(now)[1].dir, Some(Dir::Left), "one pad drives the second");
        i.pad_button(3, Some(2), false);
        i.pad_stick(9, (0.0, 0.9));
        i.pad_button(3, None, true);
        let [a, b] = i.take_cmds(now);
        assert_eq!(a, Cmd { dir: None, snap: true }, "two pads: the first to speak is the first digger");
        assert_eq!(b, Cmd { dir: Some(Dir::Down), snap: false });
    }
}
