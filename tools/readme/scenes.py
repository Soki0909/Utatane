"""The little plays: each draws a w x h picture on a stage and lets the birds act out what its text says."""
import math
from kit import *
from stage import Bird, IN, OUT, IO

DAY, DUSK, NIGHT, WALL, OFF, SOFT, EGG, SUN = '#7db4ee', '#4674b4', '#17305a', '#0f2344', '#22406f', '#b9cdea', '#fff3d6', '#ffdc94'
NEST, LAMP = '#c9812a', '#ffd592'
STILL = (0, 0)

# ---- props
def box(x, y, w, h, inner): return f'<svg x="{n(x)}" y="{n(y)}" width="{n(w)}" height="{n(h)}">{inner}</svg>'
def stars(pts): return ''.join(rect(a, b, 3, 3, '#5f7fb0') for a, b in pts)
def cloud(x, y, k, fill='#c5def8'):
    return f'<path transform="translate({n(x)} {n(y)}) scale({round(k, 3)})" d="M0 0H150V-22H122V-44H56V-26H26V-14H0Z" fill="{fill}"/>'
def egg(x, y, k=1): return f'<ellipse cx="{n(x)}" cy="{n(y - 8 * k)}" rx="{n(6.4 * k)}" ry="{n(8.2 * k)}" fill="{EGG}"/>'
def nest(x, y, r, eggs, k, bird):
    """The eggs, the bird on them, and the rim in front."""
    return (''.join(egg(x + d, y - 1, k) for d in eggs) + str(bird)
            + f'<path d="M{n(x - r)} {n(y - 10)}Q{n(x)} {n(y + 14)} {n(x + r)} {n(y - 10)}L{n(x + r - 8)} {n(y + 3)}H{n(x - r + 8)}Z" fill="{NEST}"/>')
def house(st, x, y, cols, rows, pitch, size, lights):
    """A building whose lights follow `lights` (see Stage.fade)."""
    cells = ''.join(f'M{n(x + pitch * .6 + c * pitch)} {n(y + pitch * .7 + r * pitch)}h{size}v{size}h-{size}z' for r in range(rows) for c in range(cols))
    return (rect(x, y, cols * pitch + pitch * .2 + size, rows * pitch + pitch * .4 + size, WALL) + f'<path d="{cells}" fill="{OFF}"/>'
            + st.fade(f'<path d="{cells}" fill="{AMBER}"/>', lights))
def ground(w, h, sky, y): return rect(0, 0, w, h, sky) + rect(0, y, w, 6, AMBER)

# ---- section headings, 62 high
def wire(st, w, h):
    """Everyone is up and nobody works; one more lands, and the wire sags."""
    m = 5 if w > 200 else 4; gap = w / (m + 1.2); y = 46; kids = []
    for i in range(m):
        b = Bird(st, gap * (i + .7), y, 32, 'awake', -1 if i % 3 == 1 else 1); f = b.now('f')
        b.at(.6 + i * 1.1).look(-10 if i % 2 else 14, .6).blink().at(6.9 + i * .1).hop(0, 0, 5, .25).blink().face(-f).wait(.4).face(f); kids.append(b)
    far = 24 + gap * .65; late = Bird(st, w + 24, y, 32, 'awake'); late.at(5).fly(-far, 0, 22, 1.3).blink().chirp(2).wait(.5).fly(far, 0, 20, 1.2).face(1)
    line = f'<path d="M0 {y + 1.5}H{n(w)}" stroke="{AMBER}" stroke-width="4"/>'
    sag = [(0, STILL, IO), (6.6, STILL, OUT), (6.75, (0, 5), IO), (7, (0, 2), IO), (9.3, (0, 2), IO), (9.7, STILL, IO), (12, STILL, IO)]
    return rect(0, 0, w, h, DAY) + cloud(w * .1, 22, .28) + st.move(line + ''.join(map(str, kids)) + str(late), sag)

def panes(st, w, h):
    """Up, nodding, asleep."""
    p = w / 3; o = []
    acts = (lambda b: b.wait(.5).peck(3).look().hop(0, 0, 12).wait(.5).peck(2).blink().wait(.6).chirp(2),
            lambda b: b.wait(.4).doze(3).blink().wait(.4).doze(2), lambda b: b.at(4).peek(.7))
    for i, (sky, pose, act) in enumerate(zip((DAY, DUSK, NIGHT), ('awake', 'awake', 'sleep'), acts)):
        b = Bird(st, p / 2, 50, 44 if w > 200 else 38, pose); act(b); d = 2 if i else 0
        o.append(box(i * p + d, 0, p - d, h, ground(p, h, sky, 50) + (stars([(12, 12), (46, 20)]) if i == 2 else '') + str(b)))
    return ''.join(o)

def flight(st, w, h):
    """Across and back, past the sun."""
    a, z = w * .15, w * .85; b = Bird(st, a, 42, 42, 'awake', -1)
    b.wait(.6).look(16, .4).fly(z - a, 0, 9, 1.7).chirp(2).look(-12, .5).face(1).blink().wait(.3).fly(a - z, 0, 9, 1.7).face(-1).hop(0, 0, 10).chirp(1)
    return (rect(0, 0, w, h, DUSK) + f'<circle cx="{n(w / 2)}" cy="34" r="22" fill="{SUN}"/>' + rect(0, 54, w, 20, '#35619f')
            + rect(0, 42, w * .3, 6, AMBER) + rect(w * .7, 42, w * .3, 6, AMBER) + str(b))

def eggs(st, w, h):
    """Off the nest for a look at the eggs, then back to keep them warm."""
    x, y = w * .4, 50; b = Bird(st, x, y - 11, 46, 'awake'); d = w * .29
    b.wait(1).blink().wait(.4).hop(d, 11, 5).face(1).wait(.2).look(-20, 1).chirp(2).blink().look(-20, .5).hop(-d, -11, 5).blink().doze(1).wait(.3)
    return ground(w, h, DAY, y) + nest(x, y, 38, (-16, 0, 16), 1.2, b)

def run(st, w, h):
    """Crouch, dash, and up onto the block."""
    y, a = 50, 28; r = w - 74 - a; b = Bird(st, a, y, 40, 'awake', -1)
    b.wait(.5).look(-12, .3).to('s', (1.15, .74), .3).wait(.4).to('s', (1, 1), .15); t0 = b.t
    b.walk(r, 130, .12, 4).hop(42, -14, 5).chirp(3).blink().wait(.3).hop(-42, 14, 4).walk(-r, 70).face(-1)
    dust = ''.join(st.fade(rect(a - 16 + i * 26, y - 7 - i % 2 * 4, 5, 5, WHITE), [(0, 0, 0), (t0 + .1 + i * .2, .8, .05), (t0 + .2 + i * .2, 0, .35)]) for i in range(4))
    return ground(w, h, DAY, y) + rect(w - 48, y - 14, 38, 14, NAVY) + dust + str(b)

def swap(st, w, h):
    """Push the old block off; a new one drops in; hop on."""
    y, bx = 50, w * .55; b = Bird(st, w * .16, y, 40, 'awake', -1); near = bx - 31 - w * .16; push = w - bx + 6
    b.wait(.7).look(-8, .3).walk(near, 80).to('r', -16, .15); b.wait(.2).to('r', 8, .1); b.wait(.1); tp = b.t; b.walk(push * .55, 60); te = b.t
    b.look(-14, .3).walk(-push * .55, 80).face(-1); tn = b.t + .2; b.at(tn + .5).hop(0, 0, 5, .2).hop(31, -18, 4).chirp(2).hop(-31, 18, 3).walk(-near, 70).face(-1)
    block = lambda f: rect(bx, y - 18, 34, 18, f)
    drop = [(tn, (0, -60), IN), (tn + .35, STILL, OUT), (tn + .45, (0, -4), IN), (tn + .55, STILL, 'linear')]
    old = st.move(block('#8fb0dc'), [(0, STILL, 'linear'), (tp, STILL, 'linear'), (te, (push * .55, 0), OUT), (te + .5, (push + 40, 0), 'step-end'), (15.2, (push + 40, 0), 'step-end'), (15.4, STILL, 'linear')])
    new = st.fade(st.move(block(AMBER) + rect(bx, y - 18, 34, 4, LAMP), [(0, STILL, 'step-end'), (tn - .2, (0, -60), 'step-end')] + drop), [(0, 0, 0), (tn - .1, 1, .01), (15.3, 0, .5)])
    return ground(w, h, DUSK, y) + st.fade(old, [(0, 1, 0), (te + .6, 0, .01), (15.3, 1, .5)]) + new + str(b)

def edge(st, w, h):
    """To the edge, a look down, a wobble, and back."""
    y, end, a = 42, w * .66, w * .2; b = Bird(st, a, y, 42, 'awake', -1); d = end - a - 10
    b.wait(.6).walk(d, 45).look(-22, .9).to('r', -30, .2); b.wait(.2).flutter(8).to('r', 20, .2); b.wait(.3).to('r', 8, .2); b.wait(.3).blink().hop(-16, 0, 8).blink().walk(16 - d, 60).face(-1).wait(.3).chirp(1)
    return rect(0, 0, w, h, NIGHT) + stars([(w * .8, 14), (w * .9, 34), (w * .74, 30), (w * .4, 10)]) + rect(0, y, end, 6, AMBER) + str(b)

def keys(st, w, h):
    """At the keyboard; the keys go down."""
    y, m = 50, 6 if w > 200 else 5; g = (w - 40) / m; o = []; b = Bird(st, 34 + g * 1.5, y - 8, 40, 'awake'); press = {i: [] for i in range(m)}; b.wait(.5)
    for i, dx in ((0, 0), (0, g), (1, g), (2, 0), (2, -g), (1, -g)):
        if dx: b.hop(dx, 0, 7, .26, turn=False)
        press[i] += [b.t + .1, b.t + .46]; b.peck(2).wait(.2)
    # the beak reaches one and a half keys ahead of the feet
    b.wait(.2).look(14, .5).chirp(1)
    for i in range(m):
        k = rect(20 + i * g, y - 8, g - 4, 12, '#dfeafa'); hits = sorted(press[i])
        o.append(st.move(k, [(0, STILL, 'linear')] + [q for t in hits for q in ((t, STILL, IN), (t + .06, (0, 4), OUT), (t + .22, STILL, 'linear'))]) if hits else k)
    return rect(0, 0, w, h, DUSK) + rect(10, y - 1, w - 20, 8, NAVY) + ''.join(o) + str(b)

def climb(st, w, h):
    """Up the blocks one by one, down in one glide."""
    y, s, x0 = 54, 44 if w > 200 else 36, w * .3; b = Bird(st, w * .13, y, 31, 'awake', -1); f = x0 + s / 2 - w * .13
    b.wait(.5).hop(f, -9, 8).blink().hop(s, -9, 8).look(14, .3).hop(s, -9, 3).chirp(2).face(1).blink().fly(-f - 2 * s, 27, 3, 1.3).face(-1).peck(2)
    return (rect(0, 0, w, h, DAY) + ''.join(rect(x0 + i * s, y - 9 * (i + 1), s + (w if i == 2 else 0), 9 * (i + 1) + 20, c) for i, c in enumerate((LAMP, AMBER, '#f0a02e')))
            + rect(0, y, x0, 20, NAVY) + str(b))

# ---- how it sleeps and wakes
def watch(st, w, h):
    """The hand goes round while nobody asks for anything."""
    y = h - 18; b = Bird(st, w * .3, y, 46, 'awake', -1); b.wait(.6).look(12, .8).blink().doze(1).look(12, .8).blink().doze(1); x, r = w * .73, min(30, w * .2)
    hand = st.move(f'<path d="M0 0V{n(-r * .72)}" stroke="{NAVY}" stroke-width="4" stroke-linecap="round"/>', [(0, 0, 'linear'), (11, 360, 'step-end'), (11.1, 0, 'linear')], lambda v: f'rotate({v}deg)')
    ticks = ''.join(f'<path d="M0 {n(-r + 4)}v5" transform="rotate({i * 90})" stroke="{SOFT}" stroke-width="3"/>' for i in range(4))
    return ground(w, h, DUSK, y) + f'<g transform="translate({n(x)} 44)"><circle r="{n(r)}" fill="{WHITE}"/>{ticks}{hand}<circle r="3.5" fill="{AMBER}"/></g>' + str(b)
def check(st, w, h):
    """Four things to rule out, one after another."""
    y = h - 18; b = Bird(st, w * .27, y, 46, 'awake', -1); x = w * .54; q = w - x - 10; b.wait(.5); o = []
    for i in range(4):
        b.to('r', 18 - i * 7, .2).wait(.4); t = b.t; b.wait(.7); py = 20 + i * 15
        done = rect(x + 8, py, 9, 9, AMBER) + f'<path d="M{n(x + 10)} {py + 5}l2 2 4-5" fill="none" stroke="{NAVY}" stroke-width="2"/>'
        o.append(rect(x + 8, py, 9, 9, SOFT) + rect(x + 23, py + 3, (q - 32) * (.9, .6, .8, .7)[i], 4, '#8fb0dc') + st.fade(done, [(0, 0, 0), (t, 1, .1), (10.5, 0, .4)]))
    b.to('r', 8, .2).wait(.3).chirp(2).face(1).blink().face(-1).blink()
    return ground(w, h, DAY, y) + rect(x, 10, q, 68, WHITE) + ''.join(o) + str(b)
def sleep(st, w, h):
    y = h - 46; b = Bird(st, w * .4, y, 58, 'sleep'); b.at(1.6).wake().peck(2).look(14, .4).blink().doze(2).sleep()
    return (rect(0, 0, w, h, NIGHT) + stars([(16, 18), (w - 30, 26), (w * .55, 14)]) + house(st, -4, y, int(w / 13) + 1, 3, 13, 7, [(0, 0, 0), (1.8, 1, .3), (b.t - 1.1, 0, 1)])
            + rect(0, y, w, 6, AMBER) + str(b))
def wake(st, w, h):
    """Spoken to, it jumps up and the lights come on."""
    y = h - 46; b = Bird(st, w * (.55 if w > 120 else .7), y, 58 if w > 120 else 44, 'awake'); b.wait(.4).chirp(2).peck(2).blink().doze(1).sleep(); off = b.t; b.at(off + 2.6).wake().hop(0, 0, 8).chirp(1)
    say = st.fade(f'<path d="M12 12H{n(w * .66)}V36H34L24 45V36H12Z" fill="{WHITE}"/>' + Word('続きは？', 14 if w > 120 else 12, 'Bold').at(20, 29, NAVY), [(0, 1, 0), (off - 3, 0, .4), (off + 1.9, 1, .15)])
    return rect(0, 0, w, h, DAY) + house(st, -4, y, int(w / 13) + 1, 3, 13, 7, [(0, 1, 0), (off - 1, 0, .8), (off + 2.7, 1, .3)]) + rect(0, y, w, 6, AMBER) + str(b) + say

# ---- away from the desk
def ask(st, w, h):
    y = h - 14; b = Bird(st, w * .26, y, 34, 'awake', -1); b.wait(.8).look(14, .8).blink().look(14, 1).face(1).look(0, .5).face(-1).blink().hop(0, 0, 6); x = w * .48
    dot = st.fade(f'<circle cx="{n(w - 8)}" cy="10" r="4.5" fill="{AMBER}"/>', [(0, 1, 0), (2, .25, .4), (2.6, 1, .4), (5, .25, .4), (5.6, 1, .4)])
    return (ground(w, h, NIGHT, y) + f'<path d="M{n(x)} 10H{n(w - 8)}V42H{n(x)}Z" fill="#2a2413" stroke="{AMBER}" stroke-width="1.5"/>' + rect(x + 6, 17, w - x - 26, 3, WHITE)
            + rect(x + 8, 27, 14, 9, '#5b7fb5') + rect(x + 27, 27, 14, 9, '#8fb8ee') + dot + str(b))
def queue(st, w, h):
    """Busy pecking while the next letters line up behind."""
    y = h - 14; b = Bird(st, w * .28, y, 34, 'awake'); b.wait(.3).peck(3).blink().peck(3).look(14, .3).peck(4).wait(.4).peck(3)
    def letter(x, kfs): return st.move(rect(x, y - 17, 20, 14, WHITE) + f'<path d="M{n(x)} {n(y - 17)}l10 8 10-8" fill="none" stroke="{NAVY}" stroke-width="2"/>', kfs)
    one = [(0, STILL, IO), (4.4, STILL, IO), (4.9, (0, -16), IO), (5.4, (-w * .2, -14), 'step-end'), (5.41, (w * .8, 0), 'linear'), (8, (w * .8, 0), OUT), (8.8, STILL, 'linear')]
    return ground(w, h, DUSK, y) + letter(w * .5, one) + letter(w * .5 + 23, [(0, STILL, IO), (6.2, STILL, IO), (6.5, (0, -4), IO), (6.8, STILL, IO)]) + str(b)
def limit(st, w, h):
    """Asleep until the gauge is full again."""
    y = h - 14; b = Bird(st, w * .3, y, 34, 'sleep'); b.at(7).wake().chirp(1).peck(2).hop(0, 0, 8).doze(1).sleep(); x, L = w * .54, w * .38
    bar = st.move(rect(x, 24, L, 9, AMBER), [(0, .12, 'linear'), (.8, .12, 'linear'), (6.8, 1, 'linear'), (12.8, 1, IO), (13.6, .12, 'linear')], lambda v: f'scaleX({v})', f' style="transform-origin:{n(x)}px 0;transform:scaleX(.12)"')
    return ground(w, h, NIGHT, y) + stars([(12, 12), (w * .4, 16)]) + rect(x, 24, L, 9, OFF) + bar + str(b)
def show(st, w, h):
    """Looking at the page it made."""
    y = h - 14; b = Bird(st, w * .22, y, 32, 'awake', -1); b.wait(.4).look(12, .8).blink().hop(0, 0, 10).chirp(1).look(12, 1).blink().look(-8, .4); x = w * .44; q = w - x - 6
    ball = st.move(f'<circle cx="{n(x + 12)}" cy="36" r="5" fill="{AMBER}"/>', [(0, STILL, IO), (3.5, (q * .56, -6), IO), (7, STILL, IO), (10.5, (q * .56, -6), IO), (14, STILL, IO)])
    return ground(w, h, DAY, y) + rect(x, 9, q, 38, WHITE) + rect(x, 9, q, 9, NAVY) + ''.join(rect(x + 4 + i * 6, 12, 3, 3, SOFT) for i in range(3)) + rect(x + 6, 41, q - 12, 2, SOFT) + ball + str(b)

def share(st, w, h):
    """What is sent on the phone shows on both screens at once."""
    y = h - 14; b = Bird(st, w * .63, y, 28, 'awake', -1); b.wait(.6).look(-12, .4).peck(2).chirp(1).face(1).look(12, .7).blink().face(-1).wait(.6).blink(); px, pw, fx, fw = 8, w * .42, w * .8, w * .15
    row = lambda x, q, i, k, f: rect(x + 4, 17 + i * 7, (q - 8) * k, 3.5, f)
    new = [(0, 0, 0), (2.6, 1, .15), (10.5, 0, .5)]
    return (ground(w, h, DUSK, y) + rect(px, 10, pw, 34, WHITE) + rect(px + pw / 2 - 3, 44, 6, 10, SOFT) + rect(px + pw / 2 - 12, 54, 24, 3, SOFT) + rect(fx, 12, fw, 38, WHITE)
            + ''.join(row(x, q, i, k, '#8fb0dc') for x, q in ((px, pw), (fx, fw)) for i, k in enumerate((.9, .6))) + st.fade(row(px, pw, 2, .75, AMBER) + row(fx, fw, 2, .75, AMBER), new) + str(b))
def bell(st, w, h):
    """The notice drops in, and the sleeper looks up."""
    y = h - 14; b = Bird(st, w * .26, y, 34, 'sleep'); b.at(2.4).wake().face(-1).chirp(2).look(12, .8).blink().face(1).doze(1).sleep(); x, q = w * .5, w * .4
    note = rect(4, 8, q - 8, 15, AMBER) + rect(8, 12, (q - 16) * .5, 2.5, NAVY) + rect(8, 17, (q - 16) * .8, 2.5, NAVY)
    drop = [(0, (0, -30), IO), (1.9, (0, -30), OUT), (2.3, STILL, IO), (7.6, STILL, IN), (8, (0, -30), 'linear')]
    return ground(w, h, NIGHT, y) + stars([(12, 12), (w * .38, 20)]) + rect(x, 10, q, y - 10, WHITE) + ''.join(rect(x + 7, 38 + i * 8, (q - 14) * k, 3.5, '#8fb0dc') for i, k in enumerate((.9, .6, .8)) if 45 + i * 8 < y) + box(x, 10, q, y - 10, st.move(note, drop, still=' transform="translate(0 -30)"')) + str(b)

# ---- old conversations
def keepsake(st, w, h):
    """An egg on two strings: one is cut, and the other holds."""
    cx, dx, L, top, cut = w * .5, min(34, w * .24), 46, 46, 3.6; a0 = math.degrees(math.asin(dx / L)); ey = top + L * math.cos(math.radians(a0))
    swing = [(0, a0, 'linear'), (cut, a0, IO)] + [(cut + .5 + i * .5, v, IO) for i, v in enumerate((-22, 14, -8, 4, 0))] + [(11, 0, IO), (12, a0, 'linear')]
    hold = f'<path d="M0 0V{L}" stroke="{NAVY}" stroke-width="2"/><ellipse cy="{L + 13}" rx="12" ry="15" fill="{EGG}"/>'
    b = Bird(st, cx, 40, 34, 'awake'); b.wait(.6).blink().at(cut + .05).hop(0, 0, 3, .3).flutter(4).look(-24, 1).blink().chirp(1).look(-20, .5).blink()
    return (rect(0, 0, w, h, DAY) + cloud(w * .62, h - 8, .3) + rect(cx - dx - 12, 40, dx * 2 + 24, 6, AMBER)
            + st.fade(f'<path d="M{n(cx - dx)} {top}L{n(cx)} {n(ey)}" stroke="{NAVY}" stroke-width="2"/>', [(0, 1, 0), (cut, 0, .06), (12.1, 1, .4)])
            + f'<g transform="translate({n(cx + dx)} {top})">' + st.move(hold, swing, lambda v: f'rotate({n(v)}deg)', f' transform="rotate({n(a0)})"') + '</g>' + str(b))
def find(st, w, h):
    y = h - 16; o = []
    for i in range(3):
        b = Bird(st, w * (.2 + .3 * i), y, min(40, w * .26), 'awake' if i == 1 else 'sleep', slow=i); o.append(b)
        if i == 1: b.wait(.5).look(12, .4).face(-1).look(-10, .5).face(1).look(-10, .5).hop(0, 0, 10).chirp(1).blink()
        else: b.at(6.3).peek(.8)
    return ground(w, h, DAY, y) + cloud(w * .55, 34, .3) + ''.join(map(str, o))
def search(st, w, h):
    """Along the lines with a lamp, until one lights up."""
    y, m = h - 16, int(w / 13); b = Bird(st, 24, y, 38, 'awake', -1); go = w - 60; b.wait(.6).look(-14, .2).face(-1); t0 = b.t
    b.walk(go, go / 4); t1 = b.t; b.look(-20, .3).hop(0, 0, 12).chirp(2); t2 = b.t; b.walk(-go, max(90, go / 3)); t3 = b.t; b.face(-1)
    lines = ''.join(rect(8 + i * 13, 12 + j * 10, 9, 4, '#33558c') for i in range(m) for j in range(3))
    beam = st.move(rect(10, 6, 30, 34, SUN, ' opacity=".35"'), [(0, STILL, 'linear'), (t0, STILL, 'linear'), (t1, (go, 0), 'linear'), (t2, (go, 0), 'linear'), (t3, STILL, 'linear')])
    hit = 8 + int((go + 12) / 13) * 13
    return ground(w, h, NIGHT, y) + lines + beam + st.fade(rect(hit, 22, 22, 4, AMBER), [(0, 0, 0), (t1 - .1, 1, .1), (t2, 0, .5)]) + str(b)

# ---- five rooms
def split(st, w, h):
    o = []
    for i in range(2):
        b = Bird(st, w * (.25 + .5 * i), h - 14, 32, 'awake', 1 if i else -1); b.at(.5 + i * 2).peck(2).look().at(6 + i * .5).chirp(1).blink().hop(0, 0, 8)
        o += [rect(w * .5 * i, 0, w * .5, h, DAY if i else DUSK), str(b)]
    return ''.join(o) + rect(0, h - 14, w, 6, AMBER) + rect(w / 2 - 2, 0, 4, h, WALL)
def gauge(st, w, h):
    """Up and down the bars."""
    g, hs = w * .13, (20, 32, 13, 26); X = lambda i: w * .14 + i * g * 1.45 + g / 2; b = Bird(st, X(0), h - 14 - hs[0], 26, 'awake', -1); b.wait(.6).blink()
    for i in (1, 2, 3): b.hop(X(i) - X(i - 1), hs[i - 1] - hs[i], 7, .4).look(-12, .3)
    b.face(1).fly(X(0) - X(3), hs[3] - hs[0], 4, .9).face(-1)
    return rect(0, 0, w, h, DUSK) + ''.join(rect(X(i) - g / 2, h - 14 - v, g, v, AMBER if i % 2 else LAMP) for i, v in enumerate(hs)) + rect(0, h - 14, w, 6, NAVY) + str(b)
def diff(st, w, h):
    y = h - 14; b = Bird(st, w * .24, y, 32, 'awake', -1); b.wait(.5).look(-10, .7).peck(2).look(14, .6).blink().peck(2).chirp(1); x = w * .47
    rows = ''.join(rect(x + 6, 14 + i * 9, 4, 4, f) + rect(x + 13, 14 + i * 9, (w - x - 28) * k, 4, f) for i, (f, k) in enumerate(((SOFT, .8), ('#d8685f', .9), ('#4fa36a', 1), ('#4fa36a', .6))))
    return ground(w, h, NIGHT, y) + rect(x, 7, w - x - 7, h - 21, WHITE) + rows + str(b)
def handoff(st, w, h):
    """A letter wakes the other one; the answer comes back."""
    y = h - 14; a = Bird(st, w * .2, y, 32, 'awake', -1); z = Bird(st, w * .8, y, 32, 'sleep'); a.wait(.6).look(-14, .3).peck(1); t = a.t
    z.at(t + .7).wake().peck(3).wait(.2); u = z.t; z.hop(0, 0, 6).blink().doze(1).sleep(); a.chirp(1).at(u + .7).hop(0, 0, 8).blink(); g = w * .32
    mail = rect(w * .34 - 9, y - 16, 18, 12, WHITE) + f'<path d="M{n(w * .34 - 9)} {n(y - 16)}l9 7 9-7" fill="none" stroke="{NAVY}" stroke-width="2"/>'
    path = [(0, STILL, IO), (t, STILL, OUT), (t + .35, (g / 2, -16), IN), (t + .7, (g, 0), 'linear'), (u, (g, 0), OUT), (u + .35, (g / 2, -16), IN), (u + .7, STILL, 'linear')]
    return ground(w, h, DUSK, y) + st.move(mail, path) + str(a) + str(z)
def lamp(st, w, h):
    """A pull on the cord: on while it is needed, off afterwards."""
    y = h - 14; b = Bird(st, w * .5, y, 32, 'awake'); b.wait(1); on = b.t + .4; b.hop(0, 0, 14, .4).blink().peck(3).look().peck(2); off = b.t + .4; b.hop(0, 0, 14, .4).blink().doze(1)
    pull = [(0, STILL, IO)] + [q for t in (on, off) for q in ((t - .1, STILL, IO), (t, (0, 4), IO), (t + .2, STILL, IO))]
    glow = st.fade(f'<path d="M{n(w * .36)} 16H{n(w * .64)}L{n(w * .86)} {y}H{n(w * .14)}Z" fill="{SUN}" opacity=".45"/>', [(0, 0, 0), (on, 1, .08), (off, 0, .1)])
    cord = lambda x, a, z: f'<path d="M{n(w * x)} {a}V{z}" stroke="{WHITE}" stroke-width="2"/>'
    return ground(w, h, NIGHT, y) + glow + cord(.5, 0, 8) + st.move(cord(.58, 14, 24), pull) + rect(w * .36, 8, w * .28, 8, AMBER) + str(b)

# ---- promises
def wait(st, w, h):
    """The question stays open: it looks, and does not answer."""
    y = h - 18; b = Bird(st, w * .3, y, 46, 'awake', -1); b.wait(.6).look(12, 1).blink().face(1).look(0, .8).blink().face(-1).look(12, 1).blink().wait(.4).doze(1).look(10, .5); x = w * .52
    cur = st.fade(rect(x + 26, 34, 12, 5, NAVY), [(0, 1, 0)] + [z for i in range(5) for z in ((1 + i * 2.4, 0, .05), (2.2 + i * 2.4, 1, .05))])
    return ground(w, h, DAY, y) + f'<path d="M{n(x)} 12H{n(w - 10)}V48H{n(x + 14)}L{n(x)} 56Z" fill="{WHITE}"/>' + Word('?', 26, 'Black').at(x + 9, 40, NAVY) + cur + str(b)
def brood(st, w, h):
    y, x = h - 18, w * .5; b = Bird(st, x, y - 13, 54, 'awake'); b.wait(1.4).look(-16, .6).face(-1).look(-16, .6).face(1).flutter(4).doze(1).blink().hop(0, 0, 12).chirp(1)
    return ground(w, h, NIGHT, y) + stars([(14, 14), (w - 24, 22), (w * .7, 10)]) + nest(x, y, 42, (-20, -7, 7, 20), 1.3, b)
def key(st, w, h):
    """Its back to the key, and its eyes shut."""
    y = h - 18; b = Bird(st, w * .3, y, 46, 'awake'); b.wait(.8).blink().shut().wait(1.2).open().look(12, .4).walk(-w * .07, 30).wait(.4).shut().wait(1.4).open().walk(w * .07, 30).face(1).blink().chirp(1)
    sway = [(i * 1.75, 7 if i % 2 == 0 else -7, IO) for i in range(9)]
    k = (f'<g transform="translate({n(w * .76)} 0)">' + st.move(f'<path d="M0 0V16M0 34V58M0 46H9M0 55H9" stroke="{AMBER}" stroke-width="5"/><circle cy="25" r="9" fill="none" stroke="{AMBER}" stroke-width="5"/>', sway, lambda v: f'rotate({v}deg)') + '</g>')
    return ground(w, h, DUSK, y) + k + str(b)
def shutter(st, w, h):
    """It pulls the shutter down, and up again for itself."""
    y, x, q = h - 18, w * .2, w * .6; b = Bird(st, w * .5, y, 44, 'awake'); b.wait(1).look(14, .5); t = b.t + .4; b.hop(0, 0, 12, .4).at(t + 4.3).blink().hop(0, 0, 8).chirp(1).peck(2)
    slats = ''.join(rect(0, i * 8 - 14, q, 7, NEST) for i in range(12)); up = (0, -(y - 8) + 4)
    move = [(0, up, IO), (t, up, IN), (t + .5, STILL, OUT), (t + .6, (0, -4), IN), (t + .7, STILL, 'linear'), (t + 3.4, STILL, IO), (t + 4.1, up, 'linear')]
    return (ground(w, h, NIGHT, y) + stars([(10, 14), (w - 16, 30), (w - 12, 60)]) + rect(x, 8, q, y - 8, SUN) + str(b)
            + box(x, 8, q, y - 8, st.move(slats, move, still=f' transform="translate(0 {n(up[1])})"')) + f'<path d="M{n(x)} {y}V8H{n(x + q)}V{y}" fill="none" stroke="{WHITE}" stroke-width="4"/>')
