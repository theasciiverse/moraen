<p align="center"><a href="https://asciiverse.sh"><img src="https://asciiverse.sh/img/logo.png" alt="Asciiverse: where text comes alive" width="396"></a></p>

> Part of [Asciiverse](https://asciiverse.sh), a free collection of over 400 terminal games and programs, old and new, installed and launched by one small client, [av](https://asciiverse.sh/get-av.html).

# Moraen

**THE ICE IS GONE. THE TROLLS ARE STIRRING.**

When the great ice came, the dwarves sealed their treasure halls and fled. Ten
thousand years later the ice is gone, the halls lie buried in the moraine, and
you're the youngest of the clan, sent back to bring the treasure home. Dig
through the rubble, gather the gems to open the old doors, and mind the
boulders, because some of them blink: the stone trolls are thawing, and awake
they stomp about hurling stones. Below the moraine lie the Fens: bogs that
swallow stones and give up gems, frost that seals every tunnel you leave, rune
doors that want their keys, and old ice still flowing through the clan's halls.
And under the halls the clan's rune engine is still running: caves that scroll
up like a terminal, walls of rotten bits, a cursor typing boulders onto your
head, and a lodestone that turns the fall. Thirty-six caves and nine
intermissions in three worlds, five difficulty levels, a faithful engine for the
1984 cave-digging classic's rules, and trolls of our own.

## Play

With [av](https://asciiverse.sh), the Asciiverse client:

```
av install moraen
av play moraen
```

## Keys

Arrows or WASD dig and walk, Shift with a direction (or Space) grabs without
stepping, P pauses, Esc goes back to the menu. G switches between character
and half-block graphics, + and - change the size, 0 goes back to automatic.
M turns the sound off and on, N the music. A gamepad works too: stick or
d-pad to move, any face button to grab.

## Two diggers

Set DIGGERS to TWO on the title screen and a second digger, in a sea-green
helmet, hatches beside the first. You share the gems, the quota, the keys and
the clock. The first digs with WASD (Shift or Space to grab), the second with
the arrows (Shift or Enter to grab). A gamepad takes the second digger; with
two pads, one each. The exit stays open until you are both out; if one of you
is lost the other can still bring the gems home, and it costs a man.

`--mute` and `--no-music` start without sound or music; `--seed N` starts every
cave from the same seed, so a run can be played again exactly. The best score is
kept in the state folder (`~/.local/state/moraen` on Linux).

## Race a rival

RACE A RIVAL on the title screen races someone else, on your network or
anywhere: the same cave from the same seed, side by side, and the first one out
through the doors wins. The host picks the start and level on the title screen
and hosts; a rival on the same network finds the race under JOIN A RACE ON THE
LAN, anyone else pastes the host's invite ticket under JOIN BY TICKET (Y copies
it on the host's screen). Your cave is on the left and your rival's on the
right, played as they play it. Dying costs no man in a race, only time: the
cave starts again and the race clock keeps running. After each race the host
sends the next cave. `moraen --host` and `moraen --join TICKET` go straight in.

## Other people's caves

Moraen also plays cave files you already have: BDCFF files, GDash's `.bd`
files and Rocks'n'Diamonds level sets (a folder with a `levelinfo.conf`).
Put them, or folders of them, in the `caves` folder in the state folder
(`~/.local/state/moraen/caves` on Linux), or name them when you start it:
`moraen my-caves.bd`. They are under OTHER CAVES on the title screen. The
engine is the 1984 game's, so a cave that needs something it does not have
yet (slime, expanding walls, R'n'D's own creatures) is listed with what it
needs, and skipped. `moraen --list <file or folder>` shows what it makes of
them without playing.

## Make your own

MAKE A CAVE on the title screen opens the cave editor. Move with the
arrows (Shift+arrows paint as they go), type an element's character to
paint it (`W` steel, `w` brick, `m` rune-stone, `.` dirt that takes the
cave's random fill, `:` dirt that never does, space, `r` boulder, `d` gem,
`f` firefly, `b` butterfly, `a` amoeba, `t` stone troll, `P` start, `X`
exit), or paint with the mouse. Ctrl+B and Ctrl+F fill a box, Ctrl+Z and
Ctrl+Y undo and redo, Ctrl+P sets the name, quota, time, fill and the rest,
Ctrl+T plays it, Ctrl+S saves it to the `caves` folder, where OTHER CAVES
lists it under My caves. E there opens any cave in the editor. The files
are plain text; share a cave by sharing its file.

## Credits

A love letter to the 1984 cave-digging classic: a faithful engine for its
rules, with our own caves, hero, creatures, sound and music.

## Licence

MIT; see [LICENSE](LICENSE).
