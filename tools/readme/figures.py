"""Draws every figure of the README into docs/readme, and their alt texts and links into github-readme-svg.config.json.

    python tools/readme/figures.py [name ...]        see docs/DEVELOPMENT.md"""
import sys
sys.dont_write_bytecode = True
import base64, io, json, math, os, re
import scenes as sc
from kit import *
from scenes import DAY, DUSK, EGG, NIGHT, OFF, SOFT, STILL, SUN, WALL, box, cloud, house, stars
from stage import Bird, Stage, IN, OUT, IO

ROOT = os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', '..'); OUT_DIR = os.path.join(ROOT, 'docs', 'readme')
TIERS = {'narrow': 324, 'compact': 460, 'mid': 620, 'wide': 838}
FIGS, ALT = {}, {}

def fig(name, alt, tiers=TIERS, **opt):
    def add(f): FIGS[name] = (f, tiers); ALT[name] = dict(alt=alt, **opt); return f
    return add
def page(st, W, H, *parts):
    body = '\n'.join(str(p) for p in parts)                      # drawing a bird writes its keyframes, so the style comes last
    return svg(W, round(H), body, f'<style>{"".join(st.css)}</style>')

# ---- text
def width(s, size):
    return sum(1 if ord(ch) > 0x2fff else .62 if ch.isupper() or ch in 'mwMW%—' else .32 if ch in ' .,:;il|()`\'' else .56 for ch in s) * size
def para(x, y, s, size, fill, maxw, lh=1.6, weight=400, anchor='start'):
    """s breaks only at |. Returns the lines, and the baseline of the line after the last."""
    s = re.sub(r'(?<=[ぁ-んァ-ヶー一-龥])\|(?=[A-Za-z0-9])', '| ', s)      # a space between Japanese and Latin, unless a line breaks there
    out, line = [], ''
    for part in s.split('|'):
        if line and width(line + part, size) > maxw: out.append(line.rstrip()); line = part.lstrip()
        else: line += part
    out.append(line)
    return ''.join(text(x, y + i * size * lh, l, size, fill, anchor, weight) for i, l in enumerate(out)), y + len(out) * size * lh
def fit(s, size, maxw, weight='ExtraBold'):
    w = Word(s, size, weight); return w if w.w <= maxw else Word(s, size * maxw / w.w, weight)
def arrow(x, y, d='right', fill=WHITE):
    r = {'right': 0, 'down': 90, 'left': 180, 'up': -90, 'out': -45}[d]
    return f'<path transform="translate({n(x)} {n(y)}) rotate({r})" d="M-8 0H7M1-6 7 0 1 6" fill="none" stroke="{fill}" stroke-width="2.6" stroke-linecap="round" stroke-linejoin="round"/>'
def tint(c): return dict(body=c['body'], cut=c['cut'], beak=c['perch'], note=c['num'])      # a bird on the page itself

# ---- the title: the one that is up flies over and wakes a neighbour, whose windows light; later it dozes off again
def skyline(theme, W, base, blocks):
    c = THEME[theme]; o = []
    for k, (x, w, h) in enumerate(blocks):
        o.append(rect(x, base - h, w, h, c['far']))
        o += [rect(x + 9 + i * 14, base - h + 10 + j * 16, 6, 6, c['lamp']) for i in range(int((w - 8) // 14)) for j in range(int((h - 8) // 16)) if (i * 7 + j * 5 + k * 3) % 11 == 0]
    return ''.join(o) + rect(0, base, W, 400, c['far'])
CITY = [(0, 92, 96), (98, 70, 168), (176, 104, 70), (290, 60, 142), (358, 110, 92), (478, 74, 176), (560, 96, 60), (664, 66, 58), (738, 100, 84)]
CITY_S = [(0, 48, 70), (54, 40, 112), (100, 56, 58), (162, 44, 92), (212, 50, 64), (268, 56, 104)]

@fig('title', 'Utatane（うたた寝）。待っているエージェントは、うたた寝させておく。題字の上で鳥たちが眠り、1 羽だけが起きて働いている')
def title(tier, theme):
    W, c, st, small = TIERS[tier], THEME[theme], Stage(17), tier in ('narrow', 'compact'); q = W / (324 if small else 838); drift = lambda d: [(0, STILL, IO), (8.5, (d, 0), IO), (17, STILL, IO)]
    if small:
        H, size, x0, base, bw = 348 * q, 71 * q, 20 * q, 236 * q, 36 * q; city, floor, orb, name, clouds = CITY_S, 250, (236, 84, 52), (20, 46, 25), [(18, 100, .6)]
        dots = [(40, 96), (92, 74), (130, 112), (290, 40)]; big, perch = (226, 134, 124), (164, 134, 124, 13); tag, ts, ty, tl = ['待っているエージェントは、', 'うたた寝させておく。'], 21 * q, 286 * q, 31 * q
    else:
        H, size, x0, base, bw = 404 * q, 146 * q, 30 * q, 290 * q, 70 * q; city, floor, orb, name, clouds = CITY, 312, (716, 154, 92), (38, 74, 38), [(330, 80, 1), (556, 52, .55)]
        dots = [(214, 56), (300, 92), (398, 44), (470, 100), (548, 58), (606, 118), (806, 60)]; big, perch = (730, 280, 164), (652, 280, 156, 20); tag, ts, ty, tl = ['待っているエージェントは、うたた寝させておく。'], 27 * q, 367 * q, 0
    s = lambda t: [v * q for v in t]; o = [rect(0, 0, W, H, c['sky'])]
    o += [st.move(cloud(*s(v)), drift(24 * q / (i + 1))) for i, v in enumerate(clouds)] if theme == 'light' else [stars(map(s, dots))]
    cx, cy, r = s(orb); o += [f'<circle cx="{n(cx)}" cy="{n(cy)}" r="{n(r)}" fill="{c["orb"]}"/>', skyline(theme, W, floor * q, map(s, city)), Word('Utatane', name[2] * q).at(name[0] * q, name[1] * q, c['on'])]
    w = Word('うたた寝', size, 'Black')
    def spot(i, dx): a = size * (i + dx); return x0 + a, base + w.top(a - bw * .16, a + bw * .16)
    p, z = size * .088, size * .047; hx, hy = x0 + size * .02, base - size * .78                    # the neighbour's windows, behind its letter
    lit = ''.join(f'M{n(hx + i * p)} {n(hy + j * p)}h{n(z)}v{n(z)}h-{n(z)}z' for i in range(11) for j in range(9))
    o += [st.fade(f'<path d="{lit}" fill="{AMBER if theme == "dark" else EGG}"/>', [(0, 0, 0), (4.7, .6, .3), (14.6, 0, 1)]), w.at(x0, base, c['title'])]
    a, b, d, mid = spot(0, .5), spot(2, .36), spot(3, .5), spot(1, .36); hop = mid[0] - b[0], mid[1] - b[1]; up = 34 * q
    worker = Bird(st, *b, bw, 'awake'); worker.wait(.8).peck(2).look().fly(*hop, up, .9).chirp(3).at(6.8).blink().wait(.5).fly(-hop[0], -hop[1], up, .9).face(1).wait(.4).peck(3).look(-18, .7).blink().wait(.5).peck(2)
    other = Bird(st, *a, bw); other.at(4.6).wake().face(-1).chirp(1).wait(.4).blink().at(7.2).face(1).peck(2).hop(0, 0, 14 * q).wait(.3).doze(2).sleep()
    third = Bird(st, *d, bw, slow=2.4); third.at(9.2).peek(.8)
    owl = Bird(st, *s(big), slow=1); owl.at(4.2).peek(1.1).at(11.4).to('w', .8, .2).wait(.3).to('w', 1, .3)
    o += [rect(*s(perch), AMBER), owl, other, third, worker] + [Word(t, ts, 'Bold').at(x0 + 4, ty + i * tl, c['on']) for i, t in enumerate(tag)]
    return page(st, W, H, *o)

# ---- section headings: each has a window with a short story of its own
SECTIONS = [('background', '背景', 12, sc.wire, '開いたままの鳥が並ぶ電線に、もう 1 羽が止まって線がたわむ'), ('features', '特長', 11, sc.flight, '鳥が止まり木から止まり木へ飛ぶ'),
            ('how', '仕組み', 11, sc.panes, '起きている鳥、うとうとする鳥、眠る鳥'), ('promises', '大切にしたこと', 13, sc.eggs, '鳥が巣の卵を確かめ、また温める'),
            ('quickstart', 'クイックスタート', 11, sc.run, '鳥が助走をつけて台に跳び乗る'), ('update', '更新・アンインストール', 16, sc.swap, '鳥が古いブロックを押し出し、新しいブロックに乗る'),
            ('limits', '制約', 13, sc.edge, '鳥が止まり木の端から下をのぞき、引き返す'), ('about', 'このアプリについて', 11, sc.keys, '鳥がキーボードをつつく'), ('develop', '開発・ライセンス', 12, sc.climb, '鳥が積んだブロックを登り、滑空して降りる')]
def section(i, name, T, scene):
    def draw(tier, theme):
        W, c, st = TIERS[tier], THEME[theme], Stage(T); small = W < 600
        mark = Bird(st, W - 23, 46, 38, slow=i * .7, **tint(c)); mark.at(2.2 + i % 4).peek(.6); num = Word(f'{i:02}', 44)
        o = [rect(0, 48, W - 46, 1.5, c['rule']), rect(W - 46, 46, 46, 6, c['perch']), mark]
        if small: sw, floor, H = (190 if W < 400 else 236), 140, 192; o += [num.at(0, floor, c['num']), Word(name, 27).at(0, 180, c['ink'])]
        else: sw, floor, H = (240 if W > 700 else 206), 148, 156; o += [num.at(0, floor - 9, c['num']), fit(name, 32, W - sw - num.w - 40).at(num.w + 18, floor - 9, c['ink'])]
        return page(st, W, H, *o, box(W - sw, floor - 62, sw, 62, scene(st, sw, 62)))
    return draw
for i, (key, name, T, scene, what) in enumerate(SECTIONS, 1): fig(f'h-{key}', f'{i:02} {name}（{what}）')(section(i, name, T, scene))

# ---- contents: one linked figure each, two to a row
def entry(num, name, i):
    def draw(tier, theme):
        W, c, st = {'narrow': 158, 'compact': 225, 'mid': 304, 'wide': 410}[tier], THEME[theme], Stage(9 + i % 4); small = W < 300; H = 82 if small else 54; nw = Word(num, 21)
        b = Bird(st, W - 22, H - 5, 30, 'sleep' if i % 3 else 'awake', slow=i * .6, **tint(c))
        if i % 3: b.at(1.5 + i % 5).peek(.6)
        else: b.at(1 + i % 4).peck(2).look().hop(0, 0, 8).blink()
        lab = fit(name, 15 if small else 18, W if small else W - nw.w - 56, 'Bold')
        return page(st, W, H, rect(0, H - 5, W, 5, c['perch']), nw.at(0, 27 if small else 35, c['num']), lab.at(0, 50, c['ink']) if small else lab.at(nw.w + 12, 35, c['ink']), b)
    return draw
for i, s in enumerate(SECTIONS): fig(f'toc-{i + 1:02}', f'{i + 1:02} {s[1]}', width='49%', href=f'#{s[0]}')(entry(f'{i + 1:02}', s[1], i))
fig('toc-10', '文字だけの README', width='49%', href='README-text.md')(entry('10', '文字だけで読む', 10))

# ---- buttons and sub headings: one size for every width
BUTTONS = [('go', '使ってみる', '#quickstart', 'down', 1), ('tailscale', 'Tailscale', 'https://tailscale.com/', 'out', 0), ('budget', '重さの上限と記録', 'docs/BUDGET.md', 'right', 0),
           ('rust', 'Rust', 'https://rustup.rs/', 'out', 0), ('pwsh', 'PowerShell 7', 'https://learn.microsoft.com/powershell/scripting/install/installing-powershell-on-windows', 'out', 0),
           ('design', '設計とその理由', 'docs/DESIGN.md', 'right', 0), ('dev', '開発とテスト', 'docs/DEVELOPMENT.md', 'right', 0),
           ('license', 'Apache-2.0', 'LICENSE', 'right', 0), ('third', 'ほかの同梱物', 'THIRD-PARTY.md', 'right', 0), ('xterm', 'xterm.js', 'https://github.com/xtermjs/xterm.js', 'out', 0), ('xtermlic', 'xterm.js の MIT', 'assets/LICENSE.xterm', 'right', 0)]
def button(label, mark, main):
    def draw(tier, theme):
        c, st = THEME[theme], Stage(9); w = Word(label, 18 if main else 15, 'Bold'); W, H = round(w.w + (130 if main else 60)), 78 if main else 44; top = 26 if main else 0; h = H - top - 5; gap = 0 if main else 8
        face, ink = (AMBER, NAVY) if main else (('#dfebfa', NAVY) if theme == 'light' else ('#1b335c', WHITE)); a = arrow(w.w + 38, top + h / 2, mark, ink)
        o = [rect(0, top, W - 8, h, face), rect(0, H - 5, W - 8, 5, (NAVY if theme == 'light' else WHITE) if main else c['perch']), w.at(18, top + h / 2 + (6.4 if main else 5.4), ink)]
        if main:
            b = Bird(st, W - 38, top, 32, **tint(c)); b.at(1.5).wake().peck(2).chirp(1).hop(0, 0, 1).doze(1).sleep()
            o += [st.move(a, [(0, STILL, IO), (2, STILL, IO), (2.3, (0, 4), IO), (2.6, STILL, IO), (2.9, (0, 4), IO), (3.2, STILL, IO)]), b]
        else: o.append(a)
        return page(st, W, H + gap, *o)
    return draw
for key, label, href, mark, main in BUTTONS: fig(f'b-{key}', label, ('one',), href=href)(button(label, mark, main))
def sub(label):
    def draw(tier, theme): c = THEME[theme]; w = Word(label, 20.5); return page(Stage(5), round(w.w + 17), 32, rect(0, 6, 8, 21, c['perch']), w.at(15, 24, c['ink']))
    return draw
for key, label in (('more', 'そのほかの機能'), ('parts', '全体の構成'), ('cycle', '休眠と再開'), ('phone', 'スマホとの接続'), ('files', '会話の保存と検索'), ('light', '本体の軽さ'), ('needs', '必要なもの'), ('update', '更新'), ('remove', 'アンインストール')): fig(f's-{key}', label, ('one',))(sub(label))

# ---- the roof of the screenshot: the one that is up tiptoes up to the one that sleeps
@fig('roof', '画面の上を、起きている鳥が眠っている鳥のそばまで忍び足で歩き、戻っていく')
def roof(tier, theme):
    W, c, st = TIERS[tier], THEME[theme], Stage(22); y, bw = 50, 46; a, z = W * .9, W * .2; s = Bird(st, z, y, bw, 'sleep', -1, **tint(c)); w = Bird(st, a, y, bw, 'awake', 1, **tint(c)); d = z + 60 - a; v = max(50, -d / 6)
    w.wait(.8).blink().walk(d * .85, v).look(12, .4).walk(d * .15, 24, .3, 5).look(-10, .9).blink().wait(.2); t = w.t; s.at(t).peek(.7)
    w.at(t + .2).hop(0, 0, 10, .3).walk(-d * .15, 30, .24, 5).walk(-d * .85, v).face(1).blink(); s.at(t + 1.6).to('s', (1.06, .9), .3).wait(.5).to('s', (1, 1), .5)
    return page(st, W, y + 5, rect(0, y, W, 5, c['perch']), s, w)

# ---- memory: a lit window is 1 MB
@fig('memory', 'Claude の会話 1 つのメモリ（Utatane を含む）。起動中は 229 MB、休眠中は 3.3 MB。窓 1 つが 1 MB のビルで、起動中は 229 の窓が灯り、休眠中は 3.3 だけ残る。30 分使わないと休眠し、文を送ると 4〜5 秒ほどで再開する')
def memory(tier, theme):
    W, st = TIERS[tier], Stage(15); two = W > 600
    pitch, cell, cols = {324: (13, 8, 21), 460: (13, 8, 31), 620: (11, 7, 23), 838: (15, 10, 23)}[W]; rows = -(-229 // cols); bw, bh = cols * pitch + 13, rows * pitch + 13
    top, gap = 128, 162; H = top + bh + 80 if two else top + bh + gap + bh + 78; big, bird_w = (58, 84) if W != 620 else (44, 64)
    o = [rect(0, 0, W, H, NIGHT), stars([(W * a, b) for a, b in ((.24, 34), (.48, 26), (.5, 92), (.07, 50), (.73, 30))] if two else [(W * .1, 34), (W * .4, 24), (W * .07, top + bh + 60)])]
    places = [(W * .036, top), (W - W * .036 - bw, top)] if two else [((W - bw) / 2, top), ((W - bw) / 2, top + bh + gap)]
    for i, ((x, y), lit, label, num, dim) in enumerate(zip(places, (229, 3.3), ('起動中', '休眠中'), ('229', '3.3'), (WHITE, AMBER))):
        o += [rect(x, y, bw, bh, WALL), rect(x - 6, y, bw + 12, 7, AMBER), windows(x + 7, y + 16, cols, lit, 229, pitch, cell, AMBER, OFF)]; B = Bird(st, x + bird_w * .66, y, bird_w, 'sleep' if i else 'awake')
        if i: B.at(6).peek(.7)
        else:
            o += [st.fade(rect(x + 7 + a * pitch, y + 16 + b * pitch, cell, cell, '#fff0cf'), [(0, 0, 0), (.7 + j * 2.1, 1, .15), (1.9 + j * 2.1, 0, .3)]) for j, (a, b) in enumerate(((3, 2), (9, 5), (15, 1), (18, 6), (6, 4), (12, 3)))]
            B.wait(.6).peck(3).look(14, .5).blink().hop(0, 0, 22).chirp(2).wait(.3).peck(2).face(-1).look(-10, .6).face(1).blink().peck(3).wait(.2).hop(0, 0, 14)
        nw, mb, r = Word(num, big, 'Black'), Word('MB', big * .43), x + bw; o += [B, mb.at(r, y - 16, dim, 'end'), nw.at(r - mb.w - 7, y - 16, dim, 'end'), text(r, y - big * .72 - 30, label, 15, SOFT, 'end', 600)]
    yb = top + bh; nap, up, unit = '30 分使わないと休眠', '文を送ると 4〜5 秒ほどで再開', '窓 1 つが 1 MB'; z = 15
    if two:
        x1 = places[0][0]; x2 = W - x1; o += [rect(0, yb, W, 2, '#3a5a8e'), text(x1, yb + 34, nap, z, WHITE, weight=600), arrow(x1 + width(nap, z) + 20, yb + 29), text(x2, yb + 34, up, z, WHITE, 'end', 600), arrow(x2 - width(up, z) - 20, yb + 29, 'left'), text(W / 2, yb + 62, unit, 15, SOFT, 'middle')]
    else: o += [text(W / 2 + 10, yb + 28, nap, z, WHITE, 'middle', 600), arrow(W / 2 - width(nap, z) / 2 - 8, yb + 23, 'down'), text(W / 2 + 10, H - 44, up, z, WHITE, 'middle', 600), arrow(W / 2 - width(up, z) / 2 - 8, H - 49, 'up'), text(W / 2, H - 18, unit, 15, SOFT, 'middle')]
    return page(st, W, H, *o)

# ---- pictures with a title and a text: side by side when there is room, picture beside text when there is not
def strip(rows, T, ph=132, across=600, pic=112, title=20):
    def draw(tier, theme):
        W, c, st = TIERS[tier], THEME[theme], Stage(T); o, low, y = [], 0, 0; g = 20; m = len(rows); w = (W - g * (m - 1)) / m; pw = pic if W < 400 else pic + 30
        for i, (name, body, art) in enumerate(rows):
            if W > across:
                x = i * (w + g); p, e = para(x, ph + 62, body, 15, c['muted'], w); o += [box(x, 0, w, ph, art(st, w, ph)), fit(name, title, w).at(x, ph + 34, c['ink']), p]; low = max(low, e - 10)
            else:
                x, h = pw + 16, ph - 12; p, e = para(x, y + 43, body, 15, c['muted'], W - x, 1.55); o += [box(0, y, pw, h, art(st, pw, h)), fit(name, title - 1.5, W - x).at(x, y + 18, c['ink']), p]; low = max(y + h, e - 14); y = low + 24
        return page(st, W, low, *o)
    return draw
fig('talks', '一覧: Claude Code、Codex、Antigravity の会話をフォルダごとに新しい順で並べる。検索と再開: 全文を検索でき、選んだ会話は続きから再開できる。消えずに残る: Claude Code は標準の設定では 30 日を過ぎた会話を消すが、Utatane には残る')(strip([
    ('一覧', 'Claude Code、|Codex、|Antigravity の|会話を|フォルダごとに|新しい順で|並べます。', sc.find), ('検索と再開', '全文を|検索でき、|選んだ会話は|続きから|再開できます。', sc.search),
    ('消えずに残る', 'Claude Code は|標準の設定では|30 日を|過ぎた会話を|消しますが、|Utatane には|残ります。', sc.keepsake)], 15))

# ---- the three big features: a heading larger than the others
def big(parts):
    def draw(tier, theme):
        W, c = TIERS[tier], THEME[theme]; size = 24 if W < 600 else 29; rows = ['']
        for p in parts:
            if Word(rows[-1] + p, size).w > W - 30: rows.append(p)
            else: rows[-1] += p
        lh = size * 1.32; return page(Stage(9), W, len(rows) * lh + 12, rect(0, 8, 10, len(rows) * lh - 2, c['perch']), *(Word(r, size).at(24, 6 + lh * (i + .78), c['ink']) for i, r in enumerate(rows)))
    return draw
for key, parts in (('sleep', ('使っていない', 'エージェントを', '自動で休眠')), ('away', ('スマホからも', '同じ会話を', '開ける')), ('talks', ('3 つの CLI の会話を', '一覧・検索・再開'))): fig(f'f-{key}', ''.join(parts))(big(parts))

# ---- the small ones, many to a row
MORE = [('画面分割', '別々のフォルダの|会話を|並べて|表示する', sc.split), ('指示の予約', '作業中の|エージェントに、|次の|指示を|予約する', sc.queue), ('制限解除後の再開', '利用制限が|解けたあとに|続きを|送るよう|予約する', sc.limit), ('残り枠と費用', '5 時間と|週の|残り枠、|費用の|概算を|見る', sc.gauge),
        ('差分・ファイル・メモ', 'Git の変更、|ファイル、|メモを|会話の横に|開く', sc.diff), ('エージェント間の依頼', 'エージェントが|別の|エージェントに|仕事を|頼む', sc.handoff), ('開発中のページの共有', 'PC で|動かしている|開発中の|ページを|スマホで|開く', sc.show), ('MCP サーバーの共有', '1 つの|MCP サーバーを|3 つの CLI から|使う', sc.lamp)]
@fig('more', '。'.join(f'{a}: {re.sub("[|]", "", t)}' for a, t, _ in MORE))
def more(tier, theme):
    W, c, st = TIERS[tier], THEME[theme], Stage(14); cols = 4 if W > 600 else 2; g = 18 if W > 700 else 14; w = (W - g * (cols - 1)) / cols; ph = 88 if W > 700 else 78; o, y = [], 0; size = min(18, 18 * w / max(Word(a, 18).w for a, _, _ in MORE))
    for r in range(0, 8, cols):
        low = 0
        for i, (name, body, art) in enumerate(MORE[r:r + cols]):
            x = i * (w + g); p, e = para(x, y + ph + 50, body, 15 if W in (838, 460) else 14, c['muted'], w, 1.5); o += [box(x, y, w, ph, art(st, w, ph)), Word(name, size).at(x, y + ph + 26, c['ink']), p]; low = max(low, e)
        y = low + 14
    return page(st, W, y - 28, *o)

# ---- away from the desk
AWAY = [('続きを送る', 'PC で始めた|会話の続きを、|スマホから|文や画像で|送れます。', sc.share), ('確認に答える', 'コマンドを|実行してよいかの|確認には、|その場で|許可か拒否を|選べます。', sc.ask),
        ('通知で知る', '回答の完了と|確認待ちは|通知で|届きます。', sc.bell)]
def shot(name, crop, w):
    from PIL import Image
    im = Image.open(os.path.join(ROOT, 'docs', 'images', name)).convert('RGB').crop(crop); im = im.resize((w, round(im.height * w / im.width)), Image.LANCZOS)
    b = io.BytesIO(); im.save(b, 'WEBP', quality=88, method=6); return base64.b64encode(b.getvalue()).decode()
@fig('away', '続きを送る: PC で始めた会話の続きを、スマホから文や画像で送れる。確認に答える: コマンドを実行してよいかの確認には、その場で許可か拒否を選べる。通知で知る: 回答の完了と確認待ちは通知で届く。あわせて、スマホの実際の画面。コマンドを実行してよいかの確認と、拒否・許可のボタンが出ている')
def away(tier, theme):
    W, c, st = TIERS[tier], THEME[theme], Stage(14); side = W > 600; pw = {838: 290, 620: 220}.get(W, W); L = W - pw - 26 if side else W; pic = {838: 150, 460: 116}.get(W, 96); rh = 104 if W > 700 else 78; o, y = [], 0
    for name, body, art in AWAY:
        x = pic + 16; p, e = para(x, y + 42, body, 15, c['muted'], L - x, 1.5); o += [box(0, y, pic, rh, art(st, pic, rh)), fit(name, 19, L - x).at(x, y + 18, c['ink']), p]; low = max(y + rh, e - 15); y = y + (420 - rh) / 2 if side else low + 24
    ph = 420; px, py = (W - pw, 0) if side else (0, low + 26); fw = {838: 226, 620: 200}.get(W, 236); x = (pw - fw) / 2; ih = (fw - 14) * 1120 / 780
    b = Bird(st, x + fw * .25, 76, 54, 'awake', -1); b.wait(.6).blink().walk(fw * .5, 60).look(-20, .7).hop(0, 0, 12).chirp(2).face(1).walk(-fw * .5, 60).look(-20, .6).face(-1).wait(.3).blink()
    o += [box(px, py, pw, ph, rect(0, 0, pw, ph, DUSK) + f'<circle cx="{n(pw * .84)}" cy="46" r="24" fill="{SUN}"/>' + rect(0, ph - 40, pw, 40, '#35619f')
              + f'<rect x="{n(x)}" y="76" width="{fw}" height="{n(ih + 20)}" rx="16" fill="#0a0b0d" stroke="{WHITE}" stroke-width="3"/><image x="{n(x + 7)}" y="86" width="{fw - 14}" height="{n(ih)}" href="data:image/webp;base64,{shot("phone-ask.png", (0, 0, 780, 1120), 520)}"/>' + str(b))]
    return page(st, W, max(low, ph) if side else py + ph, *o)

# ---- how it is built: the town, floor by floor. A question from the phone wakes the one that sleeps
def packet(st, pts, t, d):
    """A lit window that travels along pts, from t on, d seconds a leg."""
    seq = [(0, STILL, 'linear'), (t, STILL, 'linear')] + [(t + d * (i + 1), (x - pts[0][0], y - pts[0][1]), 'linear') for i, (x, y) in enumerate(pts[1:])]; e = seq[-1][0]
    seq[-1] = (*seq[-1][:2], 'step-end'); seq.append((e + .2, STILL, 'linear')); x, y = pts[0]
    return st.fade(st.move(rect(x - 4.5, y - 4.5, 9, 9, SUN), seq), [(0, 0, 0), (t, 1, .05), (e - .05, 0, .05)])
@fig('parts', '全体の構成。PC の窓（WebView2 と xterm.js）とスマホのブラウザ（Tailscale Serve 経由）が、HTTP と WebSocket で Utatane 本体につながる。本体は Rust の 1 プロセスで、127.0.0.1:18800 で待ち受け、画面の配信、端末の管理、休眠の判定、予約と通知、会話の検索、MCP の窓口を受け持つ。本体は ConPTY で Claude Code、Codex、Antigravity を動かし、MCP サーバーは使うときだけ起動する。会話ファイルは CLI が書き、Utatane が読む')
def parts(tier, theme):
    W, st = TIERS[tier], Stage(17); small = W < 600; m = 16 if small else 28; iw = W - 2 * m; g = 14 if small else 18; z = 15 if W == 460 else 14; wires, boxes, birds, notes = [], [], [], []
    def wire(x, a, b): wires.append(f'<path d="M{n(x)} {n(a)}V{n(b)}" stroke="#6f93c9" stroke-width="2.5"/>')
    def label(x, y, s): notes.append(rect(x + 7, y - 13, width(s, z) + 8, 18, NIGHT) + text(x + 11, y, s, z, SOFT))
    def room(x, y, w, h, name, body, lights=None):
        boxes.append(rect(x, y, w, h, WALL) + rect(x - 3, y, w + 6, 6, AMBER) + fit(name, 17.5, w - 24, 'Bold').at(x + 12, y + 31, WHITE) + para(x + 12, y + 52, body, z, SOFT, w - 20, 1.4)[0])
        if lights:
            d = ''.join(f'M{n(x + 12 + i * 13)} {n(y + h - 17)}h7v7h-7z' for i in range(int((w - 20) // 13))); boxes.append(f'<path d="{d}" fill="{OFF}"/>' + st.fade(f'<path d="{d}" fill="{AMBER}"/>', lights))
    def line(pts): wires.append('<path d="M' + 'L'.join(f'{n(a)} {n(b)}' for a, b in pts) + '" fill="none" stroke="#6f93c9" stroke-width="2.5"/>')
    def sit(x, y, *a): b = Bird(st, x, y, 38 if small else 44, *a); birds.append(b); return b
    # the screens
    y1, h1, w1 = 62, 82 if small else 66, (iw - g) / 2; xs = [m, m + w1 + g]; c1 = [x + w1 / 2 for x in xs]; y2 = y1 + h1 + 58
    room(xs[0], y1, w1, h1, 'PC の窓', 'WebView2 と|xterm.js'); room(xs[1], y1, w1, h1, 'スマホ', 'ブラウザと|Tailscale Serve')
    for x, s in zip(c1, ('WebSocket', 'HTTPS')): wire(x, y1 + h1, y2); label(x, y1 + h1 + 33, s)
    # the core
    jobs = ('画面の配信', '端末の管理', '休眠の判定', '予約と通知', '会話の検索', 'MCP の窓口'); cols = 2 if small else 3; head = 76 if small else 52; h2 = head + 6 // cols * 42 + 8; y3 = y2 + h2 + 86; cw = (iw - 24 - (cols - 1) * 10) / cols; what = 'Rust の 1 プロセス・127.0.0.1:18800'
    boxes.append(rect(m, y2, iw, h2, '#23457c') + rect(m - 3, y2, iw + 6, 6, AMBER) + Word('Utatane 本体', 21).at(m + 14, y2 + 36, WHITE) + (text(m + 14, y2 + 60, what, z, '#d5e3f7') if small else text(m + iw - 14, y2 + 35, what, 14.5, '#d5e3f7', 'end')))
    for i, j in enumerate(jobs): x, y = m + 12 + i % cols * (cw + 10), y2 + head + i // cols * 42; boxes.append(rect(x, y, cw, 34, NIGHT) + Word(j, 15, 'Bold').at(x + cw / 2, y + 22.5, WHITE, 'middle'))
    # the agents, and the servers they share
    names = {'claude': ('Claude Code', '会話ごとに|1 プロセス'), 'codex': ('Codex', '共有の|サーバー 1 つ'), 'agy': ('Antigravity', '会話ごとに|1 プロセス'), 'mcp': ('MCP サーバー', '使うときだけ|起動')}
    order = ('claude', 'codex', 'agy', 'mcp'); down = y2 + h2; at = {}; up, off, mu, mo = 3.6, 12.6, 6.6, 9.4
    lit = {'claude': [(0, 1, 0), (5, .55, .3), (5.6, 1, .3)], 'codex': [(0, 1, 0), (9, .55, .3), (9.6, 1, .3)], 'agy': [(0, 0, 0), (up, 1, .3), (off, 0, .8)], 'mcp': [(0, 0, 0), (mu, 1, .3), (mo, 0, .6)]}
    h3, w3 = (78, iw - 52) if small else (98, (iw - g * 3) / 4); rail, back = m + 10, W - m - 10
    for i, k in enumerate(order):
        x, y = (m + 28, down + 54 + i * (h3 + 48)) if small else (m + i * (w3 + g), y3); at[k] = (x + w3 / 2, y); room(x, y, w3, h3, names[k][0], names[k][1], lit[k])
    last = max(y for _, y in at.values()) + h3; y4 = last + 34; fw = iw if small else at['agy'][0] + w3 / 2 - m
    if small:
        line([(rail, down), (rail, last - h3 / 2)]); line([(back, at['claude'][1] + h3 / 2), (back, y4)])
        for k in order: q = at[k][1] + h3 / 2; line([(rail, q), (m + 28, q)]); k != 'mcp' and line([(m + 28 + w3, q), (back, q)])
        label(rail, at['claude'][1] - 21, 'ConPTY'); label(rail, at['mcp'][1] - 17, 'stdio')
        road = lambda k: [(rail, down), (rail, at[k][1] + h3 / 2), (m + 28, at[k][1] + h3 / 2)]
    else:
        for k in order: wire(at[k][0], down, y4 if k != 'mcp' else y3)
        label(at['claude'][0], down + 26, 'ConPTY'); label(at['mcp'][0], down + 26, 'stdio')
        road = lambda k: [(at[k][0], down), at[k]]
    low = 68 if W < 400 else 46; boxes.append(rect(m, y4, fw, low, WALL) + rect(m - 3, y4, fw + 6, 6, AMBER) + Word('会話ファイル', 17.5, 'Bold').at(m + 12, y4 + 32, WHITE) + (text(m + 12, y4 + 54, 'CLI が書き、Utatane が読む', z, SOFT) if W < 400 else text(m + fw - 12, y4 + 31, 'CLI が書き、Utatane が読む', z, SOFT, 'end')))
    # who does what
    side = lambda k: (at[k][0] + w3 * (.36 if small else -.27), at[k][1])
    sit(xs[1] + w1 * .8, y1, 'awake').wait(.4).peck(3).chirp(1).at(11.6).blink().hop(0, 0, 8).chirp(1); sit(xs[0] + w1 * .8, y1, 'awake').wait(1).look(-14, .8).blink().at(6).look(-14, .8).at(11.8).hop(0, 0, 8).blink()
    sit(*side('claude'), 'awake').wait(.3).peck(3).look(14, .4).peck(3).blink().peck(2).look(14, .3).at(9).peck(3).blink().peck(3); sit(*side('codex'), 'awake').wait(1).blink().peck(2).doze(2).blink().peck(3).look(14, .4).peck(2)
    sit(*side('agy'), 'sleep').at(up).wake().peck(3).blink().peck(3).look(14, .3).peck(3).at(10.4).chirp(1).blink().wait(.4).sleep(); sit(*side('mcp'), 'sleep').at(mu).wake().peck(3).blink().chirp(1).sleep()
    top = y2; trip = lambda k, t, d=.7, home=False: packet(st, road(k)[::-1] if home else road(k), t, d / (len(road(k)) - 1)); run = lambda x, a, b, t, d=.7: packet(st, [(x, a), (x, b)], t, d)
    go = [run(c1[1], y1 + h1, top, 1.9), trip('agy', 2.9), trip('mcp', 5.8), trip('mcp', 8.8, .7, True), trip('agy', 10, .6, True), trip('claude', 3.4, .6, True), run(c1[0], top, y1 + h1, 4.2, .6)] + [run(x, top, y1 + h1, 10.9) for x in c1]
    H = y4 + low + 24; return page(st, W, H, rect(0, 0, W, H, NIGHT), stars([(W * a, b) for a, b in ((.05, 26), (.3, 18), (.52, 34), (.7, 14), (.95, 40))]), *wires, *notes, *go, *boxes, *birds)

# ---- one sleep, as the memory sees it: the bird goes along the roofs
@fig('cycle', '休眠と再開の流れとメモリの模式図。作業中と待機中は 229 MB。30 分使われないとプロセスを終了し、休眠中は 3.3 MB。文が届くと 4〜5 秒ほどで再開し、229 MB に戻る。鳥が高い屋根で働き、うとうとし、低い屋根に降りて眠り、起こされて高い屋根へ戻る')
def cycle(tier, theme):
    W, st = TIERS[tier], Stage(21); small = W < 600; m = 14 if small else 28; iw = W - 2 * m; p, k, rows, base = (13, 8, 7, 236) if small else (15, 9, 8, 262); hi, lo = base - rows * p - 8, base - 20; H = base + 66; s = 44 if small else 60
    cut = [m + iw * f for f in (0, .25, .5, .77, 1)]; x = [(cut[i] + cut[i + 1]) / 2 for i in range(4)]
    def tower(a, b):
        d = ''.join(f'M{n(a + 7 + i * p)} {n(base - (j + 1) * p + 2)}h{k}v{k}h-{k}z' for i in range(int((b - a - 8) // p)) for j in range(rows)); return rect(a, hi, b - a, base - hi, WALL) + f'<path d="{d}" fill="{AMBER}"/>'
    o = [rect(0, 0, W, H, NIGHT), stars([(W * a, b) for a, b in ((.06, 12), (.36, 30), (.47, 14), (.79, 18), (.97, 74))]), f'<path d="M{n(cut[2])} {hi + 3}H{n(cut[3])}" stroke="#4a6ea6" stroke-width="2" stroke-dasharray="5 6"/>', tower(cut[0], cut[2]), rect(cut[2], lo, cut[3] - cut[2], base - lo, WALL), rect(cut[2] + 9, base - p + 2, k, k, AMBER), tower(cut[3], cut[4])]
    o += [f'<path d="M{n(cut[0])} {hi + 3}H{n(cut[2])}V{lo + 3}H{n(cut[3])}V{hi + 3}H{n(cut[4])}" fill="none" stroke="{AMBER}" stroke-width="6"/>', rect(0, base, W, 2, '#3a5a8e')]
    b = Bird(st, x[0], hi, s, 'awake', -1); b.wait(.5).peck(3).blink().peck(2).chirp(1).walk(x[1] - x[0], 60).doze(2).fly(x[2] - x[1], lo - hi, 14, 1.1).sleep(); z = b.t
    b.at(z + 2.6).wake().chirp(1).fly(x[3] - x[2], hi - lo, 18, 1.1).peck(3).blink(); e = b.t + .4; b.at(e + .5).to('x', 0).to('y', 0)
    say = f'<path d="M{n(x[2] - 42)} {hi + 14}h84v28h-46l-8 9v-9h-30z" fill="{WHITE}"/>' + Word('続きは？', 15, 'Bold').at(x[2], hi + 33, NAVY, 'middle')
    o += [st.fade(str(b), [(0, 1, 0), (e, 0, .3), (e + .8, 1, .4)]), st.fade(say, [(0, 0, 0), (z + 1.7, 1, .2), (z + 3.4, 0, .3)])]
    size = 24 if small else 34; o += [Word('229 MB', size, 'Black').at(m, 44 if small else 52, WHITE), Word('3.3 MB', size, 'Black').at(x[2], 44 if small else 52, AMBER, 'middle'), text(W - m, 42 if small else 50, '模式図', 15 if W == 460 else 14, SOFT, 'end')]
    for i, (a, t) in enumerate((('作業', '使用中'), ('待機', '30 分'), ('休眠', '終了済み'), ('再開', '4〜5 秒'))): o += [Word(a, 17 if small else 19, 'Bold').at(x[i], base + 27, WHITE, 'middle'), text(x[i], base + 50, t, 14 if W < 400 else 15, SOFT, 'middle', 600)]
    return page(st, W, H, *o)
fig('phases', '1. 見張る: 最後の出力、入力、閲覧からの時間を、15 秒ごとに調べる。2. 確かめる: 作業中、回答待ち、裏の処理、未送信の文があれば見送る。3. 終了する: Job Object を使い、CLI と子プロセスをまとめて終了する。4. 再開する: 会話の ID を渡して CLI を起動し直し、続きを開く')(strip([
    ('1. 見張る', '最後の出力、|入力、|閲覧からの|時間を、|15 秒ごとに|調べます。', sc.watch), ('2. 確かめる', '作業中、|回答待ち、|裏の処理、|未送信の文が|あれば|見送ります。', sc.check),
    ('3. 終了する', 'Job Object を|使い、|CLI と|子プロセスを|まとめて|終了します。', sc.sleep), ('4. 再開する', '会話の ID を|渡して|CLI を|起動し直し、|続きを|開きます。', sc.wake)], 12.5, 124, 700))

# ---- the three CLIs side by side
CLIS = [('Claude Code', '会話ごとに|1 プロセス', 'HTTP フック', 'claude --resume'), ('Codex', '共有サーバー|1 つと画面', 'サーバーの通知', 'codex resume --remote'), ('Antigravity', '会話ごとに|1 プロセス', '端末の OSC 7501', 'agy --conversation')]
@fig('clis', 'CLI ごとの違い。Claude Code: 会話ごとに 1 プロセス。状態は HTTP フックで受け取る。再開は claude --resume。Codex: 共有サーバー 1 つと、会話ごとの画面。状態はサーバーの通知で受け取る。再開は codex resume --remote。Antigravity: 会話ごとに 1 プロセス。状態は端末の OSC 7501 で受け取る。再開は agy --conversation')
def clis(tier, theme):
    W, c, st = TIERS[tier], THEME[theme], Stage(13); wide = W > 600; heads = ('動かし方', '状態の受け取り方', '再開'); X = [W * f for f in ((.225, .47, .7) if W > 700 else (.26, .47, .7))]; o, y = [], 0
    if wide: o += [text(x, 18, h, 14, c['muted'], weight=600) for x, h in zip(X, heads)] + [rect(0, 30, W, 1.5, c['rule'])]; y = 30
    def code(x, y, s): return text(x, y, s, 15 if W == 460 else 14, c['ink']).replace('<text', '<text font-family="ui-monospace,SFMono-Regular,Consolas,monospace"')
    for i, (name, how, state, cmd) in enumerate(CLIS):
        b = Bird(st, 19, y + 46, 32, 'sleep' if i == 2 else 'awake', -1, slow=i, **tint(c))
        if i == 2: b.at(5).peek(.8)
        else: b.at(.6 + i * 1.5).peck(3).look(14, .5).blink().hop(0, 0, 4).at(8 + i).peck(2).blink()
        o += [rect(0, y + 46, 38, 5, c['perch']), b, Word(name, 18.5 if W != 620 else 17).at(48, y + 41, c['ink'])]
        if wide: o += [para(X[0], y + 30, how, 15, c['muted'], X[1] - X[0] - 14, 1.5)[0], text(X[1], y + 30, state, 15, c['muted']), code(X[2], y + 30, cmd)]; y += 68
        else:
            y += 78
            for h, t in zip(heads, (how.replace('|', ' '), state, '')): o += [text(0, y, h, 15 if W == 460 else 14, c['muted'], weight=600), text(132, y, t, 15, c['muted']) if t else code(132, y, cmd)]; y += 26
            y -= 8
        o += [rect(0, y, W, 1.5, c['rule'])]
    return page(st, W, y + 2, *o)

# ---- what each CLI takes, and what is left of it asleep
USE = [('Claude Code', 229, '3.3 MB'), ('Antigravity', 297, '3.2 MB'), ('Codex', 374, '3〜4 MB')]
@fig('usage', 'CLI ごとのメモリ（会話 1 つと Utatane の合計）。Claude Code は起動中 229 MB、休眠中 3.3 MB。Antigravity は 297 MB と 3.2 MB。Codex は 374 MB と 3〜4 MB。窓 1 つが 1 MB の 3 棟のビルで、鳥が順に眠ると明かりが消える')
def usage(tier, theme):
    W, st = TIERS[tier], Stage(19); small = W < 600; cols, p, k = {324: (12, 7, 5), 460: (13, 9.4, 6.4), 620: (16, 10.6, 7), 838: (20, 11, 7)}[W]; bw = cols * p + (6 if W < 400 else 10); m = 14 if small else 28; gap = (W - 2 * m - 3 * bw) / 2; inset = (bw - cols * p + p - k) / 2
    top = 78; base = top + -(-374 // cols) * p + 14; H = base + 128; o = [rect(0, 0, W, H, NIGHT), stars([(W * a, b) for a, b in ((.05, 40), (.17, 74), (.3, 24), (.45, 52), (.6, 18), (.96, 34))])]
    for i, (name, mb, left) in enumerate(USE):
        x = m + i * (bw + gap); rows = -(-mb // cols); y = base - rows * p - 13; cx = x + bw / 2; s = 46 if small else 60; b = Bird(st, cx, y, s, 'awake', 1 if i % 2 else -1)
        b.wait(.4 + i * .3).peck(3).blink().at(3 + i * 2.4).doze(1).sleep(); z = b.t; b.at(16.2 + i * .25).wake().hop(0, 0, 10)
        def cells(a, e): return ''.join(f'M{n(x + inset + j % cols * p)} {n(base - 4 - (j // cols + 1) * p + (p - k) / 2)}h{k}v{k}h-{k}z' for j in range(a, e))
        back = (16.4 + i * .25, 1, .3); parts = [(3, mb, z - .6)] if name != 'Codex' else [(3, 330, z + 2.2), (330, mb, z - .6)]
        o += [rect(x, y, bw, base - y, WALL), f'<path d="{cells(0, mb)}" fill="{OFF}"/><path d="{cells(0, 3)}" fill="{AMBER}"/>'] + [st.fade(f'<path d="{cells(a, e)}" fill="{AMBER}"/>', [(0, 1, 0), (t, 0, .8), back]) for a, e, t in parts] + [rect(x - 4, y, bw + 8, 6, AMBER), b]
        o += [fit(name, 15 if W < 400 else 18, bw + 8, 'Bold').at(cx, base + 28, WHITE, 'middle'), Word(f'{mb} MB', 17 if W < 400 else 22, 'Black').at(cx, base + 56, WHITE, 'middle'), Word(left, 17 if W < 400 else 22, 'Black').at(cx, base + 84, AMBER, 'middle')]
    z = 14 if W != 460 else 15; o += [rect(0, base, W, 2, '#3a5a8e'), text(W / 2, H - 16, '白が起動中、黄が休眠中。窓 1 つが 1 MB', z, SOFT, 'middle')]
    return page(st, W, H, *o)

# ---- the first steps, on the real screen
START = ['スタートメニューの|「Utatane」か、|通知領域の|鳥の|アイコンから|開く', 'フォルダの|ボタンから、|作業する|フォルダを|追加する', 'フォルダ名の|横の ＋ から、|使う|エージェントを|選ぶ']
@fig('start', '1. スタートメニューの「Utatane」か、通知領域の鳥のアイコンから開く。2. 左上の検索欄の横にあるフォルダのボタンから、作業するフォルダを追加する。3. フォルダ名の横の ＋ から、使うエージェントを選ぶ。あわせて、実際の画面の左上。フォルダのボタンに 2、＋ に 3 の印が付いている')
def start(tier, theme):
    W, c, st = TIERS[tier], THEME[theme], Stage(12); side = W > 600; iw = {324: 324, 460: 380, 620: 290, 838: 380}[W]; q = iw / 272; ih = 216 * q; top = 46; o = []
    o += [f'<image x="0" y="{top}" width="{iw}" height="{n(ih)}" href="data:image/webp;base64,{shot("pc.png", (0, 0, 544, 432), 760)}"/>', rect(0, top - 5, iw, 5, c['perch'])]
    def tag(x, y, s): return rect(x - 12, y - 12, 24, 24, AMBER) + Word(s, 18, 'Black').at(x, y + 6.4, NAVY, 'middle')
    for num, x, y, ty, t in (('2', 247, 22.5, top - 9, 1.6), ('3', 217, 167, top + 199 * q, 5.6)):
        X, Y = x * q, top + y * q; ring = f'<rect x="{n(X - 17 * q)}" y="{n(Y - 15 * q)}" width="{n(34 * q)}" height="{n(30 * q)}" rx="6" fill="none" stroke="{AMBER}" stroke-width="3"/>'
        o += [st.fade(ring, [(0, 1, 0)] + [v for i in range(3) for v in ((t + i * .8, .15, .25), (t + .4 + i * .8, 1, .25))]), tag(X, ty, num)]
    a, z = 34, 190 * q; b = Bird(st, a, top - 5, 38, 'awake', -1, **tint(c)); b.wait(.4).blink().walk(z - a, 100).look(-18, .6).chirp(1).hop(0, 0, 8).walk(a - z, 80).face(-1).peck(1).blink(); o.append(b)
    x, y = (iw + 30, top + 8) if side else (0, top + ih + 24); lines = []
    for i, t in enumerate(START): body, e = para(x + 38, y + 17, t, 16 if side else 15.5, c['ink'], W - x - 40, 1.6); o += [tag(x + 12, y + 12, str(i + 1)), body]; y = max(y + (ih - 40) / 3 + 8, e - 4) if side else e + 2
    return page(st, W, max(top + ih, y - 18), *o)

# ---- to the one that flew first
@fig('swemux', 'swe-mux。Utatane の手本にした、スマホでの使いやすさを突き詰めたターミナルマルチプレクサ。小さな鳥が、先を行く大きな鳥のもとへ飛んでいき、深くお辞儀をして戻る', href='https://github.com/jatoran/swe-mux')
def swemux(tier, theme):
    W, st = TIERS[tier], Stage(14); small = W < 600; H = 340 if small else 214; m = 20 if small else 30
    hx, hy, hw = (W * .66, 262, 176) if small else (W * (.8 if W > 700 else .77), 124, 210 if W > 700 else 190); lx, ly, lw = (W * .2, 304, 88) if small else (W * (.57 if W > 700 else .53), 172, 96); big, s = 92 if small else 104, 44
    o = [rect(0, 0, W, H, DAY), f'<circle cx="{n(hx + 34)}" cy="{n(hy - 48)}" r="{54 if small else 70 if W > 700 else 60}" fill="#ffe6ad"/>', st.move(cloud(lx - (60 if W != 620 else 24), ly - 74, .5 if W != 620 else .4), [(0, STILL, IO), (7, (16, 0), IO), (14, STILL, IO)]), rect(0, H - 18, W, 18, DUSK)]
    o += [text(m, 44, 'Utatane の手本', 15, NAVY, weight=600), Word('swe-mux', 46 if small else 52, 'Black').at(m, 96, NAVY), *(text(m, 130 + i * 23, t, 15, NAVY, weight=600) for i, t in enumerate(('スマホでの使いやすさを突き詰めた、', 'ターミナルマルチプレクサ'))), arrow(W - 28, 28, 'out', NAVY)]
    o += [rect(hx - hw / 2, hy, hw, 8, AMBER), rect(lx - lw / 2, ly, lw, 7, AMBER)]
    lead = Bird(st, hx + 34, hy, big, 'awake', 1, body=NAVY, cut=WHITE, note=NAVY); kid = Bird(st, lx, ly, s, 'awake', -1, note=NAVY); dx, dy = hx - hw * .34 - lx, hy - ly
    kid.wait(1.2).blink().look(14, .5).fly(dx, dy, 22, 1.2).wait(.4); t = kid.t; kid.to('r', -40, .5).wait(1).to('r', 8, .4); kid.wait(.6).blink().chirp(2).wait(1); kid.fly(-dx, -dy, 16, 1.2).face(-1).chirp(1)
    lead.wait(.5).chirp(1).blink().at(t + .8).look(-14, .5).chirp(1).blink().at(t + 5.4).look(16, .5).blink()
    return page(st, W, H, *o, lead, kid)

# ---- to the phone: the wire is one's own, only the notice goes round by a cloud
@fig('route', 'スマホとの接続。PC の Utatane 本体は 127.0.0.1 だけで待ち受け、スマホのブラウザとは自分の Tailscale の中の HTTPS でつながる。通知だけは暗号化して、Apple などの配信サーバーを通ってスマホに届く。鳥が電線の上をスマホのそばまで渡り、戻ってくる')
def route(tier, theme):
    W, st = TIERS[tier], Stage(15); small = W < 600; H, y, base = 300, 196, 262; m = 14 if small else 34; pw = 104 if W < 400 else 130 if small else 196; fw = 84 if small else 96; a, z = m + pw, W - m - fw; mid = (a + z) / 2; t1, t2 = (13, 14 if W < 400 else 15) if small else (16, 15)
    cx, cy, k = mid - 10, 78, .84 if small else 1.1; x0, x9 = m + pw * .7, z + fw / 2; way = f'M{n(x0)} 132Q{n(x0)} 58 {n(cx - 60 * k)} 58M{n(cx + 96 * k)} 58Q{n(x9)} 58 {n(x9)} 118'
    o = [rect(0, 0, W, H, DAY), rect(0, base, W, H - base, DUSK), f'<path d="{way}" fill="none" stroke="{NAVY}" stroke-width="2.5" stroke-dasharray="3 7" stroke-linecap="round"/>', cloud(cx - 72 * k, cy, k, WHITE), Word('配信サーバー', t1, 'Bold').at(cx + 3, cy - 7, NAVY, 'middle')]
    o += [text(mid, 106, 'Apple など・暗号化した通知だけ' if W > 700 else '暗号化した通知だけ', t2, NAVY, 'middle', 600)]; top = 138
    o += [rect(m, top, pw, base - top, WALL), rect(m - 4, top, pw + 8, 6, AMBER), Word('PC', 22, 'Black').at(m + 12, top + 36, WHITE), text(m + 12, top + 60, 'Utatane 本体', t2, WHITE, weight=600), text(m + 12, top + 82, '127.0.0.1' if small else '127.0.0.1 だけで待つ', t2, SOFT)]
    o += [f'<rect x="{n(z)}" y="124" width="{fw}" height="{base - 124}" rx="11" fill="#0a0b0d" stroke="{WHITE}" stroke-width="3"/>', rect(z + 8, 138, fw - 16, base - 152, NIGHT), Word('スマホ', 15 if small else 18, 'Bold').at(x9, 206, WHITE, 'middle'), text(x9, 228, 'ブラウザ', 15 if W == 460 else 14, SOFT, 'middle')]
    o += [rect(a, y, z - a, 6, AMBER), Word('Tailscale', 16 if small else 22).at(mid, y + 31, NAVY, 'middle'), text(mid, y + 53, 'HTTPS' if small else '自分の端末だけ・HTTPS', t2, NAVY, 'middle', 600)]
    s = 36 if small else 48; l, r = a + s * .62, z - s * .62; b = Bird(st, l, y, s, 'awake', -1); b.wait(.8).peck(1)
    if small: b.walk(r - l, 34).chirp(2).blink().wait(.4).walk(l - r, 34).face(-1).chirp(1)
    else: b.fly(r - l, 0, 12, 1.8).chirp(2).blink().look(-12, .5).walk(l - r, max(40, (r - l) / 4)).face(-1).chirp(1)
    note = rect(-9, -7, 18, 13, AMBER) + f'<path d="M-9-7l9 7 9-7" fill="none" stroke="{NAVY}" stroke-width="2"/>'; q = [(x0, 126), (x0 + 14, 84), (cx - 74 * k, 58), (cx + 104 * k, 58), (x9 - 12, 80), (x9, 118)]
    seq = [(0, STILL, 'linear'), (8, STILL, 'linear')] + [(8 + t, (px - x0, py - 126), 'linear') for t, (px, py) in zip((.5, 1, 2.4, 3, 3.4), q[1:])] + [(12.4, (x9 - x0, -8), 'step-end'), (13, STILL, 'linear')]
    o += [f'<g transform="translate({n(x0)} 126)">' + st.fade(st.move(note, seq), [(0, 0, 0), (7.6, 1, .3), (8.85, 0, .15), (10.25, 1, .15), (11.6, 0, .4)]) + '</g>', b]
    return page(st, W, H, *o)

# ---- one file with two names: the CLI drops its own, and the other still leads there
@fig('names', '1 つの中身に 2 つの名前。CLI のフォルダにある名前と、Utatane の conversations フォルダにある名前（ハードリンク）が、同じ会話ファイルの中身を指す。30 日が過ぎて CLI の名前が消えても、Utatane の名前から中身にたどり着ける。鳥が中身の卵を温めている')
def names(tier, theme):
    W, st = TIERS[tier], Stage(15); small = W < 600; H, y, ty, cut = 236, 198, 30, 4.4; cx = W / 2; cw = min(230, (W - 44) / 2); x1, x2 = (16, W - 16 - cw) if small else (W * .06, W * .94 - cw)
    def card(x, a, b): return rect(x, ty, cw, 54, WHITE) + fit(a, 16, cw - 20, 'Bold').at(x + 10, ty + 23, NAVY) + text(x + 10, ty + 43, b, 15 if W == 460 else 14, '#48607f')
    tie = lambda x: f'<path d="M{n(x + cw / 2)} {ty + 54}V{y - 22}H{n(cx)}" fill="none" stroke="{SUN}" stroke-width="3"/>'; gone = [(0, 1, 0), (cut, 0, .5), (12.6, 1, .5)]
    o = [rect(0, 0, W, H, DUSK), rect(0, y, W, 6, AMBER), rect(0, y + 6, W, 40, '#35619f'), st.fade(tie(x1), gone), tie(x2), st.fade(f'<path d="M{n(x1)} {ty}h{n(cw)}v54h{n(-cw)}z" fill="none" stroke="#8fb0dc" stroke-width="2" stroke-dasharray="5 6"/>', [(0, 0, 0), (cut + .3, 1, .3), (12.5, 0, .4)])]
    o += [st.fade(st.move(card(x1, 'CLI のフォルダ', '30 日で消える'), [(0, STILL, 'linear'), (cut, STILL, IN), (cut + .7, (0, 46), 'step-end'), (12, STILL, 'linear')]), gone), card(x2, 'Utatane のフォルダ', 'conversations')]
    b = Bird(st, cx, y - 14, 62, 'awake'); b.wait(.8).blink().look(-10, .6).at(cut).look(16, .7).blink().flutter(4).face(-1).look(10, .7).chirp(2).face(1).doze(1).blink()
    o += [sc.nest(cx, y, 50, (-26, -9, 9, 26), 1.5, b), text(cx, y + 28, '会話の中身は 1 つだけ', 15, WHITE, 'middle', 600)]
    return page(st, W, H, *o)

# ---- light: asleep on a cloud
@fig('light', 'すべての会話が休眠しているとき、本体のメモリは約 4 MB、CPU の使用はほぼ 0。1 つのプロセス: Rust で書いた 1 つのプロセスが、端末、通信、画面の配信を受け持つ。出力は 1 部だけ: 端末の出力は会話ごとに 1 MB までを 1 部だけ持ち、PC とスマホで共有する。窓は別のプロセス: ウィンドウを閉じるとその分のメモリも空き、通知は届き続ける。Codex は 1 つのサーバー: 会話が増えてもサーバーは 1 つで、使わなくなれば止める。MCP は使うときだけ: 道具の一覧は保存したものを返し、使われたときにサーバーを起動する。増やしたら測る: 機能を足すたびに測り、上限と記録を残す。雲の上で鳥が眠っている')
def light(tier, theme):
    W, c, st = TIERS[tier], THEME[theme], Stage(12); small = W < 600; m = 20 if small else 30; k = 1 if W == 838 else .84 if W == 620 else .85; H0 = 262 if small else 214
    o = [rect(0, 0, W, H0, DAY), text(m, 48, 'すべて休眠しているときの本体', 15, NAVY, weight=600), Word('約 4 MB', 62 * k, 'Black').at(m, 114 if not small else 104, NAVY), Word('CPU の使用はほぼ 0', 20 * k + (1 if small else 0), 'Bold').at(m, 154 if not small else 136, NAVY)]
    cx, cy, s = (W * .76, 164, 1.25 * k) if not small else (W * .66, 236, .95); b = Bird(st, cx, cy - 42 * s, 108 * k if not small else 84); b.at(5.2).peek(.9).to('w', .7, .2).wait(.3).to('w', 1, .2)
    if not small: o += [st.move(cloud(W * .42, 200, .4), [(0, STILL, IO), (6, (22, 0), IO), (12, STILL, IO)])]
    o += [st.move(cloud(cx - 75 * s, cy, s, '#cde2fa') + str(b), [(0, STILL, IO), (3, (7, -7), IO), (6, STILL, IO), (9, (-7, -5), IO), (12, STILL, IO)])]
    rows = [('1 つのプロセス', 'Rust で書いた|1 つのプロセスが、|端末、|通信、|画面の配信を|受け持ちます。'), ('出力は 1 部だけ', '端末の出力は|会話ごとに|1 MB までを|1 部だけ持ち、|PC とスマホで|共有します。'), ('窓は別のプロセス', 'ウィンドウを|閉じると|その分の|メモリも空き、|通知は|届き続けます。'),
            ('Codex は 1 つのサーバー', '会話が|増えても|サーバーは|1 つで、|使わなくなれば|止めます。'), ('MCP は使うときだけ', '道具の一覧は|保存したものを|返し、|使われたときに|サーバーを|起動します。'), ('増やしたら測る', '機能を|足すたびに測り、|上限と記録を|残しています。')]
    g, cols = 24, 1 if small else 3; w = (W - (cols - 1) * g) / cols; y = H0 + 36
    for r in range(0, 6, cols):
        low = 0
        for i, (a, t) in enumerate(rows[r:r + cols]):
            x = i * (w + g); p, e = para(x, y + 27, t, 15, c['muted'], w, 1.6); o += [fit(a, 18, w).at(x, y, c['ink']), p]; low = max(low, e)
        y = low + (14 if small else 22)
    return page(st, W, y - (28 if small else 36), *o)

# ---- promises
PROM = [('勝手に答えない', '「実行してよいか」にも|「信頼するか」にも、|代わりに|答えることは|ありません。', sc.wait), ('会話を消さない', '消す機能が|ありません。|アーカイブは|一覧から|隠すだけです。', sc.brood),
        ('認証情報を読まない', 'ログインは|各 CLI に|任せます。|残り枠も、|CLI が知らせる|値だけを|使います。', sc.key), ('外に開かない', '待ち受けは|127.0.0.1 だけ。|スマホからは|自分の Tailscale|アカウントで|確かめてから|入れます。', sc.shutter)]
@fig('promises', '勝手に答えない: コマンドの確認にも「このフォルダを信頼するか」という質問にも、Utatane が代わりに答えることはない。会話を消さない: 会話を消す機能がなく、アーカイブは一覧から隠すだけ。認証情報を読まない: ログインは各 CLI に任せ、残り枠も CLI が知らせる値だけを使う。外に開かない: 待ち受けは 127.0.0.1 だけで、スマホからは自分の Tailscale アカウントで確かめてから入れる')
def promises(tier, theme):
    W, c, st = TIERS[tier], THEME[theme], Stage(14); cols = 2 if W > 700 else 1; g = 30; w = (W - g * (cols - 1)) / cols; pw = {324: 116, 460: 150, 620: 190}.get(W, 150); o, y = [], 0
    for r in range(0, 4, cols):
        low = 0
        for i, (name, body, art) in enumerate(PROM[r:r + cols]):
            x = i * (w + g); tx, room = x + pw + 16, w - pw - 16; p, e = para(tx, y + 46, body, 15, c['muted'], room, 1.55); o += [box(x, y, pw, 104, art(st, pw, 104)), fit(name, 20, room).at(tx, y + 19, c['ink']), p]; low = max(low, e - 14, y + 104)
        y = low + 28
    return page(st, W, y - 28, *o)

# ---- needs, steps, limits
@fig('needs', '必要なもの。Windows 11。Rust の安定版と、Visual Studio の C++ ビルドツール、Windows SDK（Rust のインストール時に案内される）。PowerShell 7。Claude Code、Codex、Antigravity の CLI のうち、使うもの（先にログインしておく）')
def needs(tier, theme):
    W, c, st = TIERS[tier], THEME[theme], Stage(12); y, o = 0, []
    for a, t in (('Windows 11', ''), ('Rust の安定版', 'C++ ビルドツールと|Windows SDK も|要ります。|Rust の|インストール時に|案内されます。'), ('PowerShell 7', ''), ('使う CLI', 'Claude Code、|Codex、|Antigravity の|うち、|使うもの。|先に|ログインして|おきます。')):
        o += [rect(0, y + 4, 26, 22, c['perch']), f'<path d="M7 {n(y + 15)}l5 5 8-10" fill="none" stroke="{NAVY}" stroke-width="3" stroke-linecap="round" stroke-linejoin="round"/>', Word(a, 18.5).at(40, y + 22, c['ink'])]
        if not t: y += 42; continue
        p, e = para(230, y + 21, t, 15, c['muted'], W - 232) if W > 600 else para(40, y + 48, t, 15, c['muted'], W - 42, 1.55); o += [p]; y = max(y + 42, e - (3 if W > 600 else 2))
    b = Bird(st, W - 28, 30, 40, 'awake', 1, **tint(c)); b.wait(.6).look(-14, .6).blink().chirp(1).look(-18, .8).blink().peck(1).doze(1); o += [rect(W - 56, 30, 56, 5, c['perch']), b]
    return page(st, W, y - 8, *o)
def on_one(b, W, down): b.wait(.6).peck(2).hop(0, 0, 8, .3).peck(3).look(14, .4).blink().hop(0, 0, 8, .3).chirp(2)
def on_two(b, W, down): b.at(1.6).wake().hop(0, 0, 9).chirp(1).peck(2).blink().doze(2).sleep()
def on_three(b, W, down): t = 1.6 if W < 500 else 2.2; b.wait(.7).look(14, .3).fly(W - 60, down, 9, t).chirp(2).face(1).peck(1).blink().fly(60 - W, -down, 9, t).face(-1)
def step(num, name, act, T, pose):
    def draw(tier, theme):
        W, c, st = TIERS[tier], THEME[theme], Stage(T); top, y = 40, 84; b = Bird(st, 22, top, 34, pose, -1, **tint(c)); act(b, W, y - top)
        return page(st, W, y + 6, rect(0, top, 44, 44, c['perch']), Word(num, 34, 'Black').at(22, 74, NAVY, 'middle'), Word(name, 21 if W < 400 else 24).at(58, 72, c['ink']), rect(44, y, W - 44, 1.5, c['rule']), b)
    return draw
for i, (name, act, T, pose, what) in enumerate((('インストールする', on_one, 10, 'awake', '鳥が番号のブロックをつついている'), ('エージェントを起動する', on_two, 12, 'sleep', '眠っていた鳥が起きる'), ('スマホから使う', on_three, 12, 'awake', '鳥が番号のブロックから外へ飛び、戻ってくる')), 1): fig(f'step-{i}', f'{i}. {name}（{what}）')(step(str(i), name, act, T, pose))
@fig('limits', 'Utatane を終了すると、作業中のエージェントも止まる。会話は残り、次に開いたときに再開できる。iPhone での通知、スマホからの「許可」、実際に利用制限に達したあとの自動再開、何時間も続けた長い会話の再開は、まだ十分に確かめていない。各 CLI の更新で、動かなくなることがある。費用は公開単価からの概算で、定額契約の請求額ではない')
def limits(tier, theme):
    W, c = TIERS[tier], THEME[theme]; o, y = [], 0; x = 300 if W > 700 else 236 if W > 600 else 0
    for a, t in (('終了すると全員止まる', '作業中の|エージェントも|止まります。|会話は残り、|次に開いたときに|再開できます。'), ('まだ十分に確かめていない', 'iPhone での通知、|スマホからの|「許可」、|実際に|利用制限に|達したあとの|自動再開、|何時間も続けた|長い会話の|再開。'), ('CLI の更新に左右される', '各 CLI の|更新で、|動かなくなる|ことが|あります。'), ('費用は概算', '公開単価からの|概算です。|定額契約の|請求額では|ありません。')):
        p, e = para(x, y + (32 if x else 58), t, 15, c['muted'], W - x); o += [fit(a, 18, x - 16 if x else W).at(0, y + 33, c['ink']), p]; y = max(y + 52, e - 2); o += [rect(0, y, W, 1.5, c['rule'])]
    return page(Stage(5), W, y + 2, *o)

# ---- the closing: one after another they nod off, and their lights go out
@fig('closing', 'おやすみ。鳥たちが順に眠り、街の明かりが消えていく')
def closing(tier, theme):
    W, st = TIERS[tier], Stage(18); small = W < 600; H, base = 300, 214; m = 3 if small else 5; g = W / m
    o = [rect(0, 0, W, H, NIGHT), stars([(W * a, b) for a, b in ((.08, 40), (.2, 86), (.33, 30), (.5, 64), (.62, 24), (.94, 50))]), f'<circle cx="{n(W * .82)}" cy="66" r="34" fill="{SUN}"/>']
    for i in range(m):
        hh, order = (62, 96, 44, 80, 56)[i], ((1, 2, 0) if small else (2, 4, 0, 3, 1))[i]; x, y = i * g + 5, base - hh; b = Bird(st, x + (g - 10) / 2, y, min(58, g * .55), 'awake', -1 if i % 2 else 1)
        b.at(.2 + i * .15).peck(1).blink().at(1.2 + order * (2.6 if small else 1.6)).doze(1 if order < m - 1 else 2).sleep(); z = b.t; b.at(15.2 + order * .12).wake().hop(0, 0, 10)
        o += [house(st, x, y, int((g - 14) // 14), (hh - 4) // 14, 14, 7, [(0, 1, 0), (z - 1, 0, .8), (15.3 + order * .12, 1, .3)]), rect(x - 3, y, g - 4, 6, AMBER), b]
    w = Word('おやすみ', 42, 'Black'); tx = (W - w.w - 40) / 2; blink = [(0, 1, 0)] + [q for i in range(8) for q in ((1 + i * 2, 0, .02), (2 + i * 2, 1, .02))]
    return page(st, W, H, *o, rect(0, base, W, H - base, WALL), w.at(tx, 270, WHITE), st.fade(rect(tx + w.w + 8, 266, 30, 8, AMBER), blink))

if __name__ == '__main__':
    os.makedirs(OUT_DIR, exist_ok=True); only = sys.argv[1:]
    for name, (draw, tiers) in FIGS.items():
        if only and name not in only: continue
        for tier in tiers:
            for theme in THEME:
                try: s = draw(tier, theme)
                except Exception as e: raise RuntimeError(f'{name} {tier} {theme}') from e
                open(os.path.join(OUT_DIR, f'{name}{"" if tier in ("wide", "one") else "-" + tier}-{theme}.svg'), 'w', encoding='utf-8', newline='\n').write(s)
    for k, v in ALT.items():
        if len(FIGS[k][1]) == 1: v['native'] = True
    cfg = dict(assets='docs/readme', hide='docs/readme/hide.svg', textLinks=False, figures=ALT)
    open(os.path.join(ROOT, 'github-readme-svg.config.json'), 'w', encoding='utf-8', newline='\n').write(json.dumps(cfg, ensure_ascii=False, indent=2) + '\n')
