# Moraen

**THE ICE IS GONE. THE TROLLS ARE STIRRING.**

When the great ice came, the dwarves sealed their treasure halls and fled. Ten
thousand years later the ice is gone, the halls lie buried in the moraine, and
you're the youngest of the clan, sent back to bring the treasure home. Dig
through the rubble, gather the gems to open the old doors, and mind the
boulders, because some of them blink: the stone trolls are thawing, and awake
they stomp about hurling stones. Twenty caves and five intermissions, five
difficulty levels, a faithful engine for the 1984 cave-digging classic's rules,
and trolls of our own.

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

`--mute` and `--no-music` start without sound or music. The best score is
kept in the state folder (`~/.local/state/moraen` on Linux).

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

## Credits

A love letter to the 1984 cave-digging classic: a faithful engine for its
rules, with our own caves, hero, creatures, sound and music.

## Licence

MIT; see [LICENSE](LICENSE).
