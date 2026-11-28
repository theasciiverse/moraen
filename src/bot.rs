//! A route bot: plays a cave on the real engine until it wins, to prove a cave
//! can be won at a level. The tests run it on every cave from the second world on.
//!
//! It searches over moves the way a player thinks: walk to the nearest gem, key
//! or (once open) the exit by the shortest dug path; pull a lever or turn the
//! lodestone; push a stone; or wait a moment. Every move is played out on a copy
//! of the cave and kept only if the hero is still alive afterwards and something
//! was gained. When nothing more can be gained it backs up and tries the next
//! move at an earlier point (a depth-first search with a tick budget). The cave's
//! own randomness is seeded, so the winning input replays exactly.

use crate::engine::{Cmd, Dir, El, Phase, World};
use std::collections::HashSet;
use std::collections::VecDeque;

/// How long the hero must survive after a move for it to count, in ticks.
const SAFE_TICKS: u32 = 6;
/// Ticks to keep trying one step (a glitch tile turning back to dirt, a push).
const STEP_TRIES: u32 = 24;
/// Nearest targets tried at each point.
const TARGETS: usize = 6;
/// Ticks to wait for a lever, the lodestone or a push to show its effect.
const EFFECT_TICKS: u32 = 60;
/// Waits in a row before a branch is given up.
const MAX_WAITS: u32 = 30;

fn go(d: Dir) -> Cmd {
    Cmd { dir: Some(d), snap: false }
}

const NONE: Cmd = Cmd { dir: None, snap: false };

/// A search node: the cave, the input that led here, and the moves still to try.
struct Node {
    world: World,
    input_len: usize,
    options: Vec<Opt>,
    waits: u32,
}

#[derive(Clone, Debug)]
enum Opt {
    /// Walk this path (to a gem, key or the exit).
    Walk(Vec<Dir>),
    /// Walk this path, then push once the way given (a lever, the lodestone).
    Pull(Vec<Dir>, Dir),
    /// Walk this path, then push a stone the way given until it moves.
    Push(Vec<Dir>, Dir),
    Wait,
}

/// What is worth having: gems, keys and the score of the hero's progress.
fn progress(w: &World) -> (u32, u32) {
    (w.diamonds, w.keys.iter().map(|&k| k as u32).sum())
}

fn passable(w: &World, i: usize) -> bool {
    match w.cells[i] {
        El::Space | El::Dirt | El::Diamond | El::Key(_) | El::OutboxOpen | El::Glitch(false) => true,
        El::Door(k) => w.keys[k as usize % 3] > 0,
        _ => false,
    }
}

fn step(w: &World, i: usize, d: Dir) -> Option<usize> {
    let (x, y) = ((i % w.w) as i32, (i / w.w) as i32);
    let (dx, dy) = match d {
        Dir::Up => (0, -1),
        Dir::Down => (0, 1),
        Dir::Left => (-1, 0),
        Dir::Right => (1, 0),
    };
    let (x, y) = (x + dx, y + dy);
    (x >= 0 && y >= 0 && (x as usize) < w.w && (y as usize) < w.h).then(|| y as usize * w.w + x as usize)
}

/// Shortest paths from the hero to every cell he can walk into, through what can
/// be walked or dug; `careful` keeps out from under stones and gems.
fn paths(w: &World, careful: bool) -> Vec<Option<(usize, Dir)>> {
    let mut from = vec![None; w.cells.len()];
    let Some(p) = w.player() else { return from };
    let mut seen = vec![false; w.cells.len()];
    seen[p] = true;
    let mut q = VecDeque::from([p]);
    let up = w.gravity.back();
    while let Some(i) = q.pop_front() {
        for d in Dir::ALL {
            let Some(j) = step(w, i, d) else { continue };
            if seen[j] || !passable(w, j) {
                continue;
            }
            if careful && !matches!(w.cells[j], El::Diamond | El::Key(_) | El::OutboxOpen) {
                if let Some(a) = step(w, j, up) {
                    if matches!(w.cells[a], El::Boulder | El::Diamond | El::BoulderFalling | El::DiamondFalling | El::TrollAsleep) {
                        continue;
                    }
                }
            }
            seen[j] = true;
            from[j] = Some((i, d));
            q.push_back(j);
        }
    }
    from
}

fn route(from: &[Option<(usize, Dir)>], mut to: usize) -> Vec<Dir> {
    let mut out = Vec::new();
    while let Some((prev, d)) = from[to] {
        out.push(d);
        to = prev;
    }
    out.reverse();
    out
}

/// The moves worth trying from here, best first.
fn options(w: &World, round: u64) -> Vec<Opt> {
    let mut out = Vec::new();
    let mut seen_routes = HashSet::new();
    for careful in [true, false] {
        let from = paths(w, careful);
        let mut targets: Vec<(usize, usize)> = (0..w.cells.len())
            .filter(|&i| from[i].is_some())
            .filter(|&i| {
                if w.exit_open() {
                    w.cells[i] == El::OutboxOpen
                } else {
                    matches!(w.cells[i], El::Diamond | El::Key(_))
                }
            })
            // later rounds shake the order up a little, so a search that went wrong
            // early starts out differently
            .map(|i| (route(&from, i).len() + jitter(round, i), i))
            .collect();
        targets.sort();
        for &(_, t) in targets.iter().take(TARGETS) {
            let r = route(&from, t);
            if seen_routes.insert(r.clone()) {
                out.push(Opt::Walk(r));
            }
        }
    }
    // levers and the lodestone, from each side the hero can reach
    let from = paths(w, false);
    let reach = |i: usize| Some(i) == w.player() || from[i].is_some();
    for (i, &e) in w.cells.iter().enumerate() {
        let ways: &[Dir] = match e {
            El::FlowLever => &Dir::ALL,
            El::Lodestone => &Dir::ALL,
            _ => continue,
        };
        for &d in ways {
            if e == El::Lodestone && d == w.gravity {
                continue;
            }
            // stand on the far side from the push
            let Some(stand) = step(w, i, d.back()) else { continue };
            if reach(stand) && (passable(w, stand) || Some(stand) == w.player()) {
                out.push(Opt::Pull(route(&from, stand), d));
                if e == El::FlowLever {
                    break;
                }
            }
        }
    }
    // stones that can be pushed across the fall into space
    let g = w.gravity;
    for (i, &e) in w.cells.iter().enumerate() {
        if e != El::Boulder {
            continue;
        }
        for d in Dir::ALL {
            if d == g || d == g.back() {
                continue;
            }
            let (Some(stand), Some(beyond)) = (step(w, i, d.back()), step(w, i, d)) else { continue };
            if w.cells[beyond] == El::Space && reach(stand) && (passable(w, stand) || Some(stand) == w.player()) {
                out.push(Opt::Push(route(&from, stand), d));
            }
        }
    }
    out.push(Opt::Wait);
    out
}

fn jitter(round: u64, i: usize) -> usize {
    if round == 0 {
        return 0;
    }
    let mut z = round.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (i as u64).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z ^= z >> 29;
    (z % (round * 6 + 1)) as usize
}

/// Play one step: keep pressing until the hero moves (or the tries run out).
fn walk_step(w: &mut World, input: &mut Vec<Cmd>, d: Dir) -> bool {
    for _ in 0..STEP_TRIES {
        w.tick(go(d));
        input.push(go(d));
        if w.phase != Phase::Playing && w.phase != Phase::Won {
            return false;
        }
        if w.heroes[0].moved || w.phase == Phase::Won {
            return true;
        }
    }
    false
}

fn idle(w: &mut World, input: &mut Vec<Cmd>, n: u32) -> bool {
    for _ in 0..n {
        if w.phase == Phase::Won {
            return true;
        }
        w.tick(NONE);
        input.push(NONE);
        if w.phase != Phase::Playing {
            return w.phase == Phase::Won;
        }
    }
    true
}

/// Play a move on a copy: the new cave and its input, if the hero survives it
/// and it was worth it.
fn play(w: &World, opt: &Opt) -> Option<(World, Vec<Cmd>)> {
    let mut w = w.clone();
    let mut input = Vec::new();
    let before = progress(&w);
    let reach_before = options_count(&w);
    match opt {
        Opt::Walk(path) => {
            for &d in path {
                if !walk_step(&mut w, &mut input, d) {
                    return None;
                }
                if w.phase == Phase::Won {
                    return Some((w, input));
                }
            }
            if progress(&w) == before {
                return None;
            }
        }
        Opt::Pull(path, d) => {
            for &s in path {
                if !walk_step(&mut w, &mut input, s) {
                    return None;
                }
            }
            let (g, f) = (w.gravity, w.flow_reversed);
            // let go first: a lever pulls once a press
            w.tick(NONE);
            input.push(NONE);
            w.tick(go(*d));
            input.push(go(*d));
            if (w.gravity, w.flow_reversed) == (g, f) {
                return None;
            }
            if !pays_off(&mut w, &mut input, reach_before) {
                return None;
            }
        }
        Opt::Push(path, d) => {
            for &s in path {
                if !walk_step(&mut w, &mut input, s) {
                    return None;
                }
            }
            if !walk_step(&mut w, &mut input, *d) {
                return None;
            }
            if !pays_off(&mut w, &mut input, reach_before) {
                return None;
            }
        }
        Opt::Wait => {
            if !idle(&mut w, &mut input, SAFE_TICKS) {
                return None;
            }
            return (w.phase == Phase::Playing || w.phase == Phase::Won).then_some((w, input));
        }
    }
    if !idle(&mut w, &mut input, SAFE_TICKS) {
        return None;
    }
    (w.phase == Phase::Playing || w.phase == Phase::Won).then_some((w, input))
}

/// Wait (up to `EFFECT_TICKS`) for a lever, the lodestone or a push to bring
/// something new within reach, the hero alive all the while.
fn pays_off(w: &mut World, input: &mut Vec<Cmd>, reach_before: usize) -> bool {
    for _ in 0..EFFECT_TICKS {
        if options_count(w) > reach_before {
            return true;
        }
        w.tick(NONE);
        input.push(NONE);
        if w.phase != Phase::Playing {
            return false;
        }
    }
    false
}

/// How many gems, keys (or the open exit) the hero can walk to: a lever or a push
/// is worth it when this goes up.
fn options_count(w: &World) -> usize {
    let from = paths(w, false);
    (0..w.cells.len())
        .filter(|&i| from[i].is_some())
        .filter(|&i| if w.exit_open() { w.cells[i] == El::OutboxOpen } else { matches!(w.cells[i], El::Diamond | El::Key(_)) })
        .count()
}

/// A fingerprint of where things stand, so the search never comes back to a
/// position it already gave up on.
fn key(w: &World) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    w.player().hash(&mut h);
    progress(w).hash(&mut h);
    (w.gravity, w.flow_reversed).hash(&mut h);
    for (i, e) in w.cells.iter().enumerate() {
        if matches!(e, El::Boulder | El::Diamond | El::Dirt | El::Key(_) | El::Door(_)) {
            (i, e).hash(&mut h);
        }
    }
    h.finish()
}

/// Search for a winning input from the cave as it starts, within `budget` ticks of
/// play in all. The input includes the wait while the hero hatches.
pub fn solve(start: &World, budget: u64) -> Option<Vec<Cmd>> {
    search(start, budget).0
}

/// The search itself: the winning input if found, and the furthest point reached
/// (the most gems and keys) for telling why a cave was not won.
pub fn search(start: &World, budget: u64) -> (Option<Vec<Cmd>>, World) {
    let mut best = start.clone();
    for round in 0..ROUNDS {
        let (won, b) = search_round(start, budget / ROUNDS, round);
        if won.is_some() {
            return (won, b);
        }
        if progress(&b) > progress(&best) {
            best = b;
        }
    }
    (None, best)
}

/// Rounds of search, each from the start with its own share of the budget.
const ROUNDS: u64 = 8;

fn search_round(start: &World, budget: u64, round: u64) -> (Option<Vec<Cmd>>, World) {
    let mut w = start.clone();
    let mut input = Vec::new();
    while w.player().is_none() || w.phase == Phase::Hatching {
        w.tick(NONE);
        input.push(NONE);
        if w.ticks > 400 {
            return (None, w);
        }
    }
    let mut best = w.clone();
    let mut spent = 0u64;
    let mut seen = HashSet::new();
    let mut stack = vec![Node { options: options(&w, round), world: w, input_len: input.len(), waits: 0 }];
    while let Some(top) = stack.last_mut() {
        if top.world.phase == Phase::Won {
            input.truncate(top.input_len);
            return (Some(input), top.world.clone());
        }
        if spent > budget {
            return (None, best);
        }
        if progress(&top.world) > progress(&best) {
            best = top.world.clone();
        }
        let Some(opt) = (!top.options.is_empty()).then(|| top.options.remove(0)) else {
            stack.pop();
            continue;
        };
        if matches!(opt, Opt::Wait) && top.waits >= MAX_WAITS {
            continue;
        }
        let before = top.world.ticks;
        let Some((next, more)) = play(&top.world, &opt) else {
            spent += 20;
            continue;
        };
        spent += next.ticks - before;
        if !seen.insert(key(&next)) && !matches!(opt, Opt::Wait) {
            continue;
        }
        let waits = if matches!(opt, Opt::Wait) { top.waits + 1 } else { 0 };
        input.truncate(top.input_len);
        input.extend(more);
        let opts = options(&next, round);
        stack.push(Node { world: next, input_len: input.len(), options: opts, waits });
    }
    (None, best)
}

/// The cave as text, the way the cave files draw it (for test output).
pub fn picture(w: &World) -> String {
    let mut out = String::new();
    for y in 0..w.h {
        for x in 0..w.w {
            out.push(match w.cells[y * w.w + x] {
                El::Space => ' ',
                El::Dirt => '.',
                El::Brick => 'w',
                El::Steel => 'W',
                El::Magic => 'm',
                El::Boulder | El::BoulderFalling => 'r',
                El::Diamond | El::DiamondFalling => 'd',
                El::Firefly(_) => 'f',
                El::Butterfly(_) => 'b',
                El::Amoeba => 'a',
                El::Player(_) => 'P',
                El::Outbox => 'X',
                El::OutboxOpen => 'O',
                El::Frost(_) => 'x',
                El::Mire => 's',
                El::Key(k) => (b'1' + k) as char,
                El::Door(k) => (b'4' + k) as char,
                El::Flow(d) => if d == Dir::Left { '<' } else { '>' },
                El::FlowLever => '%',
                El::Lodestone => '@',
                El::Glitch(_) => '?',
                El::Cursor { .. } => '_',
                El::Blast { .. } => '*',
                _ => '#',
            });
        }
        out.push('\n');
    }
    out
}

/// Play an input from the start and say whether it wins.
pub fn replays(start: &World, input: &[Cmd]) -> bool {
    let mut w = start.clone();
    for &c in input {
        w.tick(c);
    }
    w.phase == Phase::Won
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cave;

    /// Every cave from the second world on is won by the bot at every level, and
    /// the winning input replays.
    #[test]
    fn the_bot_wins_every_cave_from_the_second_world_on() {
        let mut lost = Vec::new();
        for i in 25..cave::FILES.len() {
            let c = cave::load(i);
            let mut line = format!("{:2} {:14}", i + 1, c.name);
            for level in 1..=5 {
                let w = World::new(&c, level, 1);
                match solve(&w, 400_000) {
                    Some(input) => {
                        assert!(replays(&w, &input), "{} level {level}: the win does not replay", c.name);
                        line += &format!(" L{level} {:5}", input.len());
                    }
                    None => {
                        let (_, best) = search(&w, 400_000);
                        println!("{} level {level}: best {}/{} at tick {}, time left {}\n{}", c.name, best.diamonds, best.quota, best.ticks, best.time_left, picture(&best));
                        lost.push(format!("{} level {level}", c.name));
                        line += &format!(" L{level}     -");
                    }
                }
            }
            println!("{line}");
        }
        assert!(lost.is_empty(), "not won: {lost:?}");
    }

    /// Which of the first world's caves the bot wins, for a feel of how far it gets
    /// (the first world is proven by the hand checks in `engine.rs`).
    #[test]
    #[ignore]
    fn the_bot_on_the_first_world() {
        for i in 0..25 {
            let c = cave::load(i);
            let mut line = format!("{:2} {:12}", i + 1, c.name);
            for level in 1..=5 {
                let w = World::new(&c, level, 1);
                let t = std::time::Instant::now();
                let r = solve(&w, 60_000);
                line += &format!(" L{level} {:5} {:4}ms", r.as_ref().map_or("-".into(), |v| v.len().to_string()), t.elapsed().as_millis());
            }
            println!("{line}");
        }
    }
}
