# Drawing aid for Moraen's third world, the Rune Engine: run it to rewrite caves/36
# to 45. The text files are what the game loads. Every cave here is won at every
# level by the route bot in `cargo test` (src/bot.rs), so redraw, then run the tests.
#
# Under the halls the clan's rune engine still runs, typing its endless output into
# the rock: the terminal worlds, only possible here. Caves that scroll up a line at a
# time like terminal output, glitch tiles that are wall and dirt by turns, a cursor
# that types boulders along its line, and the lodestone (the later games' gravity
# switch) that turns the fall the way you push it.
import os, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from cavedraw import C, seeds  # noqa: E402

# ---- 29: Scrollback, a cave that scrolls ----------------------------------------
# The whole cave scrolls up a line every couple of seconds, like a terminal; new
# lines of till come in at the bottom with gems and stones in them, and the top line
# is gone, with you in it if you're there. Keep digging down. The doors are in the
# floor.

c = C()
c.rect(16, 7, 7, 3, ':'); c.p(19, 8, 'P')
c.p(20, 21, 'X')
c.save('Scrollback', '36-scrollback.txt', about='the cave scrolls up like a terminal; keep digging down',
       value='10 15', quota='20 22 24 26 28', time='120 115 110 105 100', seed=seeds(36),
       fill='boulder 40, diamond 12', scroll=14)

# ---- 30: Bit Rot, glitch tiles --------------------------------------------------
# Rooms walled with rotten bits: every glitch tile is wall, then dirt, then wall
# again, each on its own beat. Dig through while it's dirt.

c = C(base=':')
c.nook(2, 2)
for x in (10, 20, 30):
    c.v(x, 1, 20, '?')
for y in (7, 14):
    c.h(1, y, 38, '?')
rooms = [(1, 1), (11, 1), (21, 1), (31, 1), (1, 8), (11, 8), (21, 8), (31, 8), (1, 15), (11, 15), (21, 15), (31, 15)]
for i, (x, y) in enumerate(rooms):
    if i == 0:
        continue
    for k in range(3):
        c.p(x + 2 + k * 2, y + 2 + (k % 2) * 2, 'd')
c.rect(13, 10, 5, 1, 'r')
c.p(37, 19, 'X')
c.save('Bit Rot', '37-bit-rot.txt', about='walls of rotten bits: wall, then dirt, then wall again',
       value='10 15', quota='20 21 22 23 24', time='150 140 130 120 110', seed=seeds(37),
       fill='boulder 10, diamond 2')

# ---- 31: Carriage Return, the typing cursor -------------------------------------
# Two screens, each with a cursor running along its top line, typing boulders that
# rain down on the gems below. Run in between the keystrokes.

c = C()
c.nook(2, 2)
for top in (2, 11):
    c.h(4, top, 33, ' ')
    c.p(4, top, '_')
    c.v(3, top, 8, 'w'); c.v(37, top, 8, 'w')
    c.rect(4, top + 1, 33, 6, ' ')
    c.h(4, top + 7, 33, ':')
    for x in range(6, 36, 4):
        c.p(x, top + 6, 'd')
    c.p(36, top + 6, ':'); c.p(37, top + 6, ':')
c.p(37, 19, 'X')
c.save('Carriage Return', '38-carriage-return.txt', about='a cursor types boulders onto the gems; run between the keystrokes',
       value='10 15', quota='10 11 12 13 14', time='150 140 130 120 110', seed=seeds(38),
       fill='boulder 20, diamond 4')

# ---- 32: Polarity, the lodestone ------------------------------------------------
# Upside-down bog pools: the gems lie on brick floors under a ceiling of mire, and
# you can't get in. Push the lodestone up and everything falls upward, through the
# mire, into the hall above. Push it down again before you go for the doors.

c = C()
c.nook(2, 2)
def cup(x, y, top):
    # a sealed box, mire for a roof; an open hall over it
    n = len(top)
    c.rect(x, y - 3, n + 2, 3, ' ')
    c.h(x, y - 4, n + 2, 'w')
    c.p(x, y - 3, ':')
    c.put(x, y, 'w' + 's' * n + 'w')
    c.put(x, y + 1, 'w' + ' ' * n + 'w')
    c.put(x, y + 2, 'w' + top + 'w')
    c.h(x, y + 3, n + 2, 'w')
cup(5, 8, 'dddd')
cup(14, 8, 'ddrdd')
cup(24, 8, 'dddd')
cup(8, 16, 'ddd')
cup(22, 16, 'drdd')
c.rect(33, 4, 3, 3, ':'); c.p(34, 5, '@')
c.rect(33, 13, 3, 3, ':'); c.p(34, 14, '@')
c.p(37, 19, 'X')
c.save('Polarity', '39-polarity.txt', about='push the lodestone up and the gems fall upward, through the mire',
       value='10 15', quota='14 15 16 17 17', time='150 140 130 120 110', seed=seeds(39),
       fill='boulder 24, diamond 3', mire=96)

# ---- intermission: Bell ---------------------------------------------------------

c = C(20, 12)
c.rect(8, 3, 4, 3, ':'); c.p(9, 4, 'P')
c.p(10, 11, 'X')
c.save('Bell', '40-bell.txt', about='intermission: output scrolling by fast, gems in every line',
       value='20 30', quota='8 9 10 11 12', time='30 28 26 24 22', seed=seeds(40),
       fill='boulder 30, diamond 40', scroll=9)

# ---- 33: Tail, scrolling and glitch ---------------------------------------------
# Output that never stops, and it's rotten: the new lines come in with glitch tiles
# in them as well as gems and stones.

c = C()
c.rect(16, 6, 7, 3, ':'); c.p(19, 7, 'P')
c.p(9, 21, 'X')
c.save('Tail', '41-tail.txt', about='output that never stops, and rotten bits in every line',
       value='10 15', quota='18 20 22 24 26', time='120 115 110 105 100', seed=seeds(41),
       fill='boulder 40, glitch 26, diamond 12', scroll=16)

# ---- 34: Teletype, the cursor and the lodestone --------------------------------
# The cursor types its boulders onto the gems below; turn the fall sideways with
# the lodestone and they pile up against the wall instead, and so do the gems.

c = C()
c.nook(2, 15)
c.h(3, 2, 35, ' ')
c.p(3, 2, '_')
c.v(2, 2, 11, 'w')
c.rect(3, 3, 35, 9, ' ')
c.h(2, 12, 37, 'w')
for x in range(6, 37, 3):
    c.p(x, 11, 'd')
c.p(37, 11, ':'); c.p(38, 11, ':'); c.p(2, 11, ':')
c.rect(33, 14, 3, 3, ':'); c.p(34, 15, '@')
c.rect(20, 14, 3, 3, ':'); c.p(21, 15, '@')
c.p(37, 19, 'X')
c.save('Teletype', '42-teletype.txt', about='turn the fall sideways and the typing piles up against the wall',
       value='10 15', quota='9 10 10 11 11', time='150 140 130 120 110', seed=seeds(42),
       fill='boulder 20, diamond 4')

# ---- 35: Core Dump, glitch, lodestone and fireflies ----------------------------
# Fireflies kept in rings of rotten bits, gems in sealed boxes that open upward
# through mire, and the lodestone to turn the fall.

c = C(base=':')
c.nook(2, 2)
def ring(x, y, w, h, fly):
    c.box(x, y, w, h, '?'); c.rect(x+1, y+1, w-2, h-2, ' '); c.p(x+1, y+1, fly)
ring(12, 2, 7, 4, 'f')
ring(26, 7, 7, 4, 'f')
ring(6, 13, 7, 4, 'f')
def cup(x, y, top):
    n = len(top)
    c.rect(x, y - 3, n + 2, 3, ' ')
    c.h(x, y - 4, n + 2, 'w')
    c.put(x, y, 'w' + 's' * n + 'w')
    c.put(x, y + 1, 'w' + ' ' * n + 'w')
    c.put(x, y + 2, 'w' + top + 'w')
    c.h(x, y + 3, n + 2, 'w')
cup(4, 8, 'ddd')
cup(17, 16, 'dddd')
cup(29, 16, 'ddd')
for x, y in ((22, 3), (35, 3), (14, 10), (36, 12), (3, 19), (25, 12), (10, 18), (24, 19), (2, 12), (37, 6)):
    c.p(x, y, 'd')
c.rect(33, 2, 3, 3, ':'); c.p(34, 3, '@')
c.rect(19, 9, 3, 3, ':'); c.p(20, 10, '@')
c.p(37, 19, 'X')
c.save('Core Dump', '43-core-dump.txt', about='fireflies in rings of rotten bits, and gems that fall upward',
       value='10 15', quota='12 13 14 15 15', time='150 140 130 120 110', seed=seeds(43),
       fill='boulder 30, diamond 6', mire=96)

# ---- 36: End of File, everything -------------------------------------------------
# The last of the engine's output, scrolling slowly: a cursor still typing, rotten
# bits, a firefly loose in the lines, the lodestone, and gems in every line.

c = C()
c.rect(4, 4, 5, 3, ':'); c.p(6, 5, 'P')
c.h(12, 9, 26, ' '); c.p(12, 9, '_')
c.rect(12, 10, 26, 3, ' ')
c.h(11, 13, 28, '?')
c.v(11, 9, 4, 'w')
for x in range(14, 38, 4):
    c.p(x, 12, 'd')
c.rect(26, 2, 7, 4, ':'); c.rect(27, 3, 5, 2, ' '); c.p(27, 3, 'f')
c.rect(3, 15, 3, 3, ':'); c.p(4, 16, '@')
c.p(30, 21, 'X')
c.save('End of File', '44-end-of-file.txt', about='the last of the output: everything this world has, scrolling by',
       value='10 15', quota='20 22 24 26 28', time='130 125 120 115 110', seed=seeds(44),
       fill='boulder 36, glitch 20, diamond 12', scroll=22)

# ---- intermission: Null -------------------------------------------------------------

c = C(20, 12, base=':')
c.nook(2, 2)
for y in (4, 7):
    c.h(1, y, 18, '?')
for x in (6, 12):
    c.v(x, 1, 10, '?')
for x, y in ((3, 5), (9, 2), (9, 5), (15, 2), (15, 5), (3, 9), (9, 9), (15, 9), (4, 6), (10, 6), (16, 6), (10, 9)):
    c.p(x, y, 'd')
c.p(18, 10, 'X')
c.save('Null', '45-null.txt', about='intermission: a maze of rotten bits, a gem in every cell',
       value='20 30', quota='7 8 8 9 9', time='30 28 26 24 22', seed=seeds(45))

if __name__ == '__main__':
    print('wrote caves 36 to 45')
