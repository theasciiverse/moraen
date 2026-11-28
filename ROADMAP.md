# Roadmap

Moraen is at 0.8.0 (2026-11-28): the engine is complete, three worlds are
playable (the Moraine, the Fens, the Rune Engine), with sound, music, title
and results screens; it plays other people's cave files and has a cave
editor; two can dig together in one cave or race each other over the
network. The play-through remains.
1.0.0 is when everything below is in.

## 0.4.0: built

- [x] The BD1 engine: every BD1 element and its rules, under test
- [x] Glyph and half-block graphics, switchable in the game
- [x] Keyboard and gamepad; session logging
- [x] The first world: 20 caves and 5 intermissions, the stone trolls in the
  last four, five difficulty levels, a start menu and cave cards

## 0.4.1: built

- [x] Gamepads work on Windows: gilrs reads them through XInput, since its
  default (Windows Gaming Input) only reports to a program with a focused
  window of its own, which a terminal game never has

## 0.5.0: look and feel (built 2026-11-28)

- [x] Sound and music, our own: every effect synthesised, the title tune
  Under the Ice, and in a cave a drone, dripping water, the rune-stone's
  ring, the amoeba's bubbling and the thaw's heartbeat
- [x] A proper title screen and results screens, the best score kept
- [x] A pixel-font HUD
- [x] The hero's idle animation: he leans on his pick, wipes his brow, his
  lamp glints

## 0.6.0: other people's caves (built 2026-11-28)

- [x] Import: BDCFF, GDash `.bd` and Rocks'n'Diamonds level sets (both
  native level formats, and R'n'D sets holding a `.bd` file); caves that
  need an element our engine lacks are listed with what they need
- [x] The cave editor, saving our own text format; OTHER CAVES lists the
  player's own caves, and any cave opens in the editor

## 0.7.0: more worlds (built 2026-11-28)

- [x] Slime and expanding wall (BD2) in the engine, as mire and frost walls
  (working names), in the editor and read from imported caves (2026-11-28;
  over GDash's bundled `.bd` files, playable caves went from about 500 to 663)
- [x] A world that brings them in: the Fens, ten caves (2026-11-28), every one
  won at every level by the route bot in the tests
- [x] Picks from the later games, a few per world (2026-11-28): rune keys and
  doors and ice flow with its lever in the Fens, the lodestone (gravity switch)
  in the Rune Engine; bombs, acid and the rest wait for later worlds
- [x] The terminal worlds: the Rune Engine, ten caves (2026-11-28) with caves
  that scroll up like output, glitch tiles and a cursor that types boulders in,
  every one won at every level by the route bot

## 0.8.0: two players (built 2026-11-28)

- [x] Co-op: two diggers in one cave, a shared quota (2026-11-28): WASD and the
  arrows on one keyboard, or a pad each; the exit waits for both, a digger lost
  on the way costs a man
- [x] Race over iroh: same cave and seed side by side, first out wins
  (2026-11-28): host on the LAN or by invite ticket; each side sends the
  commands it played and the other plays them on its own copy of the rival's
  cave, the race clock in ticks so both sides agree who was first
- [ ] A race on two physical machines (so far tested with two copies on one
  machine and over the relay test in `net.rs`)

## 1.0.0

- [ ] Everything above played through and tuned
- [ ] The engine conflicts confirmed (amoeba timer start, hatching delay;
  see the open questions in `CLAUDE.md`)
