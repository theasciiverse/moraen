# Drawing aid for Moraen's second world, the Fens: run it to rewrite caves/26 to 35.
# The text files are what the game loads. Every cave here is won at every level by
# the route bot in `cargo test` (src/bot.rs), so redraw, then run the tests.
#
# The world brings in, alone first, then paired, then mixed: mire (stones and gems
# sink through it), frost walls (they grow into any space beside them), rune keys
# and doors, and ice flow with its lever.
import os, random
OUT = os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', 'caves')

class C:
    def __init__(s, w=40, h=22, base='.'):
        s.W, s.H = w, h
        s.g = [[base] * w for _ in range(h)]
        for x in range(w): s.g[0][x] = s.g[h-1][x] = 'W'
        for y in range(h): s.g[y][0] = s.g[y][w-1] = 'W'
    def p(s, x, y, c):
        assert 0 < x < s.W-1 and 0 < y < s.H-1 or c in 'WX', (x, y, c)
        s.g[y][x] = c
    def put(s, x, y, txt):
        for i, c in enumerate(txt):
            if c != '_': s.p(x+i, y, c)
    def rows(s, x, y, lines):
        for j, l in enumerate(lines): s.put(x, y+j, l)
    def h(s, x, y, n, c):
        for i in range(n): s.p(x+i, y, c)
    def v(s, x, y, n, c):
        for i in range(n): s.p(x, y+i, c)
    def rect(s, x, y, w, h, c):
        for j in range(h): s.h(x, y+j, w, c)
    def box(s, x, y, w, h, c):
        s.h(x, y, w, c); s.h(x, y+h-1, w, c); s.v(x, y, h, c); s.v(x+w-1, y, h, c)
    def nook(s, x, y):
        s.rect(x-1, y-1, 3, 3, ':'); s.p(x, y, 'P')
    def pool(s, x, y, top, room=2, door='right'):
        # a bog pool: brick all round, the gems and stones in `top` resting on a
        # shelf of mire, an empty room under it they sink into, and a way in on
        # the floor of the room, dug through plain dirt
        n = len(top)
        s.h(x, y, n+2, 'w')
        s.put(x, y+1, 'w' + top + 'w')
        s.put(x, y+2, 'w' + 's'*n + 'w')
        for j in range(room):
            s.put(x, y+3+j, 'w' + ' '*n + 'w')
        s.h(x, y+3+room, n+2, 'w')
        dx = x+n+1 if door == 'right' else x
        s.p(dx, y+2+room, ':')
    def clear(s, x, y, r=1):
        # plain dirt round a spot, so the random fill never blocks it
        for j in range(y-r, y+r+1):
            for i in range(x-r, x+r+1):
                if 0 < i < s.W-1 and 0 < j < s.H-1 and s.g[j][i] == '.': s.g[j][i] = ':'
    def hall(s, x, y, w, h, door, dx, dy):
        # a rune hall: a brick room with a door of one colour in its wall, plain
        # dirt outside the door
        s.box(x, y, w, h, 'w'); s.rect(x+1, y+1, w-2, h-2, ':'); s.p(dx, dy, door)
        s.clear(dx, dy, 2)
    def save(s, name, file, **kw):
        head = [f'name: {name}', f"about: {kw['about']}", f"value: {kw['value']}",
                f"quota: {kw['quota']}", f"time: {kw['time']}", f"seed: {kw['seed']}"]
        if kw.get('fill'): head.append(f"fill: {kw['fill']}")
        for k in ('magic', 'amoeba', 'mire', 'scroll'):
            if k in kw: head.append(f'{k}: {kw[k]}')
        if s.W == 20: head.append('intermission: yes')
        rows = [''.join(r) for r in s.g]
        assert all(len(r) == s.W for r in rows)
        assert sum(r.count('P') for r in rows) == 1 and any('X' in r for r in rows)
        open(os.path.join(OUT, file), 'w').write('\n'.join(head) + '\ngrid:\n' + '\n'.join(rows) + '\n')

def seeds(n):
    r = random.Random(n)
    return ' '.join(str(r.randrange(256)) for _ in range(5))

# ---- 21: Fen, mire alone --------------------------------------------------------
# Six bog pools, roofed in brick: the gems on their mire shelves can't be dug to,
# only waited for. Dig into the room under a pool and the gems sink down to you,
# and so do the stones among them.

c = C()
c.nook(2, 2)
c.pool(6, 3, 'dddd')
c.pool(17, 3, 'drdd')
c.pool(28, 3, 'dddrd')
c.pool(5, 12, 'ddrdd')
c.pool(17, 13, 'dddd')
c.pool(28, 12, 'drddd')
c.p(37, 19, 'X')
c.save('Fen', '26-fen.txt', about='the bog keeps its gems; dig under and wait for them to sink',
       value='10 15', quota='13 14 15 16 17', time='150 140 130 120 110', seed=seeds(26),
       fill='boulder 26, diamond 4', mire=40)

# ---- 22: Pingo, frost walls alone ----------------------------------------------
# Galleries of open ice-caves with gems in them, a seed of frost at one end of each.
# The frost grows into every space it touches, so it creeps along a gallery as each
# gem leaves it, and into every tunnel dug beside it: dig your way in from the far
# end, and don't count on going back the way you came.

c = C()
c.nook(2, 2)
c.put(5, 4,  'x  d  d  d  d  d  ')
c.put(21, 8, '  d  d  d  d  d  x')
c.put(3, 12, 'x d d d d d d d d ')
c.put(20, 16, '  d  d  d  d  d  dx')
c.h(4, 5, 16, 'w'); c.h(21, 9, 17, 'w'); c.h(2, 13, 17, 'w'); c.h(20, 17, 18, 'w')
c.v(36, 2, 3, 'v'); c.v(12, 18, 2, 'v')
c.p(37, 19, 'X')
c.save('Pingo', '27-pingo.txt', about='frost creeps into every space; dig in from the far end',
       value='10 15', quota='16 17 18 19 20', time='150 140 130 120 110', seed=seeds(27),
       fill='boulder 22, diamond 3')

# ---- 23: Rune Hall, keys and doors alone ---------------------------------------
# Three halls of the old clan, each behind a rune door. The red key lies out in the
# till; the red hall holds the green key, the green hall the blue, and the blue hall
# opens on the doors out.

c = C()
c.nook(2, 2)
c.p(35, 3, '1'); c.clear(35, 3)
c.hall(4, 7, 10, 7, '4', 13, 10)
c.put(5, 8,  'dd::dd::')
c.put(5, 11, ':d:2::d:')
c.hall(15, 13, 11, 7, '5', 20, 13)
c.put(16, 14, 'd:::::::d')
c.put(16, 17, ':dd::3:dd')
c.hall(27, 11, 12, 10, '6', 32, 11)
c.put(29, 13, 'd::d::d')
c.put(29, 17, ':d::d::')
c.p(37, 18, 'X')
c.save('Rune Hall', '28-rune-hall.txt', about='a key for every door, and the key to the next behind it',
       value='10 15', quota='14 15 15 16 16', time='150 140 130 120 110', seed=seeds(28),
       fill='boulder 30, diamond 3')

# ---- 24: Ice Flow, the flows and their lever -----------------------------------
# Two long tunnels with a floor of moving ice, gems riding on them. The top one
# runs left and drops its gems into a pit you can dig to; the bottom one runs right,
# into a dead end. The lever turns both: pull it once the top one is empty.

c = C()
c.nook(2, 2)
# top tunnel: roof, gems riding, ice floor running left, a drop at its left end
c.h(9, 4, 28, 'w')
c.put(9, 5, 'w ddrddrdddrdd d dd dd'.ljust(27, ' ') + 'w')
c.put(9, 6, 'w' + '<' * 26 + 'w')
c.p(9, 5, ' '); c.p(9, 6, ' ')
c.rect(7, 6, 3, 4, ' '); c.h(6, 10, 5, 'w'); c.v(6, 6, 4, 'w')
c.p(10, 7, 'w'); c.v(10, 7, 3, 'w'); c.p(10, 9, ':')
# bottom tunnel: the same, running right into its end until the lever is pulled
c.h(5, 13, 28, 'w')
c.put(5, 14, 'w' + ' dd dd dd rd dd dd d d dd ' + 'w')
c.put(5, 15, 'w' + '>' * 26 + 'w')
c.p(5, 14, ' '); c.p(5, 15, ' ')
c.rect(3, 15, 3, 4, ' '); c.h(2, 19, 5, 'w'); c.v(2, 15, 4, 'w')
c.v(6, 16, 3, 'w'); c.p(6, 18, ':')
c.p(20, 10, '%')
c.p(37, 19, 'X')
c.save('Ice Flow', '29-ice-flow.txt', about='the ice still flows; pull the lever when the top run is done',
       value='10 15', quota='22 23 24 25 26', time='150 140 130 120 110', seed=seeds(29),
       fill='boulder 18, diamond 3')

# ---- intermission: Sump --------------------------------------------------------

c = C(20, 12)
c.nook(2, 9)
c.pool(3, 1, 'dddd', room=2)
c.pool(11, 1, 'ddddd', room=2, door='left')
c.p(18, 10, 'X')
c.save('Sump', '30-sump.txt', about='intermission: four pools draining fast',
       value='20 30', quota='7 7 8 8 8', time='30 28 26 24 22', seed=seeds(30), mire=128,
       fill='diamond 10')

# ---- 25: Palsa, mire and frost ------------------------------------------------
# Frost-heaved bog: the pools again, but seams of frost lie in the till between
# them, and any tunnel dug past a seam freezes shut behind you. Take the pools in
# an order that leaves you a way to the doors.

c = C()
c.nook(2, 2)
c.pool(6, 3, 'dddd')
c.pool(19, 3, 'ddrdd')
c.pool(31, 3, 'ddd')
c.pool(6, 13, 'drdd')
c.pool(19, 13, 'dddd')
c.pool(30, 13, 'dddr')
c.v(14, 2, 4, 'v'); c.v(27, 6, 4, 'v'); c.v(14, 14, 4, 'v'); c.v(27, 15, 4, 'v')
c.put(3, 10, 'x'); c.put(36, 10, 'x'); c.put(20, 11, 'x')
c.p(37, 19, 'X')
c.save('Palsa', '31-palsa.txt', about='the pools again, and frost that freezes every tunnel shut behind you',
       value='10 15', quota='16 17 18 19 20', time='160 150 140 130 120', seed=seeds(31),
       fill='boulder 24, diamond 4', mire=48)

# ---- 26: Undercroft, keys and flows ---------------------------------------------
# The keys are riding the ice. The red key comes to you on the top run; the green
# one rides away on the lower run until you pull the lever; the halls behind the
# doors hold the gems.

c = C()
c.nook(2, 2)
# the top run: keys and gems drop out at its left end into a pit with a way in
c.h(9, 4, 22, 'w')
c.put(9, 5, '  d 1 d d d')
c.put(9, 6, ' ' + '<' * 20 + 'w')
c.p(30, 5, 'w')
c.rect(7, 6, 3, 3, ' '); c.h(6, 9, 5, 'w'); c.v(6, 6, 3, 'w'); c.v(10, 7, 2, 'w'); c.p(10, 8, ':')
# the low run: runs right into its end until the lever turns it
c.h(13, 10, 24, 'w')
c.put(13, 11, ' d 2 d d d d')
c.put(13, 12, ' ' + '>' * 22 + 'w')
c.p(36, 11, 'w')
c.rect(11, 12, 3, 3, ' '); c.h(10, 15, 5, 'w'); c.v(10, 12, 3, 'w'); c.v(14, 13, 2, 'w'); c.p(14, 14, ':')
c.p(34, 2, '%'); c.clear(34, 2)
# the halls: red then green
c.hall(2, 16, 9, 5, '4', 6, 16)
c.put(3, 17, 'd:d:d:d'); c.put(3, 19, ':d:d:d:')
c.hall(18, 16, 12, 5, '5', 18, 18)
c.put(19, 17, 'dd::dd::dd'); c.put(19, 19, 'd::dd::dd:')
c.p(37, 19, 'X')
c.save('Undercroft', '32-undercroft.txt', about='the keys are riding the ice; the lever brings the far one home',
       value='10 15', quota='18 19 20 21 22', time='160 150 140 130 120', seed=seeds(32),
       fill='boulder 22, diamond 3')

# ---- 27: Flark, mire, keys and fireflies ----------------------------------------
# A wet hollow: the keys lie on the floors of the pools, where the bog drops gems
# and stones on whoever comes for them, and the fireflies have moved into the
# hollows round the pools.

c = C()
c.nook(2, 2)
c.pool(6, 3, 'drdd'); c.p(10, 7, '1')
c.pool(25, 3, 'ddrd'); c.p(29, 7, '2')
c.hall(15, 12, 11, 8, '4', 15, 15)
c.put(17, 13, 'd::d::d'); c.put(17, 15, ':d::d::'); c.put(17, 17, 'd::d::d')
c.hall(28, 12, 11, 8, '5', 28, 15)
c.put(30, 13, 'd::d::d'); c.put(30, 15, ':d::d::'); c.put(30, 17, 'd::d::d')
def hollow(x, y, w, h, fly):
    c.rect(x-1, y-1, w+2, h+2, ':'); c.rect(x, y, w, h, ' '); c.p(x, y, fly)
hollow(16, 3, 5, 3, 'f')
hollow(4, 14, 6, 3, 'f')
hollow(33, 8, 4, 2, 'f')
c.p(2, 19, 'X')
c.save('Flark', '33-flark.txt', about='the keys are in the bog, and fireflies in the hollows round it',
       value='10 15', quota='16 17 18 19 20', time='160 150 140 130 120', seed=seeds(33),
       fill='boulder 24, diamond 4', mire=40)

# ---- 28: The Old Halls, everything ----------------------------------------------
# The heart of the clan's halls: pools, a run of ice, three doors, frost seams and
# a butterfly in its cage. The gems are everywhere; the doors out are behind blue.

c = C()
c.nook(2, 2)
c.pool(6, 2, 'ddrdd'); c.p(11, 6, '1')
c.pool(30, 2, 'ddd')
c.h(17, 4, 13, 'w')
c.put(17, 5, ' d d 2 d d  w')
c.put(17, 6, ' ' + '<' * 11 + 'w')
c.rect(15, 6, 3, 3, ' '); c.h(14, 9, 5, 'w'); c.v(14, 6, 3, 'w'); c.v(18, 7, 2, 'w'); c.p(18, 8, ':')
c.hall(3, 11, 11, 6, '4', 8, 11)
c.put(4, 12, 'd:d:3:d:d'); c.put(4, 14, ':d:d:d:d:')
c.hall(16, 13, 10, 7, '5', 24, 13)
c.put(17, 14, 'dd::dd::'); c.put(17, 16, '::dd::dd'); c.put(17, 18, 'dd::dd::')
c.hall(28, 12, 11, 9, '6', 28, 14)
c.put(29, 13, 'd:d:d:d:d'); c.put(29, 16, ':d:d:d:d:')
c.p(37, 19, 'X')
c.v(36, 7, 3, 'v'); c.put(35, 11, 'x'); c.v(14, 14, 3, 'v')
c.rect(19, 10, 5, 3, ':'); c.rect(20, 11, 3, 1, ' '); c.p(20, 11, 'b'); c.h(19, 12, 5, 'w'); c.p(21, 9, 'r')
c.save('The Old Halls', '34-old-halls.txt', about='the heart of the clan\'s halls: every trick of the fens at once',
       value='10 15', quota='22 23 24 25 26', time='180 170 160 150 140', seed=seeds(34),
       fill='boulder 24, diamond 3', mire=48)

# ---- intermission: Meltwater ----------------------------------------------------

c = C(20, 12)
c.nook(2, 2)
c.h(4, 4, 15, 'w')
c.put(4, 5, ' dddddddddddd w')
c.put(4, 6, ' ' + '<' * 13 + 'w')
c.rect(2, 6, 3, 3, ' '); c.h(1, 9, 5, 'w'); c.v(5, 7, 2, 'w'); c.p(5, 8, ':')
c.put(8, 9, 'x'); c.put(15, 9, 'x')
c.p(18, 10, 'X')
c.save('Meltwater', '35-meltwater.txt', about='intermission: the thaw brings the gems down the ice',
       value='20 30', quota='9 10 10 11 11', time='30 28 26 24 22', seed=seeds(35),
       fill='diamond 8')

if __name__ == '__main__':
    print('wrote caves 26 to 35')
