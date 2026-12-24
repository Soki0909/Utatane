"""Acting for the README's birds: one loop per figure, written as a script, turned into CSS keyframes.

Every bird is a rig (place, height, facing, squash, posture, tilt, legs, wing, eye, chirp), and every channel of every bird
shares the figure's loop, so that they stay in step. A loop ends as it began, and its first frame is also the still picture
that readers with reduced motion see."""
from kit import AMBER, NAVY, WHITE, BODY, n

IN, OUT, IO, HOLD = 'ease-in', 'ease-out', 'ease-in-out', 'step-end'

class Stage:
    def __init__(self, T): self.T, self.css, self.k = T, [], 0
    def anim(self, prop, kfs, fmt=lambda v: v):
        """kfs: (time, value, ease to the next). Returns the class that plays them."""
        near = lambda a, b: a == b or (type(a) is not str and all(abs(p - q) < 1e-6 for p, q in zip(*(v if isinstance(v, tuple) else (v,) for v in (a, b)))))
        kfs = [(t, kfs[0][1] if near(v, kfs[0][1]) else v, e) for t, v, e in kfs]
        if len({q[1] for q in kfs}) < 2: return ''
        assert kfs[0][0] == 0 and kfs[0][1] == kfs[-1][1], ('does not end as it began', prop, kfs[0], kfs[-1])
        assert kfs[-1][0] <= self.T + 1e-6, ('longer than the loop', kfs[-1][0], self.T)
        if kfs[-1][0] < self.T: kfs.append((self.T, kfs[-1][1], 'linear'))
        out, last = [], -1
        for t, v, e in kfs:
            p = max(round(t / self.T * 100, 2), last + .01 if last >= 0 else 0); last = p
            out.append(f'{n2(min(p, 100))}%{{{prop}:{fmt(v)};animation-timing-function:{e}}}')
        self.k += 1; c = f'a{self.k}'
        self.css.append(f'.{c}{{animation:{c} {self.T}s infinite}}@keyframes {c}{{{"".join(out)}}}')
        return c
    def fade(self, body, kfs, still=None):
        """body with an opacity over time: [(time, opacity, seconds to get there)], from the first one's value."""
        seq = [(0, kfs[0][1], 'linear')]
        for t, v, d in kfs[1:]: seq += [(t, seq[-1][1], IO), (t + d, v, 'linear')]
        c = self.anim('opacity', seq); o = kfs[0][1] if still is None else still
        return f'<g class="{c}"' + (f' opacity="{o}"' if o != 1 else '') + f'>{body}</g>'
    def move(self, body, kfs, prop=lambda v: f'translate({n(v[0])}px,{n(v[1])}px)', still=''):
        return f'<g class="{self.anim("transform", kfs, prop)}"{still}>{body}</g>'

def n2(v): return f'{v:.2f}'.rstrip('0').rstrip('.')

class Bird:
    STAND = 40                                     # how far the legs lift the body, in the icon's units
    def __init__(self, st, x, y, w, pose='sleep', face=1, body=WHITE, cut=NAVY, beak=AMBER, note=WHITE, slow=0):
        """The bird, w px wide, stands or lies at x, y. face 1 looks left, -1 right."""
        up = pose != 'sleep'
        self.st, self.X, self.Y, self.w, self.k, self.t, self.slow = st, x, y, w, w / 432, 0, slow
        self.col = body, cut, beak, note
        z = dict(x=0, y=0, f=face, s=(1, 1), p=self.STAND if up else 0, r=8 if up else 0, e=1 if up else 0, l=1 if up else 0, a=0, b=0, w=1, c=0)
        self.ch = {k: [(0, v, 'linear')] for k, v in z.items()}
    def now(self, c): return self.ch[c][-1][1]
    def to(self, c, v, d=0, at=None, ease=IO):
        t = self.t if at is None else at; q = self.ch[c]
        assert t >= q[-1][0] - 1e-6, ('goes back in time', c, t, q[-1])
        if d == 0: q[-1] = (*q[-1][:2], HOLD); q.append((t, v, 'linear')); return self
        q.append((t, q[-1][1], ease)); q.append((t + d, v, 'linear')); return self
    def at(self, t): assert t >= self.t - 1e-6, ('late', t, self.t); self.t = t; return self
    def wait(self, d): self.t += d; return self
    def face(self, f):
        if self.now('f') != f:
            self.to('s', (.82, 1.06), .09); self.to('f', f, at=self.t + .09); self.to('s', (1, 1), .12, self.t + .09); self.t += .21
        return self
    # -- acts
    def hop(self, dx, dy=0, h=26, d=.46, turn=True):
        if turn and dx: self.face(1 if dx < 0 else -1)
        t, k = self.t, self.k; x, y = self.now('x'), self.now('y')
        self.to('s', (1.1, .8), .15); self.to('s', (.92, 1.14), .1, t + .15, OUT); self.to('s', (1, 1), d * .6, t + .25)
        self.to('x', x + dx / k, d, t + .17, 'linear')
        top = min(y, y + dy / k) - h / k; self.to('y', top, d * .5, t + .17, OUT); self.to('y', y + dy / k, d * .5, t + .17 + d * .5, IN)
        for i, v in enumerate((-.5, 1)): self.to('w', v, .1, t + .2 + i * .14)
        e = t + .17 + d; self.to('s', (1.12, .82), .07, max(e, t + .25 + d * .6), OUT); self.to('s', (1, 1), .18, max(e, t + .25 + d * .6) + .07)
        self.t = max(e, t + .25 + d * .6) + .25; return self
    def fly(self, dx, dy=0, h=40, d=1.1):
        if dx: self.face(1 if dx < 0 else -1)
        t, k = self.t, self.k; x, y = self.now('x'), self.now('y')
        self.to('s', (1.12, .76), .18); self.to('s', (.92, 1.12), .1, t + .18, OUT); self.to('s', (1, 1), .2, t + .28)
        self.to('r', -4, .2, t + .2); self.to('l', .35, .15, t + .22)
        self.to('x', x + dx / k, d, t + .2, IO)
        top = min(y, y + dy / k) - h / k; self.to('y', top, d * .5, t + .2, OUT); self.to('y', y + dy / k, d * .5, t + .2 + d * .5, IN)
        i = 0
        while .22 + (i + 1) * .1 <= .2 + d: self.to('w', -.75 if i % 2 == 0 else 1, .1, t + .22 + i * .1, 'linear'); i += 1
        if i % 2: self.to('w', 1, .1, t + .22 + i * .1)
        self.to('r', 18, .16, t + .04 + d); self.to('l', 1, .12, t + .06 + d)
        e = t + .2 + d; self.to('s', (1.16, .76), .07, e, OUT); self.to('s', (.97, 1.05), .13, e + .07); self.to('s', (1, 1), .12, e + .2); self.to('r', 8, .2, e)
        self.t = e + .34; return self
    def walk(self, dx, speed=60, step=.2, bob=3):
        self.face(1 if dx < 0 else -1); d = max(2, round(abs(dx) / speed / step)) * step; t = self.t; m = round(d / step)
        self.to('x', self.now('x') + dx / self.k, d, t, 'linear'); y = self.now('y')
        for i in range(m):
            q = t + i * step; s = 1 if i % 2 else -1; end = i == m - 1
            self.to('a', 0 if end else 26 * s, step, q, 'linear'); self.to('b', 0 if end else -26 * s, step, q, 'linear')
            self.to('y', y - bob / self.k, step / 2, q, OUT); self.to('y', y, step / 2, q + step / 2, IN)
            self.to('r', 8 if end else 8 + 4 * s, step, q)
        self.t += d; return self
    def peck(self, times=2, deep=-24):
        for _ in range(times): self.to('r', deep, .11, ease=IN); self.to('r', 8, .16, self.t + .15, OUT); self.t += .36
        return self
    def look(self, r=-14, d=.8): self.to('r', r, .25); self.to('r', 8, .25, self.t + .25 + d); self.t += .5 + d; return self
    def blink(self): self.to('e', 0); self.to('e', 1, at=self.t + .13); self.t += .16; return self
    def shut(self): return self.to('e', 0)
    def open(self): return self.to('e', 1)
    def peek(self, d=.9): self.to('e', 1); self.to('e', 0, at=self.t + d); self.t += d; return self
    def chirp(self, times=2):
        for _ in range(times):
            self.to('r', 16, .08, ease=OUT); self.to('c', 1); self.to('c', 0, at=self.t + .2); self.to('r', 8, .14, self.t + .14); self.t += .38
        return self
    def doze(self, times=2):
        for i in range(times):
            self.to('e', 0, at=self.t + .55); self.to('r', -12 - 3 * i, 1.1, self.t, IN)
            self.to('r', 11, .12, self.t + 1.15, OUT); self.to('e', 1, at=self.t + 1.18); self.to('r', 8, .2, self.t + 1.3); self.t += 1.75
        return self
    def sleep(self):
        t = self.t; self.to('r', -8, .7, t, IN); self.to('e', 0, at=t + .45); self.to('p', 0, .4, t + .6, IN); self.to('l', 0, .4, t + .6, IN); self.to('r', 0, .45, t + .75)
        self.to('s', (1.1, .86), .14, t + .96, OUT); self.to('s', (1, 1), .5, t + 1.1); self.t = t + 1.65; return self
    def wake(self):
        t = self.t; self.to('e', 1); self.to('s', (1.12, .8), .13, t); self.to('p', self.STAND, .16, t + .13, OUT); self.to('l', 1, .16, t + .13, OUT)
        self.to('s', (.9, 1.18), .13, t + .13, OUT); self.to('s', (1, 1), .22, t + .26); self.to('r', 16, .16, t + .13); self.to('r', 8, .2, t + .32); self.t = t + .56; return self
    def flutter(self, m=4):
        for i in range(m): self.to('w', -.7 if i % 2 == 0 else 1, .09, self.t + i * .09, 'linear')
        self.t += m * .09; return self
    # -- drawing
    def __str__(self):
        st = self.st; body, cut, beak, note = self.col; q = {k: v[0][1] for k, v in self.ch.items()}
        def g(c, css, attr, inner, prop='transform'):
            cl = st.anim(prop, self.ch[c], css); return f'<g{f" class={chr(34)}{cl}{chr(34)}" if cl else ""}{attr}>{inner}</g>'
        F = lambda v: n2(v)
        show = lambda c, inner, on: g(c, lambda v: v if on else 1 - v, '' if (q[c] if on else 1 - q[c]) else ' opacity="0"', inner, 'opacity')
        eye = (show('e', f'<circle cx="148" cy="214" r="21" fill="{cut}"/>', True)
               + show('e', f'<path d="M120 212Q148 246 176 212" fill="none" stroke="{cut}" stroke-width="20" stroke-linecap="round"/>', False))
        wing = f'<g transform="translate(250 236)">' + g('w', lambda v: f'scaleY({F(v)})', '', f'<path d="M-4 -50 76 14 -4 78" fill="none" stroke="{cut}" stroke-width="44" stroke-linecap="round" stroke-linejoin="round"/>') + '</g>'
        chirp = '' if len(self.ch['c']) < 2 else show('c', f'<path d="M4 206-52 172M-10 246H-74M4 286-52 320" stroke="{note}" stroke-width="22" stroke-linecap="round"/>', True)
        torso = f'<path d="M98 208 34 246 98 278Z" fill="{beak}"/><path d="{BODY}" fill="{body}"/>{wing}{eye}{chirp}'
        torso = f'<g transform="translate(-250 -352)">{torso}</g>'
        if not up_ever(self): torso = f'<g class="breathe" style="animation-delay:-{self.slow}s">{torso}</g>'
        torso = g('r', lambda v: f'rotate({F(v)}deg)', f' transform="rotate({q["r"]})"' if q['r'] else '', torso)
        torso = g('p', lambda v: f'translateY({F(-v)}px)', f' transform="translate(0 {-q["p"]})"' if q['p'] else '', torso)
        legs = ''
        if up_ever(self):
            leg = lambda c, x: f'<g transform="translate({x} -62)">' + g(c, lambda v: f'rotate({F(v)}deg)', '', f'<path d="M0 0V62" stroke="{beak}" stroke-width="22"/>') + '</g>'
            legs = g('l', lambda v: f'scaleY({F(v)})', '' if q['l'] else ' transform="scale(1 0)"', leg('a', -22) + leg('b', 36))
        out = g('s', lambda v: f'scale({F(v[0])},{F(v[1])})', '', legs + torso)
        out = g('f', lambda v: f'scaleX({v})', f' transform="scale({q["f"]} 1)"' if q['f'] != 1 else '', out)
        out = g('y', lambda v: f'translateY({F(v)}px)', '', out); out = g('x', lambda v: f'translateX({F(v)}px)', '', out)
        return f'<g transform="translate({n(self.X)} {n(self.Y)}) scale({round(self.k, 4)})">{out}</g>'

def up_ever(b): return any(v[1] for v in b.ch['l'])
