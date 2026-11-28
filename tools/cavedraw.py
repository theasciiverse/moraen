# Drawing helpers for Moraen's cave design scripts (design_world2.py, design_world3.py).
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
