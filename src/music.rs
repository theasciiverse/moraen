//! Music, synthesised like the effects: one endless source on the mixer,
//! steered every frame by the game.
//!
//! - **The title** plays "Under the Ice", our own tune in D dorian over a
//!   bagpipe-like bordun (D and A held), plucked like a nyckelharpa might be
//!   played at a slow folk dance: the clan's song.
//! - **In a cave** there is no tune, as in the old cave diggers: a low drone of
//!   the mountain, water dripping somewhere, and what the cave is doing. The
//!   rune-stone (magic wall) rings while it is awake, an amoeba bubbles while
//!   it grows, and in the last seconds of the thaw a heartbeat comes in and
//!   quickens. Once the doors are open the drone brightens to the major.
//! - **Between caves and after the game**: a soft pad, D major or D minor.

use std::sync::{Arc, Mutex};

pub const SR: u32 = crate::audio::SR;
const SRF: f32 = SR as f32;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Silent,
    Title,
    Cave,
    /// A cave cleared, its results on screen.
    Cleared,
    GameOver,
}

/// What the game tells the music, every frame.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Ctrl {
    pub mode: Mode,
    /// The thaw: 0 until the last ten seconds, then up to 1 at zero.
    pub urgency: f32,
    /// The rune-stone (magic wall) is awake.
    pub magic: bool,
    /// An amoeba is growing.
    pub amoeba: bool,
    /// The doors (exit) are open.
    pub open: bool,
    pub paused: bool,
    pub muted: bool,
}

pub fn shared() -> Arc<Mutex<Ctrl>> {
    Arc::new(Mutex::new(Ctrl::default()))
}

/// "Under the Ice": (MIDI note, eighths); 0 is a rest. D dorian, 4/4.
const TUNE: &[(i32, u32)] = &[
    // A: the call
    (74, 2), (69, 2), (74, 1), (76, 1), (77, 1), (76, 1),
    (74, 2), (72, 1), (69, 1), (67, 2), (69, 2),
    (74, 2), (69, 2), (74, 1), (76, 1), (77, 1), (79, 1),
    (81, 2), (79, 1), (77, 1), (76, 4),
    // B: down the mountain
    (81, 2), (79, 1), (77, 1), (79, 2), (77, 1), (76, 1),
    (77, 2), (76, 1), (74, 1), (72, 2), (69, 2),
    (71, 1), (72, 1), (74, 1), (76, 1), (77, 2), (76, 1), (72, 1),
    (74, 4), (0, 4),
];

/// The bass under the tune, a root a bar (8 eighths).
const ROOTS: &[i32] = &[38, 36, 38, 45, 41, 36, 43, 38];

/// D dorian, high, for the drips.
const DRIPS: [i32; 7] = [86, 88, 89, 91, 93, 95, 96];

#[derive(Clone, Copy)]
enum Wave {
    Tri,
    Square,
    Sine,
    Saw,
}

struct Voice {
    freq: f32,
    phase: f32,
    wave: Wave,
    vol: f32,
    attack: f32,
    release: f32,
    age: f32,
    send: f32,
}

impl Voice {
    fn env(&self) -> f32 {
        if self.age < self.attack {
            self.age / self.attack
        } else {
            (1.0 - (self.age - self.attack) / self.release).max(0.0).powi(2)
        }
    }

    fn done(&self) -> bool {
        self.age >= self.attack + self.release
    }

    fn sample(&mut self) -> f32 {
        self.phase = (self.phase + self.freq / SRF).fract();
        let p = self.phase;
        let x = match self.wave {
            Wave::Tri => 1.0 - 4.0 * (p - 0.5).abs(),
            Wave::Square => {
                if p < 0.3 {
                    0.5
                } else {
                    -0.5
                }
            }
            Wave::Sine => (p * std::f32::consts::TAU).sin(),
            Wave::Saw => p * 2.0 - 1.0,
        };
        let v = x * self.vol * self.env();
        self.age += 1.0;
        v
    }
}

fn hz(midi: f32) -> f32 {
    440.0 * 2f32.powf((midi - 69.0) / 12.0)
}

/// The endless music source.
pub struct Band {
    ctrl: Arc<Mutex<Ctrl>>,
    poll: u32,
    want: Ctrl,
    /// Smoothed levels, so nothing jumps.
    level: f32,
    title: f32,
    cave: f32,
    pad: f32,
    magic: f32,
    amoeba: f32,
    urgency: f32,
    bright: f32,
    voices: Vec<Voice>,
    /// The title tune: the note playing, eighths left of it, the eighth clock.
    note: usize,
    note_left: u32,
    eighth_in: f32,
    eighth: u64,
    /// Cave sounds.
    drip_wait: f32,
    beat: f32,
    beat_phase: f32,
    bubble_wait: f32,
    drone_phase: [f32; 3],
    lfo: f32,
    noise: u32,
    delay: Vec<f32>,
    at: usize,
}

impl Band {
    pub fn new(ctrl: Arc<Mutex<Ctrl>>) -> Band {
        Band {
            ctrl,
            poll: 0,
            want: Ctrl::default(),
            level: 0.0,
            title: 0.0,
            cave: 0.0,
            pad: 0.0,
            magic: 0.0,
            amoeba: 0.0,
            urgency: 0.0,
            bright: 0.0,
            voices: Vec::with_capacity(24),
            note: TUNE.len() - 1,
            note_left: 0,
            eighth_in: 0.0,
            eighth: 0,
            drip_wait: SRF,
            beat: 0.0,
            beat_phase: 0.0,
            bubble_wait: 0.0,
            drone_phase: [0.0; 3],
            lfo: 0.0,
            noise: 0x2468_ace1,
            delay: vec![0.0; SR as usize],
            at: 0,
        }
    }

    fn rand(&mut self) -> f32 {
        self.noise ^= self.noise << 13;
        self.noise ^= self.noise >> 17;
        self.noise ^= self.noise << 5;
        self.noise as f32 / u32::MAX as f32
    }

    #[allow(clippy::too_many_arguments)]
    fn play(&mut self, midi: f32, wave: Wave, vol: f32, attack: f32, release: f32, send: f32) {
        if self.voices.len() >= 24 {
            self.voices.remove(0);
        }
        self.voices.push(Voice { freq: hz(midi), phase: 0.0, wave, vol, attack: attack * SRF, release: release * SRF, age: 0.0, send });
    }

    /// An eighth at 92 bpm, in samples.
    fn eighth_len() -> f32 {
        SRF * 60.0 / 92.0 / 2.0
    }

    /// The title tune's clock: an eighth at a time, the tune and its bass.
    fn title_step(&mut self) {
        let len = Band::eighth_len();
        self.eighth_in += 1.0;
        if self.eighth_in < len {
            return;
        }
        self.eighth_in -= len;
        let e = self.eighth;
        self.eighth += 1;
        let t = self.title;
        if self.note_left == 0 {
            self.note = (self.note + 1) % TUNE.len();
            let (n, eighths) = TUNE[self.note];
            self.note_left = eighths;
            if n > 0 {
                let hold = len * eighths as f32 / SRF;
                // the tune, plucked, with a quiet octave above for the strings' ring
                self.play(n as f32, Wave::Tri, 0.16 * t, 0.006, hold * 1.4, 0.4);
                self.play(n as f32 + 12.0, Wave::Sine, 0.03 * t, 0.006, hold, 0.6);
            }
        }
        self.note_left -= 1;
        // the bass: the bar's root on one, its fifth on three
        let root = ROOTS[(e / 8) as usize % ROOTS.len()] as f32;
        if e % 8 == 0 {
            self.play(root, Wave::Square, 0.1 * t, 0.01, len * 3.5 / SRF, 0.0);
        }
        if e % 8 == 4 {
            self.play(root + 7.0, Wave::Saw, 0.04 * t, 0.01, len * 2.5 / SRF, 0.0);
        }
    }

    fn sample(&mut self) -> f32 {
        if self.poll == 0 {
            if let Ok(c) = self.ctrl.lock() {
                self.want = *c;
            }
            let w = self.want;
            let ease = |v: &mut f32, to: f32, k: f32| *v += (to - *v) * k;
            ease(&mut self.level, if w.muted { 0.0 } else if w.paused { 0.35 } else { 1.0 }, 0.05);
            ease(&mut self.title, (w.mode == Mode::Title) as u8 as f32, 0.03);
            ease(&mut self.cave, (w.mode == Mode::Cave) as u8 as f32, 0.03);
            ease(&mut self.pad, matches!(w.mode, Mode::Cleared | Mode::GameOver) as u8 as f32, 0.03);
            ease(&mut self.magic, (w.magic && w.mode == Mode::Cave) as u8 as f32, 0.04);
            ease(&mut self.amoeba, (w.amoeba && w.mode == Mode::Cave) as u8 as f32, 0.04);
            ease(&mut self.urgency, if w.mode == Mode::Cave { w.urgency } else { 0.0 }, 0.05);
            let bright = if w.mode == Mode::Cleared || (w.mode == Mode::Cave && w.open) { 1.0 } else { 0.0 };
            ease(&mut self.bright, bright, 0.02);
            self.poll = 512;
        }
        self.poll -= 1;

        if self.title > 0.001 {
            self.title_step();
        }

        let mut dry = 0.0;
        let mut send = 0.0;

        // the bordun under the title, the mountain's drone in a cave, the pad between
        self.lfo += 0.13 / SRF;
        let lfo = (self.lfo * std::f32::consts::TAU).sin();
        let third = 65.0 + self.bright; // F (minor) easing to F sharp (major)
        let drone_notes = [38.0, 45.0, third];
        let drone_vol = [0.09 * self.title + 0.08 * self.cave + 0.05 * self.pad, 0.05 * self.title + 0.03 * self.cave + 0.04 * self.pad, 0.025 * self.pad + 0.015 * self.cave * self.bright];
        for k in 0..3 {
            let f = hz(drone_notes[k]) * (1.0 + 0.002 * lfo * (k as f32 + 1.0));
            self.drone_phase[k] = (self.drone_phase[k] + f / SRF).fract();
            let p = self.drone_phase[k];
            // a reedy tone: a sine with a little of its own octave and twelfth
            let x = (p * std::f32::consts::TAU).sin() + 0.3 * (p * 2.0 * std::f32::consts::TAU).sin() + 0.12 * (p * 3.0 * std::f32::consts::TAU).sin();
            dry += x * drone_vol[k] * (0.85 + 0.15 * lfo);
        }

        if self.cave > 0.01 {
            // water dripping somewhere in the dark, with its echo
            self.drip_wait -= 1.0;
            if self.drip_wait <= 0.0 {
                let r = self.rand();
                let n = DRIPS[(r * 7.0) as usize % 7] as f32;
                self.play(n, Wave::Sine, 0.05 * self.cave, 0.001, 0.25, 0.9);
                self.drip_wait = SRF * (1.2 + self.rand() * 3.5);
            }
            // the rune-stone's ring while it is awake: a high fifth, beating slowly
            if self.magic > 0.01 {
                let t = self.lfo * 7.0;
                let ring = ((t * hz(86.0) / 0.91).fract() - 0.5).abs() - 0.25 + ((t * hz(93.0) / 0.91).fract() - 0.5).abs() - 0.25;
                dry += ring * 0.05 * self.magic * (0.6 + 0.4 * (self.lfo * 40.0).sin());
            }
            // the amoeba bubbling: soft low blips at random
            if self.amoeba > 0.01 {
                self.bubble_wait -= 1.0;
                if self.bubble_wait <= 0.0 {
                    let n = 40.0 + self.rand() * 10.0;
                    self.play(n, Wave::Sine, 0.07 * self.amoeba, 0.004, 0.08, 0.0);
                    self.bubble_wait = SRF * (0.07 + self.rand() * 0.2);
                }
            }
            // the thaw's heartbeat, quickening toward zero
            if self.urgency > 0.01 {
                let bpm = 70.0 + 80.0 * self.urgency;
                let period = SRF * 60.0 / bpm;
                self.beat_phase += 1.0;
                if self.beat_phase >= period {
                    self.beat_phase = 0.0;
                    self.beat = 1.0;
                }
                if (self.beat_phase - period * 0.22).abs() < 0.5 {
                    self.beat = 0.7;
                }
                if self.beat > 0.001 {
                    let f = 50.0 + 30.0 * self.beat;
                    dry += (self.beat_phase * f / SRF * std::f32::consts::TAU).sin() * self.beat * 0.3 * self.urgency;
                    self.beat *= 0.9985;
                }
            }
        }

        for v in &mut self.voices {
            let x = v.sample();
            dry += x;
            send += x * v.send;
        }
        self.voices.retain(|v| !v.done());

        // a cave-sized echo
        let len = (SRF * 0.37) as usize;
        let back = (self.at + self.delay.len() - len) % self.delay.len();
        let echo = self.delay[back];
        self.delay[self.at] = send + echo * 0.45;
        self.at = (self.at + 1) % self.delay.len();

        ((dry + echo * 0.5) * self.level).clamp(-1.0, 1.0)
    }
}

impl Iterator for Band {
    type Item = f32;
    fn next(&mut self) -> Option<f32> {
        Some(self.sample())
    }
}

impl rodio::Source for Band {
    fn current_span_len(&self) -> Option<usize> {
        None
    }
    fn channels(&self) -> rodio::ChannelCount {
        std::num::NonZero::new(1).unwrap()
    }
    fn sample_rate(&self) -> rodio::SampleRate {
        std::num::NonZero::new(SR).unwrap()
    }
    fn total_duration(&self) -> Option<std::time::Duration> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn render(ctrl: Ctrl, secs: f32) -> Vec<f32> {
        let mut band = Band::new(Arc::new(Mutex::new(ctrl)));
        (0..(secs * SRF) as usize).map(|_| band.sample()).collect()
    }

    fn rms(s: &[f32]) -> f32 {
        (s.iter().map(|x| x * x).sum::<f32>() / s.len() as f32).sqrt()
    }

    #[test]
    fn every_mode_plays_in_range() {
        for mode in [Mode::Title, Mode::Cave, Mode::Cleared, Mode::GameOver] {
            for (magic, amoeba, urgency, open) in [(false, false, 0.0, false), (true, true, 1.0, true)] {
                let s = render(Ctrl { mode, magic, amoeba, urgency, open, ..Ctrl::default() }, 4.0);
                assert!(s.iter().all(|x| x.is_finite() && x.abs() <= 1.0), "{mode:?}");
                assert!(rms(&s[SR as usize..]) > 0.003, "{mode:?} too quiet: {}", rms(&s));
            }
        }
    }

    #[test]
    fn the_tune_is_eight_whole_bars() {
        let eighths: u32 = TUNE.iter().map(|&(_, e)| e).sum();
        assert_eq!(eighths, 8 * ROOTS.len() as u32);
    }

    #[test]
    fn a_busy_cave_is_louder_and_silence_is_silent() {
        let calm = rms(&render(Ctrl { mode: Mode::Cave, ..Ctrl::default() }, 4.0));
        let busy = rms(&render(Ctrl { mode: Mode::Cave, magic: true, amoeba: true, urgency: 1.0, ..Ctrl::default() }, 4.0));
        assert!(busy > calm, "busy {busy} calm {calm}");
        let quiet = render(Ctrl { mode: Mode::Title, muted: true, ..Ctrl::default() }, 2.0);
        assert!(rms(&quiet) < 0.001);
        assert!(rms(&render(Ctrl::default(), 2.0)) < 0.001);
    }
}
