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
    s = re.sub(r'(?<=[ぁ-んァ-ヶ一-龥])\|(?=[A-Za-z0-9])', '| ', s)      # a space between Japanese and Latin, unless a line breaks there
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
SECTIONS = [('background', '背景', 12, sc.wire, '開いたままの鳥が並ぶ電線に、もう 1 羽が止まって線がたわむ'), ('how', 'うたた寝の仕組み', 11, sc.panes, '起きている鳥、うとうとする鳥、眠る鳥'),
            ('features', '特長', 11, sc.flight, '鳥が止まり木から止まり木へ飛ぶ'), ('promises', '大切にしたこと', 13, sc.eggs, '鳥が巣の卵を確かめ、また温める'),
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
           ('swemux', 'swe-mux', 'https://github.com/jatoran/swe-mux', 'out', 0), ('design', '設計とその理由', 'docs/DESIGN.md', 'right', 0), ('dev', '開発とテスト', 'docs/DEVELOPMENT.md', 'right', 0),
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
for key, label in (('away', '席を離れても、続きができる'), ('keep', '古い会話も残る'), ('light', '本体も軽い'), ('more', 'ほかにできること'), ('needs', '必要なもの'), ('update', '更新'), ('remove', 'アンインストール')): fig(f's-{key}', label, ('one',))(sub(label))

# ---- the roof of the screenshot: the one that is up tiptoes up to the one that sleeps
@fig('roof', '画面の上を、起きている鳥が眠っている鳥のそばまで忍び足で歩き、戻っていく')
def roof(tier, theme):
    W, c, st = TIERS[tier], THEME[theme], Stage(22); y, bw = 50, 46; a, z = W * .9, W * .2; s = Bird(st, z, y, bw, 'sleep', -1, **tint(c)); w = Bird(st, a, y, bw, 'awake', 1, **tint(c)); d = z + 60 - a; v = max(50, -d / 6)
    w.wait(.8).blink().walk(d * .85, v).look(12, .4).walk(d * .15, 24, .3, 5).look(-10, .9).blink().wait(.2); t = w.t; s.at(t).peek(.7)
    w.at(t + .2).hop(0, 0, 10, .3).walk(-d * .15, 30, .24, 5).walk(-d * .85, v).face(1).blink(); s.at(t + 1.6).to('s', (1.06, .9), .3).wait(.5).to('s', (1, 1), .5)
    return page(st, W, y + 5, rect(0, y, W, 5, c['perch']), s, w)

# ---- memory: a lit window is 1 MB
@fig('memory', 'Claude の会話 1 つのメモリ（Utatane を含む）。起きているとき 229 MB、眠っているとき 3.3 MB。窓 1 つが 1 MB のビルで、起きているときは 229 の窓が灯り、眠っているときは 3.3 だけ残る。30 分使わないと眠り、話しかけると 4〜5 秒で起きる')
def memory(tier, theme):
    W, st = TIERS[tier], Stage(15); two = W > 600
    pitch, cell, cols = {324: (13, 8, 21), 460: (13, 8, 31), 620: (11, 7, 23), 838: (15, 10, 23)}[W]; rows = -(-229 // cols); bw, bh = cols * pitch + 13, rows * pitch + 13
    top, gap = 128, 162; H = top + bh + 80 if two else top + bh + gap + bh + 78; big, bird_w = (58, 84) if W != 620 else (44, 64)
    o = [rect(0, 0, W, H, NIGHT), stars([(W * a, b) for a, b in ((.24, 34), (.48, 26), (.5, 92), (.07, 50), (.73, 30))] if two else [(W * .1, 34), (W * .4, 24), (W * .07, top + bh + 60)])]
    places = [(W * .036, top), (W - W * .036 - bw, top)] if two else [((W - bw) / 2, top), ((W - bw) / 2, top + bh + gap)]
    for i, ((x, y), lit, label, num, dim) in enumerate(zip(places, (229, 3.3), ('起きているとき', '眠っているとき'), ('229', '3.3'), (WHITE, AMBER))):
        o += [rect(x, y, bw, bh, WALL), rect(x - 6, y, bw + 12, 7, AMBER), windows(x + 7, y + 16, cols, lit, 229, pitch, cell, AMBER, OFF)]; B = Bird(st, x + bird_w * .66, y, bird_w, 'sleep' if i else 'awake')
        if i: B.at(6).peek(.7)
        else:
            o += [st.fade(rect(x + 7 + a * pitch, y + 16 + b * pitch, cell, cell, '#fff0cf'), [(0, 0, 0), (.7 + j * 2.1, 1, .15), (1.9 + j * 2.1, 0, .3)]) for j, (a, b) in enumerate(((3, 2), (9, 5), (15, 1), (18, 6), (6, 4), (12, 3)))]
            B.wait(.6).peck(3).look(14, .5).blink().hop(0, 0, 22).chirp(2).wait(.3).peck(2).face(-1).look(-10, .6).face(1).blink().peck(3).wait(.2).hop(0, 0, 14)
        nw, mb, r = Word(num, big, 'Black'), Word('MB', big * .43), x + bw; o += [B, mb.at(r, y - 16, dim, 'end'), nw.at(r - mb.w - 7, y - 16, dim, 'end'), text(r, y - big * .72 - 30, label, 15, SOFT, 'end', 600)]
    yb = top + bh; nap, up, unit = '30 分使わないと眠る', '話しかけると 4〜5 秒で起きる', '窓 1 つが 1 MB'; z = 15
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
fig('steps', '1. 眠る: 誰も見ていない会話が 30 分使われないと、プロセスを終了する。空きメモリが少ないときは、長く放っている会話から早めに眠らせる。2. 眠ったまま読める: 会話は一覧に残り、開くと最後の回答が出る。読むだけなら起こさない。3. 起きる: 「再開」を押すか文を送ると、4〜5 秒ほどで続きから始まる')(strip([
    ('眠る', '誰も見ていない|会話が|30 分|使われないと、|プロセスを|終了します。', sc.sleep), ('眠ったまま読める', '開くと|最後の回答が|出ます。|読むだけなら|起こしません。', sc.read), ('起きる', '「再開」を|押すか|文を送ると、|4〜5 秒ほどで|続きから|始まります。', sc.wake)], 12.5))
fig('keep', '1 か所で見つかる: Claude Code、Codex、Antigravity の会話を、フォルダごとに新しい順で並べる。Utatane の外で始めた会話も、Codex と Antigravity のアプリで話した会話も出る。中身まで探せる: 全文検索は 2.2 GB の会話で約 4 秒だった。索引は作らない')(strip([
    ('1 か所で見つかる', '3 つの CLI の会話を、|フォルダごとに|新しい順で|並べます。|Utatane の外で|始めた会話も|出ます。', sc.find), ('中身まで探せる', '全文検索は|2.2 GB の会話で|約 4 秒でした。|索引は|作りません。', sc.search)], 15, 112))
fig('more', '並べる: 別々のフォルダの会話を、画面を分けて並べる。残りを見る: 5 時間と週の残り枠、API 料金に当てはめた費用の概算を見る。横に開く: Git の変更、ファイル、メモを会話の横に開く。任せる: エージェントが別のエージェントに仕事を頼む（ほかのフォルダの相手には、利用者の許可が必要）。分け合う: MCP サーバーを 3 つの CLI で共有し、使うときだけ起動する')(strip([
    ('並べる', '別々のフォルダの|会話を、|画面を|分けて|並べます。', sc.split), ('残りを見る', '5 時間と|週の残り枠と、|費用の|概算を|見られます。', sc.gauge), ('横に開く', 'Git の変更、|ファイル、|メモを|会話の横に|開きます。', sc.diff),
    ('任せる', 'エージェントが|別の|エージェントに|仕事を|頼めます。', sc.handoff), ('分け合う', 'MCP サーバーを|3 つの CLI で|共有し、|使うときだけ|起動します。', sc.lamp)], 13, 88, 700, 104, 18))

# ---- away from the desk
AWAY = [('確認に答える', 'コマンドを|実行して|よいかの確認に、|その場で|許可か拒否を|選べます。', sc.ask), ('次を頼んでおく', '作業中の相手にも|次の指示を|予約できます。|画像も|送れます。', sc.queue),
        ('制限が解けたら続ける', '利用制限に|達したら、|解除後に|続きを送るよう|予約できます。', sc.limit), ('できたものを見る', 'PC で動かしている|開発中の|ページを、|スマホで|開けます。', sc.show)]
def shot(name, crop, w):
    from PIL import Image
    im = Image.open(os.path.join(ROOT, 'docs', 'images', name)).convert('RGB').crop(crop); im = im.resize((w, round(im.height * w / im.width)), Image.LANCZOS)
    b = io.BytesIO(); im.save(b, 'WEBP', quality=88, method=6); return base64.b64encode(b.getvalue()).decode()
@fig('away', '確認に答える: コマンドを実行してよいかの確認が届いたら、その場で許可か拒否を選べる。次を頼んでおく: 作業中の相手にも次の指示を予約でき、画像も送れる。制限が解けたら続ける: 利用制限に達したら、解除後に続きを送るよう予約でき、眠っている会話も時刻になれば起こして送る。できたものを見る: PC で動かしている開発中のページをスマホで開ける。あわせて、スマホの実際の画面。コマンドを実行してよいかの確認と、拒否・許可のボタンが出ている')
def away(tier, theme):
    W, c, st = TIERS[tier], THEME[theme], Stage(14); side = W > 600; pw = {838: 290, 620: 220}.get(W, W); L = W - pw - 26 if side else W; pic = 116 if W in (838, 460) else 96; o, y = [], 0
    for name, body, art in AWAY:
        x = pic + 16; p, e = para(x, y + 42, body, 15, c['muted'], L - x, 1.5); o += [box(0, y, pic, 74, art(st, pic, 74)), fit(name, 18, L - x).at(x, y + 17, c['ink']), p]; low = max(y + 74, e - 15); y = low + (30 if W > 700 else 22)
    ph = max(low, 400) if side else 390; px, py = (W - pw, 0) if side else (0, low + 26); fw = {838: 226, 620: 184}.get(W, 236); x = (pw - fw) / 2
    b = Bird(st, x + fw * .25, 76, 54, 'awake', -1); b.wait(.6).blink().walk(fw * .5, 60).look(-20, .7).hop(0, 0, 12).chirp(2).face(1).walk(-fw * .5, 60).look(-20, .6).face(-1).wait(.3).blink()
    o += [box(px, py, pw, ph, rect(0, 0, pw, ph, DUSK) + f'<circle cx="{n(pw * .84)}" cy="46" r="24" fill="{SUN}"/>' + rect(0, ph - 40, pw, 40, '#35619f')
              + f'<rect x="{n(x)}" y="76" width="{fw}" height="{n(ph)}" rx="16" fill="#0a0b0d" stroke="{WHITE}" stroke-width="3"/><image x="{n(x + 7)}" y="87" width="{fw - 14}" height="{n((fw - 14) * 1160 / 780)}" href="data:image/webp;base64,{shot("phone-ask.png", (0, 0, 780, 1160), 520)}"/>' + str(b))]
    return page(st, W, max(low, ph) if side else py + ph, *o)

# ---- one egg on two strings: when one is cut, the other holds
@fig('link', 'CLI が消しても残る: Claude Code は標準の設定では 30 日を過ぎた会話を消す。Utatane は会話ファイルにもう 1 つの名前（ハードリンク）を付けるので、元が消えても残り、容量も増えない。2 本のひもで吊った卵の、CLI 側のひもが切れても、Utatane 側のひもで残っている')
def link(tier, theme):
    W, st = TIERS[tier], Stage(15); small = W < 600; H = 384 if small else 290; cx = W * .5 if small else W * .72; dx = min(88, W * .27); top, L, cut = 85, 128, 4.2; x1, x2 = cx - dx, cx + dx
    lean = math.asin(dx / L); a0, ey = math.degrees(lean), top + L * math.cos(lean); o = [rect(0, 0, W, H, DAY), cloud(W * (.44 if not small else .02), 262 if not small else 210, .5), rect(x1 - 60 if not small else 0, 52, dx * 2 + 120 if not small else W, 7, AMBER)]
    def tag(x, s): z = Word(s, 14, 'Bold'); return rect(x - z.w / 2 - 9, 59, z.w + 18, 26, WHITE) + z.at(x, 77, NAVY, 'middle')
    o += [st.fade(f'<path d="M{n(x1)} {top}L{n(cx)} {n(ey)}" stroke="{NAVY}" stroke-width="2.5"/>', [(0, 1, 0), (cut, 0, .06), (12.7, 1, .4)])]
    swing = [(0, a0, 'linear'), (cut, a0, IO)] + [(cut + .6 + i * .6, v, IO) for i, v in enumerate((-22, 14, -9, 5, -2, 0))] + [(11.4, 0, IO), (12.6, a0, 'linear')]
    hold = f'<path d="M0 0V{L}" stroke="{NAVY}" stroke-width="2.5"/><ellipse cx="0" cy="{L + 24}" rx="22" ry="28" fill="{EGG}"/><path d="M-8 {L + 17}l8 7-8 7M3 {L + 32}h9" fill="none" stroke="{NAVY}" stroke-width="4" stroke-linecap="round" stroke-linejoin="round"/>'
    o += [f'<g transform="translate({n(x2)} {top})">' + st.move(hold, swing, lambda v: f'rotate({n(v)}deg)', f' transform="rotate({n(a0)})"') + '</g>', tag(x2, 'Utatane の名前')]
    o += [st.fade(st.move(tag(x1, 'CLI の名前'), [(0, STILL, 'linear'), (cut, STILL, IN), (cut + .9, (0, 90), 'step-end'), (12, STILL, 'linear')]), [(0, 1, 0), (cut + .3, 0, .6), (12.5, 1, .5)]),
          st.fade(Word('30 日', 20).at(x1 - 22, 122, '#a02018', 'middle'), [(0, 0, 0), (cut - 1.6, 1, .3), (cut + 2.4, 0, .5)])]
    b = Bird(st, cx, 52, 44, 'awake'); b.wait(.6).blink().look(-12, .6).at(cut + .05).hop(0, 0, 8, .3).flutter(4).face(-1).look(-24, 1.4).blink().chirp(1).look(-24, .6).face(1).blink(); o += [b]
    if small: o += [Word('CLI が消しても残る', 19).at(18, H - 94, NAVY), para(18, H - 66, 'もう 1 つの名前を|付けておくので、|元が消えても|残ります。|容量も|増えません。', 15, NAVY, W - 32, 1.55)[0]]
    else: tw = x1 - 60 - 28 - 14; o += [fit('CLI が消しても残る', 21, tw).at(28, 60, NAVY), para(28, 92, 'Claude Code は、|標準の設定では|30 日を|過ぎた会話を|消します。|もう 1 つの|名前を|付けておくので、|元が|消えても残り、|容量も|増えません。', 15, NAVY, tw, 1.6)[0]]
    return page(st, W, H, *o)

# ---- light: asleep on a cloud
@fig('light', 'すべての会話が眠っているとき、本体のメモリは約 4 MB、CPU の使用はほぼ 0。1 つのプロセスで動く: Rust で書いた本体が端末、通信、画面の配信を受け持つ。ウィンドウを閉じても働く: 閉じるとその分のメモリも空き、通知は届き続ける。重くしない: 機能を足すたびに測り、上限と記録を残す。雲の上で鳥が眠っている')
def light(tier, theme):
    W, c, st = TIERS[tier], THEME[theme], Stage(12); small = W < 600; m = 20 if small else 30; k = 1 if W == 838 else .84 if W == 620 else .85; H0 = 262 if small else 214
    o = [rect(0, 0, W, H0, DAY), text(m, 48, 'すべて眠っているときの本体', 15, NAVY, weight=600), Word('約 4 MB', 62 * k, 'Black').at(m, 114 if not small else 104, NAVY), Word('CPU の使用はほぼ 0', 20 * k + (1 if small else 0), 'Bold').at(m, 154 if not small else 136, NAVY)]
    cx, cy, s = (W * .76, 164, 1.25 * k) if not small else (W * .66, 236, .95); b = Bird(st, cx, cy - 42 * s, 108 * k if not small else 84); b.at(5.2).peek(.9).to('w', .7, .2).wait(.3).to('w', 1, .2)
    if not small: o += [st.move(cloud(W * .42, 200, .4), [(0, STILL, IO), (6, (22, 0), IO), (12, STILL, IO)])]
    o += [st.move(cloud(cx - 75 * s, cy, s, '#cde2fa') + str(b), [(0, STILL, IO), (3, (7, -7), IO), (6, STILL, IO), (9, (-7, -5), IO), (12, STILL, IO)])]
    rows = [('1 つのプロセスで動く', 'Rust で書いた本体が|端末、|通信、|画面の配信を|受け持ちます。'), ('ウィンドウを閉じても働く', '閉じると|その分の|メモリも空き、|通知は|届き続けます。'), ('重くしない', '機能を|足すたびに測り、|上限と記録を|残しています。')]
    g = 24; w = (W - 2 * g) / 3; low, y = 0, H0 + 36
    for i, (a, t) in enumerate(rows):
        x, room = (0, W) if small else (i * (w + g), w); p, e = para(x, y + 26, t, 15, c['muted'], room, 1.6); o += [fit(a, 18, room).at(x, y, c['ink']), p]; low = max(low, e - 14)
        if small: y = e + 14
    return page(st, W, low, *o)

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
