"""Shared pieces of the README figures: colours, lettering, the bird and the city.

The world comes from assets/icon.svg: a bird asleep on a cursor. Its wing is the prompt's ">", its perch the "_".
A lit window is 1 MB of memory. The light theme is the afternoon, the dark theme the night."""
import os
from functools import lru_cache
from fontTools.pens.recordingPen import DecomposingRecordingPen
from fontTools.ttLib import TTFont

NAVY, WHITE, AMBER = '#1c3761', '#f4f7fb', '#ffb84d'      # assets/icon.svg
SANS = '-apple-system,BlinkMacSystemFont,"Segoe UI","Noto Sans",Helvetica,Arial,sans-serif'
THEME = {
    'light': dict(ink='#1f2328', muted='#59636e', rule='#b9c6d8', num='#2c5aa0', body=NAVY, cut='#ffffff', perch='#f0a02e',
                  sky='#9cc6f2', title=NAVY, on=NAVY, orb='#ffe6ad', far='#86b5e8', lamp='#a9cdf5', bits='#ffffff'),
    'dark': dict(ink='#f0f6fc', muted='#9198a1', rule='#3a4a63', num='#8fb8ee', body=WHITE, cut='#0d1117', perch=AMBER,
                 sky='#142b50', title=AMBER, on=WHITE, orb='#ffdc94', far='#1d3a69', lamp='#c98f43', bits='#7f9cc7'),
}

FONTS = os.environ.get('UTATANE_FONTS') or os.path.expandvars(r'%LOCALAPPDATA%\Microsoft\Windows\Fonts')
@lru_cache
def font(weight):
    f = TTFont(os.path.join(FONTS, f'MPLUSRounded1c-{weight}.ttf'))
    return f, f.getGlyphSet(), f.getBestCmap()

def n(v): return f'{v:.1f}'.rstrip('0').rstrip('.')

class Word:
    """Display lettering as an outline (M PLUS Rounded 1c, OFL), with its width and the height of its top edge."""
    def __init__(self, s, size, weight='ExtraBold', track=0):
        f, glyphs, cmap = font(weight); k = size / 1000
        self.d, self.pts, x = [], [], 0
        for ch in s:
            g = glyphs[cmap[ord(ch)]]; pen = DecomposingRecordingPen(glyphs); g.draw(pen); cur = None
            P = lambda p: (x + p[0] * k, -p[1] * k)
            for op, a in pen.value:
                if op in ('moveTo', 'lineTo'):
                    q = P(a[0]); self.d.append(('M' if op == 'moveTo' else 'L') + f'{n(q[0])} {n(q[1])}'); self.pts.append(q); cur = a[0]
                elif op == 'qCurveTo':
                    if a[-1] is None:                      # a contour without a point on the curve: start halfway
                        cur = ((a[-2][0] + a[0][0]) / 2, (a[-2][1] + a[0][1]) / 2); a = (*a[:-1], cur)
                        q = P(cur); self.d.append(f'M{n(q[0])} {n(q[1])}'); self.pts.append(q)
                    for i, c in enumerate(a[:-1]):
                        e = a[-1] if i == len(a) - 2 else ((c[0] + a[i+1][0]) / 2, (c[1] + a[i+1][1]) / 2)
                        q, r = P(c), P(e); self.d.append(f'Q{n(q[0])} {n(q[1])} {n(r[0])} {n(r[1])}')
                        m = ((cur[0] + 2*c[0] + e[0]) / 4, (cur[1] + 2*c[1] + e[1]) / 4); self.pts += [P(m), r]; cur = e
                elif op == 'closePath': self.d.append('Z')
            x += g.width * k + track
        self.w = x - track
    def top(self, a, b): return min(y for x, y in self.pts if a <= x <= b)
    def at(self, x, y, fill, anchor='start'):
        x -= {'start': 0, 'middle': self.w / 2, 'end': self.w}[anchor]
        return f'<path transform="translate({n(x)} {n(y)})" fill="{fill}" d="{"".join(self.d)}"/>'

def text(x, y, s, size, fill, anchor='start', weight=400):
    return f'<text x="{n(x)}" y="{n(y)}" font-size="{size}" fill="{fill}" text-anchor="{anchor}" font-weight="{weight}">{s}</text>'

def rect(x, y, w, h, fill, more=''): return f'<rect x="{n(x)}" y="{n(y)}" width="{n(w)}" height="{n(h)}" fill="{fill}"{more}/>'

BODY = 'M82 248C82 158 146 96 232 96 310 96 354 140 376 200 394 250 426 304 466 352H214C134 352 82 312 82 248Z'
def bird(x, y, w, pose='sleep', body=WHITE, cut=NAVY, beak=AMBER, delay=0, flip=False):
    """The icon's bird, w wide, its belly on y and its middle on x."""
    k = w / 432
    eye = {'sleep': f'<path d="M120 212Q148 246 176 212" fill="none" stroke="{cut}" stroke-width="20" stroke-linecap="round"/>',
           'nod': f'<path d="M122 222H174" fill="none" stroke="{cut}" stroke-width="20" stroke-linecap="round"/>',
           'awake': f'<circle cx="148" cy="214" r="21" fill="{cut}"/>'}[pose]
    parts = (f'<path d="M98 208 34 246 98 278Z" fill="{beak}"/><path d="{BODY}" fill="{body}"/>'
             f'<path d="M246 186 326 250 246 314" fill="none" stroke="{cut}" stroke-width="44" stroke-linecap="round" stroke-linejoin="round"/>{eye}')
    lift, legs, tilt = 0, '', {'sleep': 0, 'nod': -4, 'awake': 9}[pose]
    if pose == 'awake':
        lift = 46
        legs = f'<path d="M226 330V398M286 330V398" stroke="{beak}" stroke-width="22"/>'
    s = f'{round(-k if flip else k, 4)} {round(k, 4)}'
    return (f'<g transform="translate({n(x)} {n(y)}) scale({s}) translate(-250 {-352 - lift})">{legs}'
            f'<g class="{"look" if pose == "awake" else "breathe"}" style="animation-delay:{-delay}s"><g transform="rotate({tilt} 250 330)">{parts}</g></g></g>')

def windows(x, y, cols, count, total, pitch, size, lit, off):
    """total windows, the first `count` of them lit from the bottom left; a part of a window for a part of a MB."""
    rows = -(-total // cols); on, dark = [], []
    for i in range(total):
        r, c = divmod(i, cols); px, py = x + c * pitch, y + (rows - 1 - r) * pitch
        part = max(0, min(1, count - i))
        if part < 1: dark.append(f'M{n(px)} {n(py)}h{size}v{size}h-{size}z')
        if part > 0: on.append(f'M{n(px)} {n(py)}h{n(size*part)}v{size}h-{n(size*part)}z')
    return f'<path d="{"".join(dark)}" fill="{off}"/><path d="{"".join(on)}" fill="{lit}"/>'

CSS = f'''svg{{font-family:{SANS}}}
.breathe{{transform-box:fill-box;transform-origin:50% 100%;animation:b 4.6s ease-in-out infinite}}
@keyframes b{{50%{{transform:scale(1.015,.955)}}}}
.look{{transform-box:fill-box;transform-origin:60% 100%;animation:l 7s ease-in-out infinite}}
@keyframes l{{0%,38%,62%,100%{{transform:none}}42%,46%{{transform:rotate(-13deg)}}50%{{transform:rotate(-3deg)}}54%,58%{{transform:rotate(-13deg)}}}}
@media (prefers-reduced-motion:reduce){{*{{animation:none!important}}}}'''

def svg(w, h, *parts):
    return (f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {w} {h}" width="{w}" height="{h}">\n<style>{CSS}</style>\n' + '\n'.join(parts) + '\n</svg>\n')
