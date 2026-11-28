//! Sound, all of it synthesised here: Moraen ships no audio files (the way
//! Braillestorm, Brickspire and SIGPIPE make theirs).
//!
//! - Effects are rendered once at start-up into sample buffers, one per
//!   `Sfx`; the cave's events pick them (`sfx_for`).
//! - The same effect again within a few milliseconds is skipped, so a
//!   landslide of twenty boulders is a rumble, not twenty thuds on top of
//!   each other.
//! - The music (`music.rs`) plays under it all and is steered every frame:
//!   the title tune, the cave's own hum (the magic wall's ring, the amoeba's
//!   bubbling, the thaw's pulse in the last seconds), and the end of a game.
//!
//! Without an audio device, with `--mute`, or with M pressed, every call does
//! nothing.

use crate::engine::Event;
use crate::music::{self, Ctrl};
use rodio::MixerDeviceSink;
use rodio::buffer::SamplesBuffer;
use std::f32::consts::TAU;
use std::num::NonZero;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const SR: u32 = 44_100;
const SRF: f32 = SR as f32;

/// Effects, in the bank's order.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Sfx {
    /// Dirt dug away: a short crunch.
    Dig,
    /// A gem picked up; `Gem` past the quota sparkles more.
    Gem,
    GemExtra,
    /// A boulder pushed: stone on stone.
    Push,
    /// A boulder landing: a dull thud.
    Thud,
    /// A gem landing: a glassy tink.
    Tink,
    Boom,
    /// The inbox opens and the hero gathers.
    Spark,
    Born,
    /// The old hall doors open (the exit).
    Doors,
    /// The rune-stone (magic wall) wakes, a stone passes through it, it falls silent.
    RuneOn,
    RunePass,
    RuneOff,
    /// The amoeba turns to stone, or to gems.
    Petrify,
    Shimmer,
    /// One of the last ten seconds.
    Tick,
    TrollWake,
    TrollThrow,
    TrollFreeze,
    Oof,
    /// A frost wall grows a cell: an icy crackle.
    Frost,
    /// A stone sinks through mire: a gloop.
    Sank,
    /// A rune key taken: a little chime; a rune door opening: stone grinding.
    Key,
    RuneDoor,
    /// A lever pulled: a clunk; the lodestone turning the fall: a low hum.
    Lever,
    Lodestone,
    /// The cave scrolling up a line: a soft carriage feed; the cursor typing.
    Feed,
    Type,
    Died,
    TimeUp,
    /// Out through the doors.
    Out,
    /// A second of leftover time counted into the score.
    Bonus,
    ExtraLife,
    MenuMove,
    MenuGo,
    GameOver,
}

pub const ALL_SFX: [Sfx; 36] = [
    Sfx::Frost,
    Sfx::Sank,
    Sfx::Key,
    Sfx::RuneDoor,
    Sfx::Lever,
    Sfx::Lodestone,
    Sfx::Feed,
    Sfx::Type,
    Sfx::Dig,
    Sfx::Gem,
    Sfx::GemExtra,
    Sfx::Push,
    Sfx::Thud,
    Sfx::Tink,
    Sfx::Boom,
    Sfx::Spark,
    Sfx::Born,
    Sfx::Doors,
    Sfx::RuneOn,
    Sfx::RunePass,
    Sfx::RuneOff,
    Sfx::Petrify,
    Sfx::Shimmer,
    Sfx::Tick,
    Sfx::TrollWake,
    Sfx::TrollThrow,
    Sfx::TrollFreeze,
    Sfx::Oof,
    Sfx::Died,
    Sfx::TimeUp,
    Sfx::Out,
    Sfx::Bonus,
    Sfx::ExtraLife,
    Sfx::MenuMove,
    Sfx::MenuGo,
    Sfx::GameOver,
];

pub struct Audio {
    // the sink must outlive everything playing on its mixer
    sink: Option<MixerDeviceSink>,
    bank: Vec<SamplesBuffer>,
    pub muted: bool,
    /// Effects without the music.
    pub no_music: bool,
    music: Arc<Mutex<Ctrl>>,
    last: [Option<Instant>; ALL_SFX.len()],
}

impl Audio {
    /// Open the default output; without one, a silent `Audio`.
    pub fn new(muted: bool, no_music: bool) -> Audio {
        let sink = if muted {
            None
        } else {
            match rodio::DeviceSinkBuilder::open_default_sink() {
                Ok(mut s) => {
                    s.log_on_drop(false);
                    Some(s)
                }
                Err(e) => {
                    log::warn!("no audio: {e}");
                    None
                }
            }
        };
        let bank = if sink.is_some() { ALL_SFX.iter().map(|&s| buffer(render_sfx(s))).collect() } else { Vec::new() };
        let music = music::shared();
        if let Some(s) = &sink {
            s.mixer().add(rodio::Source::amplify(music::Band::new(music.clone()), 0.6));
        }
        log::info!("audio {}", if sink.is_some() { "on" } else { "off" });
        Audio { sink, bank, muted, no_music, music, last: [None; ALL_SFX.len()] }
    }

    /// A silent `Audio` for tests.
    #[cfg(test)]
    pub fn silent() -> Audio {
        Audio { sink: None, bank: Vec::new(), muted: true, no_music: true, music: music::shared(), last: [None; ALL_SFX.len()] }
    }

    /// Steer the music for this frame.
    pub fn music(&mut self, mut ctrl: Ctrl) {
        ctrl.muted = self.muted || self.no_music;
        if let Ok(mut c) = self.music.lock() {
            *c = ctrl;
        }
    }

    pub fn toggle_mute(&mut self) {
        self.muted = !self.muted;
        log::info!("sound {}", if self.muted { "off" } else { "on" });
    }

    pub fn toggle_music(&mut self) {
        self.no_music = !self.no_music;
        log::info!("music {}", if self.no_music { "off" } else { "on" });
    }

    pub fn play(&mut self, sfx: Sfx) {
        if self.muted || self.sink.is_none() {
            return;
        }
        let i = ALL_SFX.iter().position(|&s| s == sfx).unwrap_or(0);
        let gap = match sfx {
            Sfx::Thud | Sfx::Tink | Sfx::Dig | Sfx::Frost | Sfx::Type => 45,
            Sfx::Boom => 90,
            Sfx::RunePass => 60,
            _ => 25,
        };
        let now = Instant::now();
        if self.last[i].is_some_and(|t| now.duration_since(t) < Duration::from_millis(gap)) {
            return;
        }
        self.last[i] = Some(now);
        if let Some(sink) = &self.sink {
            sink.mixer().add(self.bank[i].clone());
        }
    }
}

/// Which effect an engine event makes, if any.
pub fn sfx_for(e: Event, extra: bool) -> Option<Sfx> {
    Some(match e {
        Event::Hatched => Sfx::Spark,
        Event::Born => Sfx::Born,
        Event::Dig => Sfx::Dig,
        Event::Collect => {
            if extra {
                Sfx::GemExtra
            } else {
                Sfx::Gem
            }
        }
        Event::ExitOpened => Sfx::Doors,
        Event::Push => Sfx::Push,
        Event::BoulderStart => return None,
        Event::BoulderLand => Sfx::Thud,
        Event::DiamondLand => Sfx::Tink,
        Event::Explosion => Sfx::Boom,
        Event::MagicActivated => Sfx::RuneOn,
        Event::MagicExpired => Sfx::RuneOff,
        Event::MagicPass => Sfx::RunePass,
        Event::AmoebaToBoulders => Sfx::Petrify,
        Event::AmoebaToDiamonds => Sfx::Shimmer,
        Event::TimePing => Sfx::Tick,
        Event::TrollWoke => Sfx::TrollWake,
        Event::TrollThrew => Sfx::TrollThrow,
        Event::TrollFroze => Sfx::TrollFreeze,
        Event::TrollCrushed => Sfx::Oof,
        Event::Frost => Sfx::Frost,
        Event::Sank => Sfx::Sank,
        Event::Key => Sfx::Key,
        Event::DoorOpened => Sfx::RuneDoor,
        Event::FlowTurned => Sfx::Lever,
        Event::GravityTurned => Sfx::Lodestone,
        Event::Scrolled => Sfx::Feed,
        Event::Typed => Sfx::Type,
        Event::CarriageReturn => return None,
        // one digger out or lost while the other digs on: the same sounds
        Event::HeroOut => Sfx::Out,
        Event::HeroLost => Sfx::Died,
        Event::Died => Sfx::Died,
        Event::Won => Sfx::Out,
        Event::TimeUp => Sfx::TimeUp,
    })
}

fn buffer(samples: Vec<f32>) -> SamplesBuffer {
    SamplesBuffer::new(NonZero::new(1).unwrap(), NonZero::new(SR).unwrap(), samples)
}

// ------------------------------------------------------------------ helpers

struct Noise(u32);

impl Noise {
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 as f32 / u32::MAX as f32) * 2.0 - 1.0
    }
}

pub fn midi(n: f32) -> f32 {
    440.0 * 2f32.powf((n - 69.0) / 12.0)
}

fn sine(ph: f32) -> f32 {
    (ph * TAU).sin()
}

fn square(ph: f32) -> f32 {
    if ph - ph.floor() < 0.5 { 1.0 } else { -1.0 }
}

fn tri(ph: f32) -> f32 {
    let p = ph - ph.floor();
    4.0 * (p - 0.5).abs() - 1.0
}

fn saw(ph: f32) -> f32 {
    2.0 * (ph - ph.floor()) - 1.0
}

/// `dur` seconds of samples from `f(t, noise)`.
fn synth(dur: f32, seed: u32, mut f: impl FnMut(f32, &mut Noise) -> f32) -> Vec<f32> {
    let mut n = Noise(seed);
    (0..(dur * SRF) as usize).map(|i| f(i as f32 / SRF, &mut n)).collect()
}

/// A little tune: (midi note, seconds) on `wave`, with a soft attack; 0 is a rest.
fn tune(notes: &[(f32, f32)], gain: f32, wave: fn(f32) -> f32) -> Vec<f32> {
    let mut out = Vec::new();
    let mut ph = 0.0f32;
    let mut lp = 0.0f32;
    for &(n, d) in notes {
        let len = (d * SRF) as usize;
        for i in 0..len {
            let t = i as f32 / SRF;
            if n > 0.0 {
                ph += midi(n) / SRF;
            }
            let env = (t / 0.006).min(1.0) * ((d - t) / 0.03).clamp(0.0, 1.0);
            let x = if n > 0.0 { wave(ph) * env } else { 0.0 };
            lp += (x - lp) * 0.3;
            out.push(lp * gain);
        }
    }
    out
}

/// A struck bell or gem: a few partials ringing down.
fn bell(f: f32, dur: f32, decay: f32, gain: f32) -> Vec<f32> {
    synth(dur, 3, |t, _| {
        let env = (t / 0.002).min(1.0) * (-t * decay).exp();
        ((TAU * f * t).sin() + (TAU * 2.76 * f * t).sin() * 0.35 + (TAU * 5.4 * f * t).sin() * 0.12) * env * gain
    })
}

/// Several sounds played together.
fn chord(parts: &[Vec<f32>]) -> Vec<f32> {
    let len = parts.iter().map(Vec::len).max().unwrap_or(0);
    (0..len).map(|i| parts.iter().map(|p| p.get(i).copied().unwrap_or(0.0)).sum()).collect()
}

/// `b` starting `at` seconds into `a`.
fn after(a: Vec<f32>, at: f32, b: Vec<f32>) -> Vec<f32> {
    let off = (at * SRF) as usize;
    let mut out = a;
    if out.len() < off + b.len() {
        out.resize(off + b.len(), 0.0);
    }
    for (i, x) in b.into_iter().enumerate() {
        out[off + i] += x;
    }
    out
}

/// Noise through a low-pass whose cutoff sweeps from `from` to `to` Hz.
fn rumble(dur: f32, from: f32, to: f32, gain: f32, seed: u32) -> Vec<f32> {
    let mut n = Noise(seed);
    let mut lp = 0.0f32;
    let mut lp2 = 0.0f32;
    (0..(dur * SRF) as usize)
        .map(|i| {
            let t = i as f32 / SRF;
            let k = t / dur;
            let c = (TAU * (from + (to - from) * k) / SRF).min(0.9);
            lp += (n.next() - lp) * c;
            lp2 += (lp - lp2) * c;
            lp2 * (t / 0.003).min(1.0) * (1.0 - k).powf(1.5) * gain
        })
        .collect()
}

/// A pitch gliding from `from` to `to` Hz on `wave`, fading out.
fn glide(dur: f32, from: f32, to: f32, gain: f32, wave: fn(f32) -> f32) -> Vec<f32> {
    let mut ph = 0.0f32;
    synth(dur, 1, |t, _| {
        let k = t / dur;
        ph += from * (to / from).powf(k) / SRF;
        wave(ph) * (t / 0.003).min(1.0) * (1.0 - k) * gain
    })
}

/// A voice-ish "oo": a low buzz through two formant resonances.
fn vowel(dur: f32, from: f32, to: f32, gain: f32) -> Vec<f32> {
    let mut ph = 0.0f32;
    let (mut b1, mut b2) = (Reso::new(320.0, 0.06), Reso::new(800.0, 0.08));
    let v = synth(dur, 5, |t, _| {
        let k = t / dur;
        ph += (from + (to - from) * k) / SRF;
        let src = saw(ph);
        let env = (t / 0.02).min(1.0) * (1.0 - k).powf(0.7);
        (b1.run(src) + b2.run(src) * 0.5) * env
    });
    // the resonators' gain depends on the pitch, so set the loudness by the peak
    let peak = v.iter().fold(1e-6f32, |m, x| m.max(x.abs()));
    v.into_iter().map(|x| x / peak * gain * 0.5).collect()
}

/// A two-pole resonator at `f` Hz.
struct Reso {
    a1: f32,
    a2: f32,
    g: f32,
    y1: f32,
    y2: f32,
}

impl Reso {
    fn new(f: f32, bw: f32) -> Reso {
        let r = 1.0 - bw;
        Reso { a1: 2.0 * r * (TAU * f / SRF).cos(), a2: -r * r, g: 1.0 - r, y1: 0.0, y2: 0.0 }
    }

    fn run(&mut self, x: f32) -> f32 {
        let y = self.g * x + self.a1 * self.y1 + self.a2 * self.y2;
        self.y2 = self.y1;
        self.y1 = y;
        y
    }
}

pub fn render_sfx(s: Sfx) -> Vec<f32> {
    match s {
        // dirt: a short gritty scrape, low so it never tires the ear
        Sfx::Dig => synth(0.06, 7, {
            let mut lp = 0.0f32;
            move |t, n| {
                lp += (n.next() - lp) * 0.25;
                lp * (t / 0.004).min(1.0) * (1.0 - t / 0.06).powi(2) * 0.22
            }
        }),
        // a gem: two bright bells a fifth apart
        Sfx::Gem => chord(&[bell(1568.0, 0.35, 14.0, 0.1), after(Vec::new(), 0.045, bell(2349.0, 0.3, 16.0, 0.07))]),
        Sfx::GemExtra => chord(&[bell(2093.0, 0.35, 13.0, 0.09), after(Vec::new(), 0.04, bell(3136.0, 0.3, 15.0, 0.06)), after(Vec::new(), 0.08, bell(4186.0, 0.25, 18.0, 0.04))]),
        // stone dragged on stone
        Sfx::Push => synth(0.16, 11, {
            let mut lp = 0.0f32;
            move |t, n| {
                lp += (n.next() - lp) * 0.08;
                let wob = 1.0 + 0.5 * (TAU * 30.0 * t).sin();
                lp * wob * (t / 0.02).min(1.0) * (1.0 - t / 0.16) * 0.5
            }
        }),
        // a boulder lands: a deep knock and dust
        Sfx::Thud => chord(&[glide(0.14, 140.0, 55.0, 0.35, sine), rumble(0.1, 1200.0, 200.0, 0.3, 13)]),
        // a gem lands: glassy
        Sfx::Tink => bell(2637.0, 0.12, 30.0, 0.06),
        // an explosion: a crack, then a long low roll
        Sfx::Boom => {
            let crack = synth(0.06, 29, |t, n| n.next() * (-t * 50.0).exp() * 0.45);
            chord(&[crack, rumble(1.1, 2200.0, 50.0, 1.0, 31), glide(0.8, 110.0, 32.0, 0.35, sine)])
        }
        // the inbox: a spark gathering
        Sfx::Spark => glide(0.3, 400.0, 1800.0, 0.05, tri),
        Sfx::Born => chord(&[tune(&[(74.0, 0.07), (81.0, 0.07), (86.0, 0.18)], 0.1, tri), glide(0.3, 900.0, 2700.0, 0.025, sine)]),
        // the old hall doors: a low grinding swing and a horn call
        Sfx::Doors => chord(&[rumble(1.0, 300.0, 120.0, 0.6, 37), after(tune(&[(50.0, 0.2), (57.0, 0.2), (62.0, 0.6)], 0.16, saw), 0.15, tune(&[(62.0, 0.2), (69.0, 0.2), (74.0, 0.6)], 0.08, tri))]),
        // rune-stone: a ringing chord waking, a stone passing through it, falling quiet
        Sfx::RuneOn => chord(&[bell(523.0, 0.9, 4.0, 0.07), bell(659.0, 0.9, 4.0, 0.05), bell(784.0, 0.9, 4.0, 0.05)]),
        Sfx::RunePass => chord(&[bell(1046.0, 0.25, 12.0, 0.05), glide(0.18, 1800.0, 600.0, 0.03, sine)]),
        Sfx::RuneOff => glide(0.7, 784.0, 196.0, 0.08, tri),
        // amoeba hardening, or turning to gems
        Sfx::Petrify => chord(&[rumble(0.8, 600.0, 100.0, 0.7, 41), glide(0.6, 200.0, 60.0, 0.2, saw)]),
        Sfx::Shimmer => {
            let mut v = Vec::new();
            for (i, n) in [84.0, 88.0, 91.0, 96.0, 100.0, 103.0].iter().enumerate() {
                v = after(v, i as f32 * 0.06, bell(midi(*n), 0.5, 8.0, 0.05));
            }
            v
        }
        // the thaw: a clock's dry tick
        Sfx::Tick => chord(&[synth(0.03, 43, |t, n| n.next() * (-t * 180.0).exp() * 0.3), bell(1760.0, 0.06, 60.0, 0.05)]),
        // a troll wakes: a stony growl
        Sfx::TrollWake => chord(&[vowel(0.7, 70.0, 55.0, 0.5), rumble(0.6, 400.0, 100.0, 0.4, 47)]),
        Sfx::TrollThrow => chord(&[vowel(0.25, 90.0, 120.0, 0.35), rumble(0.3, 800.0, 3000.0, 0.25, 53)]),
        // daylight: a troll turns back to stone
        Sfx::TrollFreeze => chord(&[glide(0.5, 300.0, 80.0, 0.15, square), rumble(0.4, 3000.0, 400.0, 0.3, 59)]),
        // a falling stone on a troll: thud and an indignant "oof"
        Sfx::Oof => chord(&[glide(0.14, 140.0, 55.0, 0.35, sine), after(Vec::new(), 0.05, vowel(0.35, 150.0, 95.0, 0.9))]),
        // the hero goes: a burst and a falling cry
        Sfx::Died => chord(&[rumble(1.2, 3000.0, 60.0, 0.9, 61), glide(0.9, 660.0, 80.0, 0.07, square), glide(0.6, 120.0, 40.0, 0.25, sine)]),
        Sfx::TimeUp => tune(&[(64.0, 0.25), (63.0, 0.25), (62.0, 0.25), (61.0, 0.7)], 0.14, saw),
        // out through the doors
        Sfx::Out => chord(&[tune(&[(67.0, 0.1), (71.0, 0.1), (74.0, 0.1), (79.0, 0.35)], 0.13, square), tune(&[(55.0, 0.3), (62.0, 0.35)], 0.1, tri)]),
        Sfx::Bonus => bell(1318.0, 0.06, 40.0, 0.06),
        // ice cracking as it spreads: bright clicks over a faint glassy ring
        Sfx::Frost => chord(&[synth(0.09, 67, |t, n| n.next() * (-t * 90.0).exp() * if (t * 300.0) as i32 % 3 == 0 { 0.25 } else { 0.08 }), bell(3520.0, 0.12, 35.0, 0.02)]),
        // a stone sinking through bog: a low wet bubble
        Sfx::Sank => chord(&[glide(0.22, 220.0, 90.0, 0.2, sine), glide(0.12, 600.0, 300.0, 0.05, sine)]),
        Sfx::Key => chord(&[bell(1760.0, 0.25, 14.0, 0.08), after(Vec::new(), 0.06, bell(2637.0, 0.3, 12.0, 0.07))]),
        Sfx::RuneDoor => chord(&[rumble(0.45, 90.0, 60.0, 0.22, 91), glide(0.4, 110.0, 82.0, 0.06, saw)]),
        Sfx::Lever => chord(&[synth(0.05, 13, |t, n| n.next() * (-t * 120.0).exp() * 0.3), glide(0.08, 300.0, 180.0, 0.12, square)]),
        Sfx::Lodestone => chord(&[glide(0.6, 55.0, 41.0, 0.2, sine), glide(0.6, 110.0, 82.0, 0.07, tri)]),
        // a teleprinter's line feed: a short ratchet
        Sfx::Feed => synth(0.08, 29, |t, n| n.next() * (-t * 50.0).exp() * if (t * 400.0) as i32 % 4 == 0 { 0.18 } else { 0.03 }),
        // a key striking: a click with a tap of metal
        Sfx::Type => chord(&[synth(0.03, 7, |t, n| n.next() * (-t * 260.0).exp() * 0.25), bell(2200.0, 0.04, 90.0, 0.03)]),
        Sfx::ExtraLife => tune(&[(72.0, 0.08), (76.0, 0.08), (79.0, 0.08), (84.0, 0.08), (88.0, 0.3)], 0.12, square),
        Sfx::MenuMove => tune(&[(79.0, 0.04)], 0.06, tri),
        Sfx::MenuGo => tune(&[(74.0, 0.06), (81.0, 0.06), (86.0, 0.2)], 0.1, square),
        Sfx::GameOver => tune(&[(62.0, 0.35), (60.0, 0.35), (57.0, 0.35), (50.0, 1.1)], 0.15, tri),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sounds_render_and_stay_in_range() {
        for s in ALL_SFX {
            let v = render_sfx(s);
            assert!(!v.is_empty(), "{s:?} is empty");
            assert!(v.iter().all(|x| x.is_finite()), "{s:?} not finite");
            let peak = v.iter().fold(0.0f32, |m, x| m.max(x.abs()));
            assert!(peak > 0.01 && peak <= 1.0, "{s:?} peak {peak}");
        }
    }

    #[test]
    fn every_event_but_a_boulder_starting_has_a_sound() {
        use Event::*;
        for e in [Hatched, Born, Dig, Collect, ExitOpened, Push, BoulderLand, DiamondLand, Explosion, MagicActivated, MagicExpired, MagicPass, AmoebaToBoulders, AmoebaToDiamonds, TimePing, TrollWoke, TrollThrew, TrollFroze, TrollCrushed, Frost, Sank, Died, Won, TimeUp] {
            assert!(sfx_for(e, false).is_some(), "{e:?}");
        }
        assert_eq!(sfx_for(BoulderStart, false), None);
        assert_eq!(sfx_for(Collect, true), Some(Sfx::GemExtra));
    }

    #[test]
    fn a_silent_audio_takes_everything_quietly() {
        let mut a = Audio::silent();
        a.play(Sfx::Boom);
        a.music(Ctrl::default());
        assert!(a.sink.is_none());
    }
}
