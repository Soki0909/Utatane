import { Terminal } from '/xterm.mjs'
import { FitAddon } from '/fit.mjs'

const $ = id => document.getElementById(id), enc = new TextEncoder(), store = localStorage
const KIND = { claude: 'Claude', codex: 'Codex', agy: 'Antigravity', shell: 'シェル' }
const STATE = { working: '作業中', waiting: '回答待ち', idle: '待機', background: '裏で作業中', asleep: '休眠', exited: '終了', unknown: '起動中' }
let S = { projects: [], sessions: [], queue: [], quota: {}, shares: [], wishes: [], gone: [] }
const phone = matchMedia('(max-width:760px),(pointer:coarse) and (hover:none)')

// ---- helpers

const say = (m, ms = 6000) => { $('msg').textContent = m; clearTimeout(say.t); if (m && ms) say.t = setTimeout(() => say(''), ms) }
function el(tag, props = {}, ...kids) {
  const { cls, ...p } = props, e = Object.assign(document.createElement(tag), p)
  if (cls) e.className = cls
  e.append(...kids.filter(k => k != null && k !== false))
  return e
}
function icon(name, cls = '') {
  const s = document.createElementNS('http://www.w3.org/2000/svg', 'svg'), u = document.createElementNS('http://www.w3.org/2000/svg', 'use')
  u.setAttribute('href', `#i-${name}`); s.setAttribute('class', `icon ${cls}`); s.setAttribute('aria-hidden', 'true'); s.append(u)
  return s
}
// A button that is only a picture still has a name, for a pointer and for a reader.
const ib = (name, label, onclick, props = {}) => el('button', { type: 'button', title: label, ariaLabel: label, onclick, ...props, cls: `ib ${props.cls ?? ''}` }, icon(name))
const kind = k => icon(k, `k-${k}`)
// `t` may still be on its way: Safari lets only the click itself start a copy.
async function copy(t, b) {
  const p = Promise.resolve(t), done = navigator.clipboard.write([new ClipboardItem({ 'text/plain': p.then(t => new Blob([t], { type: 'text/plain' })) })])
  done.catch(() => {}); await p; await done
  const u = b.querySelector('use'), was = u.was ??= u.getAttribute('href')
  u.setAttribute('href', '#i-check'); clearTimeout(u.t); u.t = setTimeout(() => u.setAttribute('href', was), 1500)
}
async function api(path, body) {
  const json = body && !(body instanceof Blob)
  const r = await fetch('/api' + path, body === undefined ? {} : { method: 'POST', headers: json ? { 'content-type': 'application/json' } : {}, body: json ? JSON.stringify(body) : body })
  if (!r.ok) throw Object.assign(Error(await r.text()), { status: r.status })
  return r.status === 204 ? null : (r.headers.get('content-type') ?? '').includes('json') ? r.json() : r.text()
}
const run = f => async (...a) => { try { await f(...a) } catch (e) { say(e.message) } }
const command = c => api('/do', c)
// Starting one agy may disturb another at its work, so then the user decides.
const boot = async (path, body, then) => {
  try { await then(await api(path, body)) } catch (e) {
    if (e.status !== 423) throw e
    say(''); confirm(e.message, '今起動すると、その作業が乱れることがあります。', 'それでも開く', () => boot(path, { ...body, beside: true }, then))
  }
}
const by = id => S.sessions.find(s => s.id === id)
const project = id => S.projects.find(p => p.id === id)
// It has answered, but what it started may still run.
const state = s => s.state !== 'live' ? s.state : s.doing === 'idle' && s.background > 0 && !s.ask ? 'background' : s.doing
const label = s => s.title || KIND[s.kind]
const number = s => s.kind === 'shell' ? '' : `#${s.id}`
const numberMark = s => number(s) && el('small', { cls: 'session-number', textContent: number(s) })
const withNumber = (s, title) => [title, number(s)].filter(Boolean).join(' ')
const inProject = s => `${project(s.project)?.name ?? ''} · ${label(s)}`
const caption = (s, title = inProject(s)) => el('span', { cls: 'session-caption', title: withNumber(s, title) }, el('span', { cls: 'cut', textContent: title }), numberMark(s))
const dot = s => el('i', { cls: `dot ${state(s)}`, title: STATE[state(s)] }, state(s) === 'asleep' && icon('doze'))

// One dialog at a time. `fill` gets a function that closes it.
function dialog(title, fill) {
  const d = $('dialog'), close = () => d.close()
  d.replaceChildren(el('h2', {}, title), ...fill(close))
  if (!d.open) d.showModal()
}
$('dialog').onclick = e => { if (e.target === e.currentTarget) e.currentTarget.close() }
// `first` may keep a press from going through.
const choices = (items, first) => items.filter(Boolean).map(([i, t, f, cls]) =>
  el('button', { cls, onclick: e => { if (first(e) !== false) run(f)() } }, KIND[i] ? kind(i) : icon(i), el('span', { textContent: t })))
const menu = (title, items) => dialog(title, close => [el('div', { cls: 'items' }, ...choices(items, close))])
const text = (title, value, done) => dialog(title, close => {
  const i = el('input', { value, ariaLabel: title })
  return [el('form', { onsubmit: e => { e.preventDefault(); close(); run(done)(i.value) } }, i, el('footer', {}, el('button', { type: 'button', textContent: 'やめる', onclick: close }), el('button', { cls: 'go', textContent: '決定' })))]
})
const confirm = (title, note, yes, done) => dialog(title, close => [el('p', { cls: 'dim', textContent: note }),
  el('footer', {}, el('button', { textContent: 'やめる', onclick: close }), el('button', { cls: 'danger', textContent: yes, onclick: () => { close(); run(done)() } }))])

// ---- terminals. Only what is on screen has one; the history lives in the core.

const panes = new Map()
class Pane {
  constructor(id) {
    this.id = id
    this.body = el('div', { cls: 'term' })
    // Kept from one state to the next, so that a press is not lost between them.
    this.nap = ib('doze', '休眠', () => nap(id))
    this.head = el('header', {}, el('i'), el('span'), this.nap, ib('x', 'この区画を外す', () => unsplit(id)))
    this.el = el('section', { cls: 'pane' }, this.head, this.body)
    this.el.addEventListener('pointerdown', () => { if (focus !== id) { focus = id; save(); draw() } }, true)
    this.body.addEventListener('paste', e => { const f = pictures(e.clipboardData?.files); if (f.length) { e.preventDefault(); e.stopPropagation(); hand(id, f) } }, true)
    this.el.ondragover = e => e.preventDefault()
    this.el.ondrop = e => { e.preventDefault(); hand(id, pictures(e.dataTransfer.files)) }
    this.touch()
    this.ro = new ResizeObserver(() => this.size())
    this.ro.observe(this.body)
  }
  update() {
    const s = by(this.id)
    this.el.classList.toggle('on', this.id === focus)
    const [mark, title] = this.head.children
    mark.replaceWith(dot(s)); title.replaceWith(caption(s)); this.nap.hidden = !naps(s)
    if (s.state === 'live') { if (!this.term) this.start() } else {
      this.stop()
      if (this.note !== s.state) {
        this.note = s.state
        this.body.replaceChildren(el('div', { cls: 'none' }, s.state === 'asleep' ? icon('bird', 'bird') : icon('stop'), el('p', { textContent: STATE[s.state] }),
          el('button', { cls: 'go', textContent: '再開', onclick: () => open(this.id, true) })))
        // Enough to read it by, without waking anything.
        if (s.conversation) answer(s).then(t => { if (!this.term && by(this.id)?.state === this.note) this.body.append(el('div', { cls: 'say', textContent: t })) }, () => {})
      }
    }
  }
  start() {
    this.note = null; this.body.replaceChildren()
    const t = this.term = new Terminal({ fontSize: phone.matches ? 12 : 14, scrollback: 2000, fontFamily: '"Cascadia Mono","BIZ UDGothic",Menlo,monospace', theme: { background: '#0b0c0e' } })
    this.fit = new FitAddon()
    t.loadAddon(this.fit); t.open(this.body)
    t.onData(d => { if (!this.muted) this.input(d) })
    t.attachCustomKeyEventHandler(e => {
      if (shortcut(e)) return false
      const c = e.ctrlKey && !e.altKey && e.code
      if (c === 'KeyC' && t.hasSelection()) { if (e.type === 'keydown') { navigator.clipboard.writeText(t.getSelection()); t.clearSelection() } return false }
      if (c === 'KeyV') return false
      if (e.key === 'Enter' && e.shiftKey) { if (e.type === 'keydown') this.input('\x1b\r'); return false }
      return true
    })
    this.connect()
    if (phone.matches) t.textarea.disabled = true
    else if (this.id === focus) t.focus()
  }
  connect() {
    const t = this.term, ws = this.ws = new WebSocket(`${location.protocol === 'https:' ? 'wss' : 'ws'}://${location.host}/ws/${this.id}`)
    let replay = false
    ws.binaryType = 'arraybuffer'
    ws.onopen = () => this.size()
    ws.onmessage = e => {
      if (typeof e.data === 'string') { replay = true; return }
      const d = new Uint8Array(e.data)
      // Old terminal queries in a replay must not be answered a second time.
      if (replay) { replay = false; this.muted = true; t.reset(); t.write(d, () => { this.muted = false }) } else t.write(d)
    }
    ws.onclose = () => { this.retry = setTimeout(() => { if (this.term && by(this.id)?.state === 'live') this.connect() }, 1000) }
  }
  // On a phone text comes from the draft alone, so a finger here only ever scrolls.
  // A program with a screen of its own is told of it as a wheel, line by line.
  touch() {
    let y, x, on, speed, at, glide, rest = 0
    const wheel = d => {
      const t = this.term, line = on.closest('.xterm')?.querySelector('.xterm-screen').clientHeight / t.rows || 16, n = Math.trunc((rest += d) / line)
      rest -= n * line
      if (t.buffer.active.type === 'normal' && t.modes.mouseTrackingMode === 'none') return n && t.scrollLines(n)
      for (let i = 0; i < Math.abs(n); i++) on.dispatchEvent(new WheelEvent('wheel', { deltaY: Math.sign(n), deltaMode: 1, clientX: x, clientY: y, bubbles: true, cancelable: true }))
    }
    const hear = (name, f) => this.body.addEventListener(name, e => {
      if (!this.term || !phone.matches || e.touches.length > 1) return
      e.preventDefault(); e.stopPropagation(); f(e)
    }, { capture: true, passive: false })
    hear('touchstart', e => { cancelAnimationFrame(glide); const t = e.touches[0]; x = t.clientX; y = t.clientY; on = e.target; speed = rest = 0; at = e.timeStamp; document.activeElement?.blur() })
    hear('touchmove', e => {
      const t = e.touches[0], d = y - t.clientY, ms = Math.max(1, e.timeStamp - at)
      if (!d) return
      y = t.clientY; at = e.timeStamp; speed = speed * .6 + d / ms * .4; wheel(d)
    })
    hear('touchend', e => {
      if (e.timeStamp - at > 80) return
      let last = performance.now()
      const step = now => {
        if (!this.term || Math.abs(speed) < .03) return
        wheel(speed * (now - last)); speed *= .996 ** (now - last); last = now; glide = requestAnimationFrame(step)
      }
      glide = requestAnimationFrame(step)
    })
  }
  size() {
    if (!this.term || !this.body.clientWidth) return
    this.fit.fit()
    if (this.ws.readyState === 1) this.ws.send(JSON.stringify([this.term.cols, this.term.rows]))
  }
  input(d) {
    if (this.ws?.readyState === 1) { this.ws.send(enc.encode(d)); return true }
    say('未接続です'); return false
  }
  send(d) {
    if (!this.input(d)) return false
    if (this.term?.buffer.active.type === 'normal') this.term.scrollToBottom()
    return true
  }
  stop() {
    clearTimeout(this.retry)
    if (!this.term) return
    this.ws.onclose = null; this.ws.close(); this.term.dispose(); this.term = null
  }
  drop() { this.stop(); this.ro.disconnect(); this.el.remove(); panes.delete(this.id) }
}
// A picture goes to the core as a file, and its path to the agent.
const hand = run(async (id, files) => {
  for (const f of files) {
    say('画像を送っています…', 0)
    const path = await api('/picture', f)
    say('')
    const p = `"${path}" `
    if (phone.matches) {
      if (focus === id && drafting === id) {
        draft.value += p; draft.oninput()
      } else if (by(id)) {
        const key = 'draft' + id
        store[key] = (store[key] ?? '') + p
      } else return say('画像を追加するセッションがありません')
    } else panes.get(id)?.input(`\x1b[200~${p}\x1b[201~`)
  }
})
const pictures = l => [...l ?? []].filter(f => f.type.startsWith('image/'))
const input = d => panes.get(focus)?.send(d) ?? (say('開いているセッションがありません'), false)

// ---- layout: a tree of { d: 'h'|'v', r, a, b } whose leaves are session ids

let layout = JSON.parse(store.layout ?? 'null'), focus = +store.focus || null
const save = () => { store.layout = JSON.stringify(layout); store.focus = focus ?? '' }
const leaves = n => n == null ? [] : typeof n === 'number' ? [n] : [...leaves(n.a), ...leaves(n.b)]
const swap = (n, id, to) => n === id ? to : n == null || typeof n === 'number' ? n : tidy({ ...n, a: swap(n.a, id, to), b: swap(n.b, id, to) })
const tidy = n => n.a == null ? n.b : n.b == null ? n.a : n

function show(id) {
  if (!leaves(layout).includes(id)) layout = leaves(layout).includes(focus) ? swap(layout, focus, id) : id
  focus = id; save(); draw()
}
// Going to one that sleeps does not wake it; `wake`, or a message, does.
const open = run(async (id, wake) => {
  document.body.classList.remove('open')
  show(id)
  side()
  if (wake && by(id)?.state !== 'live') { say('再開しています…', 0); await boot(`/s/${id}/wake`, {}, () => say('')) }
  if (!phone.matches) panes.get(id)?.term?.focus()
})
// One press, for nothing is lost by it: the core refuses while there is something to lose.
const naps = s => s?.state === 'live' && s.kind !== 'shell'
const nap = run(async id => { await api(`/s/${id}/sleep`, {}); say('') })
function split(d, id) {
  const at = focus
  if (leaves(layout).includes(id)) layout = swap(layout, id, null)
  layout = swap(layout, at, { d, r: .5, a: at, b: id })
  focus = id; save(); draw(); open(id)
}
function unsplit(id) {
  layout = swap(layout, id, null); focus = leaves(layout)[0] ?? null; save(); draw()
}

let shape, ready = false
function draw() {
  // Without the list every session would look closed.
  if (!ready) return
  const live = leaves(layout).filter(by)
  for (const id of leaves(layout)) if (!by(id)) layout = swap(layout, id, null)
  if (!live.includes(focus)) focus = live[0] ?? null
  const one = phone.matches, seen = document.hidden && !awake ? [] : one ? [focus].filter(Boolean) : live
  for (const p of [...panes.values()]) if (!seen.includes(p.id)) p.drop()
  for (const id of seen) if (!panes.has(id)) panes.set(id, new Pane(id))
  const now = JSON.stringify([one ? focus : layout, seen])
  if (now !== shape) {
    shape = now
    // Moving a terminal in the page takes the keyboard from it, in the middle of a word.
    const typing = document.activeElement?.closest?.('.pane') && document.activeElement
    const build = n => {
      if (typeof n === 'number') return panes.get(n).el
      const a = build(n.a), b = build(n.b), bar = el('i'), box = el('div', { cls: `split ${n.d}` }, a, bar, b)
      const set = () => { a.style.flex = `${n.r} 1 0`; b.style.flex = `${1 - n.r} 1 0` }
      set()
      bar.onpointerdown = e => {
        bar.setPointerCapture(e.pointerId)
        bar.onpointermove = e => { const r = box.getBoundingClientRect(); n.r = Math.min(.9, Math.max(.1, n.d === 'h' ? (e.clientX - r.x) / r.width : (e.clientY - r.y) / r.height)); set() }
        bar.onpointerup = () => { bar.onpointermove = null; save() }
      }
      return box
    }
    for (const p of panes.values()) p.el.style.flex = ''
    const root = seen.length ? build(one ? focus : layout) : null
    $('panes').replaceChildren(root ?? el('div', { cls: 'none' }, icon('bird', 'bird'), el('button', { cls: 'go', textContent: S.projects.length ? '新しく始める' : 'Projectを追加', onclick: () => S.projects.length ? create() : pick() })))
    $('panes').classList.toggle('many', seen.length > 1)
    if (typing?.isConnected) typing.focus()
  }
  for (const p of panes.values()) p.update()
  side(); corner(); bar(); drafts(); panel?.changed(); recall()
}

// ---- the list: Projects, and under each its sessions

// What was said before, by whoever started it. Read again when it may have changed.
let past = [], recalled = '', read = 0, words = '', found = null, unfolded = new Set()
const recall = run(async force => {
  if (!ready || document.hidden || phone.matches && !document.body.classList.contains('open')) return
  const key = JSON.stringify([S.projects.map(p => [p.id, p.root]), S.sessions.map(s => s.id)])
  if (force !== true && key === recalled && Date.now() - read < 120000) return
  recalled = key; read = Date.now()
  past = await api('/history')
  if (found) await search(); else side()
})
async function search() {
  const w = words, r = w && !numberQuery(w) ? await api('/history?words=' + encodeURIComponent(w)) : null
  if (w === words) { found = r; side() }
}
const numberQuery = w => /^#\d+$/.test(w)
const age = t => { const m = (Date.now() / 1000 - t) / 60; return m < 60 ? `${Math.max(1, Math.round(m))}分` : m < 1440 ? `${Math.floor(m / 60)}時間` : m < 43200 ? `${Math.floor(m / 1440)}日` : new Date(t * 1000).toLocaleDateString('ja', { month: 'numeric', day: 'numeric' }) }
// Those at work or waiting for the user, then by the last answer.
const busy = s => !!s.ask || s.state === 'live' && (['working', 'waiting'].includes(s.doing) || s.background > 0)
const recent = () => [...S.sessions].sort((a, b) => busy(b) - busy(a) || b.answered - a.answered)
// What sleeps and was not answered for a day is left to its Project.
const current = () => recent().filter(s => s.state === 'live' || s.id === focus || due(s) || Date.now() / 1000 - s.answered < 86400)
// Where to begin: what is at work, else the last to answer. A shell answers nothing.
function begin() {
  const all = recent(), s = all.find(s => s.kind !== 'shell') ?? all[0]
  if (!s) return
  if (!leaves(layout).includes(s.id)) layout = !phone.matches && leaves(layout).filter(by).includes(focus) ? swap(layout, focus, s.id) : s.id
  focus = s.id; save()
}
// What is still to be sent to a session: when, and whether it failed.
function due(s) {
  const all = S.queue.filter(q => q.session === s?.id)
  if (!all.length) return null
  const bad = all.some(q => q.failed), at = Math.min(...all.map(q => q.at || Infinity)), d = new Date(at * 1000)
  const when = at === Infinity ? '' : d.toDateString() === new Date().toDateString() ? d.toLocaleTimeString('ja', { hour: '2-digit', minute: '2-digit' }) : d.toLocaleDateString('ja', { month: 'numeric', day: 'numeric' })
  return { bad, when, n: all.length, title: bad ? '予約を送れませんでした' : `予約 ${all.length}件${when && ` · ${when}`}` }
}
function row(s, of) {
  const q = due(s)
  const b = el('button', { cls: s.state === 'live' ? 'row' : 'row rest', title: withNumber(s, `${project(s.project)?.name ?? ''} · ${KIND[s.kind]} · ${label(s)}`), onclick: () => open(s.id), oncontextmenu: e => { e.preventDefault(); sessionMenu(s) } }, kind(s.kind), el('span', { textContent: label(s) }), numberMark(s), of, q && el('i', { cls: q.bad ? 'due bad' : 'due', title: q.title }, icon('clock')), dot(s))
  b.setAttribute('aria-current', s.id === focus)
  return b
}
function side() {
  const list = $('list'), top = list.scrollTop, open_ = new Set(S.sessions.map(s => s.conversation).filter(Boolean)), hits = found && new Set(found.map(h => h.id))
  const like = t => !words || t.toLowerCase().includes(words.toLowerCase())
  // Until the core has looked inside them, titles alone.
  const exact = numberQuery(words), old = (exact ? [] : found ?? past.filter(h => like(h.title))).filter(h => !open_.has(h.id) && (words || !h.archived))
  // What is open, whatever its Project, stays in reach above them.
  const now = $('open'), down = now.scrollTop
  // What agents left there for the user to know.
  const told = (n, i, t, title) => n ? [el('button', { cls: 'row', title, onclick: run(async () => { document.body.classList.remove('open'); (await opened()).go('予約') }) }, icon(i), el('span', { textContent: `${t} ${n}件` }))] : []
  now.replaceChildren(...told(S.wishes.length, 'clock', '開始待ち', 'エージェントが頼んだセッションの順番待ち'), ...told(S.gone.filter(g => g.who).length, 'restore', '取り消された予約', 'エージェントが取り消した予約。元に戻せます'), ...words ? [] : current().map(s => row(s, el('small', { cls: 'of', textContent: project(s.project)?.name ?? '' }))))
  now.hidden = !now.childElementCount; now.scrollTop = down
  const month = Date.now() / 1000 - 30 * 86400
  const was = h => el('div', { cls: 'was', oncontextmenu: e => { e.preventDefault(); pastMenu(h) } },
    el('button', { cls: 'row', title: `${KIND[h.kind]} · ${h.title}`, onclick: () => resume(h) }, kind(h.kind), el('span', { textContent: h.title }), el('small', { textContent: age(h.at) })),
    h.archived ? ib('restore', 'アーカイブから戻す', () => shelve(h, false)) : ib('archive', 'アーカイブ', () => shelve(h, true)), ib('more', '会話の操作', () => pastMenu(h), { cls: 'touch' }))
  list.replaceChildren(...S.projects.filter(p => !p.hidden).flatMap(p => {
    const mine = S.sessions.filter(s => s.project === p.id && (exact ? number(s) === words : like(label(s)) || hits?.has(s.conversation))), before = old.filter(h => h.project === p.id), late = words ? [] : before.filter(h => h.at < month), more = 'old' + p.id, all = unfolded.has(more)
    if (words && !mine.length && !before.length) return []
    const shut = !words && !unfolded.has(p.id), urgent = shut && (mine.find(s => s.ask) ?? mine.find(s => state(s) === 'working') ?? mine.find(s => state(s) === 'background'))
    return [
      el('div', { cls: 'project' }, el('button', { ariaExpanded: String(!shut), title: p.root, onclick: () => { shut ? unfolded.add(p.id) : [p.id, 'old' + p.id].map(k => unfolded.delete(k)); side(); recall() } }, icon('fold'), el('span', { cls: 'cut', textContent: p.name })),
        urgent && dot(urgent), ib('plus', `${p.name}で新しく始める`, () => create(p.id)), ib('more', `${p.name}の操作`, () => projectMenu(p))),
      ...shut ? [] : [...mine.map(s => [s.answered, () => row(s)]), ...before.filter(h => words || h.at >= month).map(h => [h.at, () => was(h)])].sort((a, b) => b[0] - a[0]).map(r => r[1]()),
        // Nothing said for a month: out of the way, not archived.
        ...late.length && !shut ? [el('button', { cls: 'older', ariaExpanded: String(all), onclick: () => { all ? unfolded.delete(more) : unfolded.add(more); side() } }, icon('fold'), `以前の会話 ${late.length}`)] : [], ...all && !shut ? late.map(was) : []]
  }))
  const hidden = S.projects.filter(p => p.hidden)
  if (hidden.length && !words) list.append(ib('show', `隠したProject（${hidden.length}）`, () => menu('一覧に戻す', hidden.map(p => ['folder', p.name, () => command({ do: 'hide_project', id: p.id, hidden: false })]))))
  list.scrollTop = top
}
const field = document.querySelector('#find input')
field.oninput = () => { words = field.value.trim(); found = null; side(); clearTimeout(field.t); field.t = setTimeout(run(search), 500) }
field.onkeydown = e => { if (e.key === 'Escape') { field.value = ''; field.oninput() } }

// The conversation itself stays where it is. Only our list changes.
const shelve = run(async (h, archived) => { await command({ do: 'archive', conversation: h.id, archived }); await recall(true) })
const renamePast = (h, then) => text('会話の名前（空なら自動の題名）', h.title, async name => { await command({ do: 'rename_past', conversation: h.id, name }); await recall(true); then?.() })
const resume = run(async (h, anyway = false) => {
  say('再開しています…', 0)
  try { await boot('/s', { kind: h.kind, project: h.project, cwd: h.cwd, conversation: h.id, title: h.title, anyway }, s => { say(''); if (!by(s.id)) S.sessions.push(s); open(s.id) }) } catch (e) {
    say('')
    if (e.status === 409) return confirm(e.message, '両方で続けると、会話が混ざることがあります。', 'それでも開く', () => resume(h, true))
    if (e.status === 410) await peruse(h)
    throw e
  }
})
const peruse = async h => { document.body.classList.remove('open'); (await opened()).read(h) }
const pastMenu = h => menu(h.title, [['play', '再開', () => resume(h)], ['talk', '読む', () => peruse(h)], ['name', '名前を変える', () => renamePast(h)],
  ['folder', '別のProjectへ移す', () => menu('移す先', S.projects.filter(p => p.id !== h.project).map(p => ['folder', p.name, async () => { await command({ do: 'place', conversation: h.id, project: p.id }); await recall(true) }]))],
  h.archived ? ['restore', 'アーカイブから戻す', () => shelve(h, false)] : ['archive', 'アーカイブ', () => shelve(h, true)]])
function archive(p) {
  const all = past.filter(h => h.project === p.id && h.archived)
  dialog('アーカイブ', close => [el('div', { cls: 'items' }, ...all.map(h => el('div', { cls: 'line' }, kind(h.kind),
    el('span', { cls: 'cut', textContent: h.title, title: h.title }), el('small', { cls: 'dim', textContent: age(h.at) }),
    ib('talk', '読む', () => { close(); run(peruse)(h) }), ib('name', '名前を変える', () => renamePast(h, () => archive(p))), ib('restore', '一覧に戻す', async () => { await shelve(h, false); archive(p) }))),
  !all.length && el('p', { cls: 'none', textContent: '空です' }))])
}

// ---- the corner: what is left, and what this PC is doing

const LEFT = ['claude', 'codex', 'agy']
let pc
function corner() {
  const now = Date.now() / 1000
  const until = t => { const m = Math.max(1, Math.round((t - now) / 60)); return m < 60 ? `${m}分` : m < 1440 ? `${Math.floor(m / 60)}時間` : `${Math.floor(m / 1440)}日` }
  const cell = (q, end) => {
    const w = q?.windows.find(w => w.name === end || w.name === `Gemini ${end}`)
    if (!w) return el('span', { cls: 'dim', textContent: '—' })
    // Past its reset the old number says nothing any more.
    const over = w.reset && w.reset < now, left = Math.round(over ? 100 : w.left)
    const old = !over && now - q.at > 3600
    return el('span', { cls: old ? 'old' : left < 20 ? 'low' : '', title: old ? '1時間以上前の値です' : '' }, `${left}%`, el('small', { textContent: w.reset && !over ? ` ${until(w.reset)}` : '' }))
  }
  $('left').replaceChildren(el('i'), el('small', { textContent: '5時間' }), el('small', { textContent: '週' }),
    ...LEFT.flatMap(k => [el('span', { title: `${KIND[k]}の残り` }, kind(k)), cell(S.quota[k], '5時間'), cell(S.quota[k], '週')]))
  const n = S.sessions.filter(s => s.state === 'live').length, gb = mb => mb < 1000 ? `${mb} MB` : `${(mb / 1024).toFixed(1)} GB`
  const item = (i, v, title = '') => el('span', { title }, icon(i), v)
  $('pc').replaceChildren(item('run', `${n}`, '起動中のセッション'), item('cpu', pc ? `${pc.cpu}%` : '…', 'CPU（このPC全体）'), item('ram', pc ? gb(pc.core + pc.codex + (pc.window ?? 0) + Object.values(pc.sessions).reduce((a, b) => a + b, 0)) : '…', pc ? `PCのメモリ確保量（Utatane・PCの窓・エージェント）。PCの空き ${gb(pc.free)}` : ''))
}
async function measure() {
  // On a phone only while the list is open.
  if (!document.hidden && (!phone.matches || document.body.classList.contains('open'))) try { pc = await api('/memory'); corner() } catch { /* the link says so already */ }
}
setInterval(measure, 5000)
$('corner').onclick = run(async () => { document.body.classList.remove('open'); (await opened()).go('使用量') })

function bar() {
  const s = by(focus)
  // Side by side, each pane carries its own title.
  const one = s && !$('panes').classList.contains('many'), d = one ? dot(s) : el('i')
  $('title').replaceChildren(...one ? [caption(s)] : [])
  d.id = 'doing'; $('doing').replaceWith(d)
  $('beside').disabled = !s
  for (const b of lasts) b.disabled = !s?.conversation
  $('nap').hidden = !one || !naps(s)
  const late = due(s), b = $('queued')
  b.hidden = !late
  if (late) { b.title = b.ariaLabel = late.title; b.className = late.bad ? 'bad' : ''; b.replaceChildren(icon('clock'), [late.when, late.n > 1 && `×${late.n}`].filter(Boolean).join(' ')) }
  const waiting = S.sessions.filter(s => s.ask).length
  document.title = waiting ? `(${waiting}) Utatane` : 'Utatane'
  $('menu').classList.toggle('ask', !!waiting && !s?.ask)
  // The question of the session in view, else of any other.
  const q = s?.ask ? s : S.sessions.find(s => s.ask), key = JSON.stringify([q?.id, q?.ask, focus])
  if (bar.key === key) return
  bar.key = key
  $('ask').style.display = q ? 'block' : 'none'
  if (!q) return
  const answer = allow => run(() => command({ do: 'answer', id: q.id, ask: q.ask.n, allow }))
  const text = el('p', { textContent: q.ask.text }), go = el('button', { cls: 'go', textContent: '許可', disabled: q.ask.long, onclick: answer(true) })
  // Nobody should allow what they cannot read to its end.
  if (q.ask.long) {
    const more = el('button', { textContent: '全文を読み込む', onclick: run(async () => {
      more.disabled = true
      try { text.textContent = await api(`/s/${q.id}/ask/${q.ask.n}`); go.disabled = false } finally { more.disabled = false }
    }) })
    text.append('…\n', more); more.click()
  }
  $('ask').replaceChildren(el('b', { textContent: `${project(q.project)?.name ?? ''} · ${label(q)} が確認を求めています` }), text,
    el('div', {}, q.id !== focus && el('button', { textContent: '開く', onclick: () => open(q.id) }),
      ...q.ask.plain ? [el('button', { cls: 'box', textContent: '拒否', onclick: answer(false) }), go] : []))
}

// ---- commands

function create(id = by(focus)?.project ?? S.projects.find(p => !p.hidden)?.id) {
  if (!id) return pick()
  menu(project(id).name, starts(id, open))
}
const starts = (id, then) => Object.entries(KIND).map(([kind, t]) => [kind, t, async () => {
  say('起動しています…', 0)
  await boot('/s', { kind, project: id }, s => { say(''); if (!by(s.id)) S.sessions.push(s); then(s.id) })
}])
// Beside the session in view: another that is open, or a new one. To the right, unless told otherwise.
function beside() {
  let d = 'h'
  const s = by(focus), put = id => { if (leaves(layout).includes(s.id)) focus = s.id; split(d, id) }
  menu('並べる', [...S.sessions.filter(x => x.id !== s.id).map(x => [x.kind, `${project(x.project)?.name} · ${label(x)}`, () => put(x.id)]),
    ...starts(s.project, put).map(([k, t, f]) => [k, `新しい${t}`, f])])
  const ways = [['h', 'right', '右に'], ['v', 'below', '下に']].map(([k, i, t]) => el('button', { ariaPressed: String(k === d), onclick: e => { d = k; for (const b of ways) b.ariaPressed = String(b === e.currentTarget) } }, icon(i), t))
  $('dialog').firstChild.after(el('div', { cls: 'ways', role: 'group', ariaLabel: '向き' }, ...ways))
}
// Back from the end of the record to the last thing the agent said.
async function answer(s) {
  for (let before = 0, n = 0; n < 40; n++) {
    const p = await api(`/talk?kind=${s.kind}&id=${s.conversation}${before ? `&before=${before}` : ''}`), said = p.items.findLast(i => i.who === 'it')
    if (said) return said.text
    if (!(before = p.before)) break
  }
  throw Error('まだ回答がありません')
}
const pick = run(async path => {
  const d = await api('/dirs?path=' + encodeURIComponent(path ?? store.dir ?? ''))
  const go = p => () => pick(p), sep = d.path.endsWith('\\') ? '' : '\\'
  dialog('Projectにするフォルダ', close => [el('p', { cls: 'dim', textContent: d.path }),
    el('div', { cls: 'items' }, d.parent && el('button', { title: '上のフォルダ', ariaLabel: '上のフォルダ', onclick: go(d.parent) }, icon('up')), ...d.names.map(n => el('button', { onclick: go(d.path + sep + n) }, icon('folder'), el('span', { textContent: n })))),
    el('footer', {}, el('button', { textContent: 'やめる', onclick: close }), el('button', { cls: 'go', textContent: 'このフォルダを追加', onclick: () => { close(); store.dir = d.parent ?? ''; run(() => command({ do: 'add_project', root: d.path }))() } }))])
})
function projectMenu(p) {
  // Past the next one that can be seen: changing places with a hidden one shows nothing.
  const seen = S.projects.filter(x => !x.hidden).map(x => x.id), at = seen.indexOf(p.id)
  const move = (name, title, by) => seen[at + by] !== undefined && [name, title, () => {
    const ids = S.projects.map(p => p.id), i = ids.indexOf(p.id), j = ids.indexOf(seen[at + by])
    ids.splice(j, 0, ...ids.splice(i, 1))
    return command({ do: 'order_projects', ids })
  }]
  menu(p.name, [['archive', `アーカイブ（${past.filter(h => h.project === p.id && h.archived).length}）`, () => archive(p)],
    ['name', '名前を変える', () => text('Projectの名前', p.name, name => command({ do: 'rename_project', id: p.id, name }))],
    move('up', '上へ', -1), move('down', '下へ', 1), ['hide', '一覧から隠す', () => command({ do: 'hide_project', id: p.id, hidden: true })],
    ['out', '登録を外す', () => confirm(`${p.name} の登録を外しますか？`, 'フォルダと会話は消えません。', '外す', () => command({ do: 'remove_project', id: p.id })), 'danger']])
}
// What the panel offers for the session in view, and a right click in the list for any.
function acts(s) {
  return [['name', '名前を変える', () => text('セッションの名前（空なら自動の題名）', label(s), name => command({ do: 'rename_session', id: s.id, name }))],
    s.state !== 'live' ? ['play', '再開', () => open(s.id, true)] : naps(s) && !panes.has(s.id) && ['doze', '休眠', () => nap(s.id)],
    s.conversation && ['archive', 'アーカイブ', () => {
      const go = () => api(`/s/${s.id}/archive`, {}), n = S.queue.filter(q => q.session === s.id).length
      if (s.state !== 'live' && !n) return go()
      return confirm(`${label(s)} をアーカイブしますか？`, `セッションを閉じます。作業中なら止まります。${n ? `予約${n}件は取り消されます。` : ''}会話は残ります。`, 'アーカイブ', go)
    }],
    ['x', '閉じる', () => confirm(`${label(s)} を閉じますか？`, s.kind === 'shell' ? '実行中のコマンドも終わります。' : '作業中なら止まります。会話は一覧に残ります。', '閉じる', () => api(`/s/${s.id}/close`, {})), 'danger']]
}
const sessionMenu = s => menu(caption(s, label(s)), acts(s))

// ---- the panel, loaded when first wanted

let panel
const opened = async () => panel ??= (await import('/panel.js')).default({ $, el, icon, ib, kind, copy, api, run, KIND, project, state, phone, command, by, label, caption, acts: (s, first) => choices(acts(s), first), live: () => S, focused: () => by(focus), show })
$('talk').onclick = run(async () => (await opened()).toggle())

// ---- notifications

const bytes = s => Uint8Array.from(atob(s.replace(/-/g, '+').replace(/_/g, '/')), c => c.charCodeAt())
const worker = 'serviceWorker' in navigator ? navigator.serviceWorker.register('/sw.js').catch(() => null) : null
async function subscribe() {
  const r = await worker
  if (!r?.pushManager) throw Error('iPhoneでは、共有メニューから「ホーム画面に追加」して、そこから開くと使えます')
  if (await Notification.requestPermission() !== 'granted') throw Error('通知が許可されていません')
  const s = await r.pushManager.getSubscription() ?? await r.pushManager.subscribe({ userVisibleOnly: true, applicationServerKey: bytes(await api('/push')) })
  const { endpoint, keys } = s.toJSON()
  await api('/push', { endpoint, ...keys })
}
const LAUNCH = { claude: '--model opus', codex: '-m gpt-6.3-astra', agy: '--model gemini-4-neon' }
const launch = run(async () => {
  const o = await api('/options')
  dialog('起動オプション', close => {
    const f = Object.keys(LAUNCH).map(k => [k, el('textarea', { rows: 2, placeholder: LAUNCH[k].replace(' ', '\n'), value: (o.args[k] ?? []).join('\n'), ariaLabel: KIND[k] })])
    const line = el('input', { type: 'checkbox', checked: o.status_line }), consent = el('input', { type: 'checkbox', checked: o.consent }), awake = el('input', { type: 'checkbox', checked: o.awake })
    const u = o.codex, day = new Date(u.at * 1000).toLocaleDateString('ja-JP', { month: 'numeric', day: 'numeric' })
    const last = u.failed ? `更新に失敗（${day}）: ${u.failed}` : u.to ? `前回の更新（${day}）: ${u.from} → ${u.to}` : ''
    return [el('form', { onsubmit: e => {
      e.preventDefault(); close()
      run(async () => { await api('/options', { status_line: line.checked, consent: consent.checked, awake: awake.checked, args: Object.fromEntries(f.map(([k, t]) => [k, t.value.split('\n').map(x => x.trim()).filter(Boolean)]).filter(([, a]) => a.length)) }); say('保存しました。引数は次に起動するセッションから使います') })()
    } }, el('p', { cls: 'dim', textContent: '起動時に渡す引数を1行に1つずつ書きます。' }), ...f.map(([k, t]) => el('label', {}, KIND[k], t)),
      el('label', { cls: 'check' }, line, 'Claudeの下に残り枠を表示する（残り枠の取得に必要）'),
      el('label', { cls: 'check' }, consent, 'Codexの起動時の質問（追加したフォルダの信頼、更新）を許可する'),
      el('label', { cls: 'check' }, awake, '電源につないでいる間は、画面を消しても動き続ける'),
      el('small', { cls: 'dim', textContent: '電源ボタン、ふたを閉じる、手動のスリープでは止まります' }),
      el('details', {}, el('summary', { textContent: `信頼するフォルダ（${o.folders.length}）` }), ...o.folders.map(x => el('div', { textContent: x }))), ...last ? [el('p', { cls: 'dim', textContent: last })] : [], el('footer', {}, el('button', { type: 'button', textContent: 'やめる', onclick: close }), el('button', { cls: 'go', textContent: '保存' })))]
  })
})
$('setup').onclick = () => menu('設定', [
  ['set', '起動オプション', launch],
  // The core tells this PC by itself, and its window may not ask to be told.
  !window.chrome?.webview && ['bell', 'この端末で通知を受け取る', async () => { await subscribe(); await api('/push/test', {}); say('テスト通知を送りました') }],
  ['send', 'テスト通知を送る', async () => { await api('/push/test', {}); say('送りました') }]])
window.chrome?.webview?.addEventListener('message', e => { if (by(e.data)) open(e.data) })
if (navigator.serviceWorker) navigator.serviceWorker.onmessage = e => { if (by(e.data)) open(e.data) }

// ---- keys and drafts

// The last answer, whole: in the bar above on a PC, on a phone where the thumb is.
const lasts = [$('last'), ib('copy', '最後の回答をコピー')]
for (const b of lasts) b.onclick = run(e => copy(answer(by(focus)), e.currentTarget))
// All the others, loaded when first wanted.
let board
$('keys').append(
  lasts[1],
  ib('back', '左', () => input('\x1b[D')),
  ib('up', '上', () => input('\x1b[A')),
  ib('down', '下', () => input('\x1b[B')),
  ib('forward', '右', () => input('\x1b[C')),
  ib('paste', 'ペースト', paste),
  ib('backspace', '1文字消す', () => input('\x7f')),
  ib('more', 'その他のキー', run(async () => (board ??= (await import('/keys.js')).default({ $, el, icon, input }))())),
)
const draft = $('text')
let drafting
function drafts() {
  if (drafting === focus) return
  drafting = focus; draft.value = store[`draft${focus}`] ?? ''
}
draft.oninput = () => { draft.value ? store[`draft${focus}`] = draft.value : delete store[`draft${focus}`] }
async function paste() {
  const id = focus
  if (id == null) return say('開いているセッションがありません')
  if (!navigator.clipboard?.read) return say('このブラウザーではクリップボードを読み取れません')
  try {
    // Safari needs the read to start during the click itself.
    const items = await navigator.clipboard.read()
    const files = await Promise.all(items.flatMap(item => {
      const type = item.types.find(t => t.startsWith('image/'))
      return type ? [item.getType(type)] : []
    }))
    const plain = files.length ? null : items.find(item => item.types.includes('text/plain'))
    const text = plain ? await (await plain.getType('text/plain')).text() : ''
    if (focus !== id || drafting !== id) return say('セッションが切り替わったため、ペーストを中止しました')
    if (files.length) return hand(id, files)
    if (!text) return say('クリップボードに貼り付けられる文や画像がありません')
    draft.setRangeText(text, draft.selectionStart, draft.selectionEnd, 'end')
    draft.oninput()
  } catch (e) {
    say('クリップボードを読み取れませんでした。' + e.message)
  }
}
$('send').onsubmit = e => {
  e.preventDefault()
  const t = draft.value, id = focus
  const s = by(id)
  if (s && (s.state !== 'live' || s.hosted) && s.kind !== 'shell') return t && run(async () => {
    await command({ do: 'queue', id, text: t })
    if (store[`draft${id}`] === t) delete store[`draft${id}`]
    if (focus === id && draft.value === t) draft.value = ''
    say(s.hosted ? '終わったら送ります' : '起こして送ります')
  })()
  if (t && !input(t.includes('\n') ? `\x1b[200~${t}\x1b[201~` : t)) return
  draft.value = ''; delete store[`draft${id}`]
  setTimeout(() => panes.get(id)?.send('\r'), t ? 180 : 0)
}
function shortcut(e) {
  if (e.type !== 'keydown' || !e.altKey || e.ctrlKey || !/^Digit[1-9]$/.test(e.code)) return false
  const s = current()[e.code[5] - 1]
  if (s) { e.preventDefault(); open(s.id) }
  return !!s
}
addEventListener('keydown', e => { if (!e.target.closest?.('.term')) shortcut(e) })
$('pic').onclick = () => { const i = el('input', { type: 'file', accept: 'image/*', multiple: true }); i.onchange = () => hand(focus, pictures(i.files)); i.click() }
$('menu').onclick = () => { document.body.classList.toggle('open'); measure(); recall() }
$('main').addEventListener('pointerdown', e => { if (!e.target.closest('#menu')) document.body.classList.remove('open') })
$('queued').onclick = run(async () => (await opened()).go('予約'))
$('nap').onclick = () => nap(focus)
$('beside').onclick = beside
$('add').onclick = () => pick()

// Tells the core that a person is here, so it need not notify them.
let here = 0
for (const t of ['pointerdown', 'keydown']) addEventListener(t, () => {
  if (Date.now() - here < 20000) return
  here = Date.now()
  for (const p of panes.values()) if (p.ws?.readyState === 1) p.ws.send('here')
}, true)

// ---- the live state. A page nobody looks at holds no terminal and no connection.

let link, awake = true, wait, left = Date.now()
function connect() {
  clearTimeout(wait)
  link = new WebSocket(`${location.protocol === 'https:' ? 'wss' : 'ws'}://${location.host}/live`)
  link.onmessage = e => {
    S = JSON.parse(e.data)
    if (!ready) { ready = true; begin() }
    if (connect.lost) { connect.lost = false; say('') }
    const asked = +location.hash.slice(1)
    if (asked) { history.replaceState(null, '', '/'); if (by(asked)) return open(asked) }
    draw()
  }
  link.onclose = () => { if (awake) { connect.lost = true; say('接続し直しています…', 0); wait = setTimeout(connect, 1500) } }
}
document.onvisibilitychange = () => {
  clearTimeout(wait)
  if (document.hidden) { left = Date.now(); wait = setTimeout(() => { awake = false; link.close(); draw() }, 15000); return }
  // A phone keeps the page for hours; coming back to it then is opening it.
  if (phone.matches && Date.now() - left > 1800000) { ready = false; unfolded.clear() }
  recall()
  if (!awake) { awake = true; connect() } else if (link.readyState > 1) connect()
}
const fitPhone = () => { document.body.classList.toggle('phone', phone.matches); shape = null; draw() }
phone.onchange = fitPhone
fitPhone(); connect(); measure()
