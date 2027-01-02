// The panel on the right (the whole screen on a phone). Loaded when first opened.
export default function ({ $, el, icon, ib, kind, copy, api, run, KIND, project, state, focused, show, command, by, label, live, phone, acts }) {
  const box = $('panel'), body = el('div', { cls: 'body' }), tabs = el('nav')
  let tab, token = 0, reading
  body.addEventListener('scroll', () => reading?.follow(), { passive: true })
  const when = t => { const d = new Date(typeof t === 'number' ? t * 1000 : /^\d+$/.test(t) ? +t : t), now = new Date(); return isNaN(d) ? '' : d.toDateString() === now.toDateString() ? d.toLocaleTimeString('ja', { hour: '2-digit', minute: '2-digit' }) : d.toLocaleDateString('ja', { month: 'numeric', day: 'numeric' }) }
  const copier = (t, label = 'コピー') => ib('copy', label, run(e => copy(t, e.currentTarget)))

  // Just enough Markdown to read an answer: fences, headings, bold, code, links.
  function inline(line) {
    const out = [], re = /`([^`]+)`|\*\*([^*]+)\*\*|(https?:\/\/[^\s<>()「」、。]+)/g
    let at = 0
    for (const m of line.matchAll(re)) {
      out.push(line.slice(at, m.index)); at = m.index + m[0].length
      out.push(m[1] ? el('code', { textContent: m[1] }) : m[2] ? el('b', { textContent: m[2] }) : el('a', { textContent: m[3], href: m[3], target: '_blank', rel: 'noopener noreferrer' }))
    }
    return [...out, line.slice(at)]
  }
  function rich(t) {
    return t.split(/^(```[\s\S]*?^```.*$)/m).filter(p => p.trim()).map(p => {
      const f = p.match(/^```.*\n([\s\S]*?)\n?```/)
      if (f) return el('div', { cls: 'code' }, copier(f[1], 'コードをコピー'), el('pre', { textContent: f[1] }))
      const d = el('div', { cls: 'say' })
      p.replace(/^\n+|\n+$/g, '').split('\n').forEach((l, i) => {
        if (i) d.append('\n')
        const h = l.match(/^#{1,6} (.*)/)
        h ? d.append(el('b', { textContent: h[1] })) : d.append(...inline(l))
      })
      return d
    })
  }
  function items(list) {
    const out = []
    let tools
    for (const i of list) {
      if (i.who === 'tool') {
        if (!tools || tools.n === 50) { tools = el('details', {}, el('summary')); tools.n = 0; out.push(tools) }
        tools.append(el('div', { textContent: i.text })); tools.firstChild.textContent = `道具を${++tools.n}回使用`
        continue
      }
      tools = null
      out.push(el('article', { cls: i.who }, el('header', {}, el('small', { textContent: when(i.at) }), copier(i.text)), ...rich(i.text)))
    }
    return out
  }

  async function talk(kind, id, above = [], live = false) {
    const capacity = 500, step = 450, mine = ++token, list = el('div', { cls: 'talk' })
    body.replaceChildren(...above, list)
    // Only cursors accumulate when reading back. The last page's end is fixed
    // so a live conversation can grow without shifting the visited pages.
    const newer = []
    let current, nodes = [], loading = false, turn = 0, shown = 0
    const earlier = ib('up', '前を読む', run(() => move('older')), { cls: 'earlier' })
    const later = ib('down', '次を読む', run(() => move('newer')))
    const latest = ib('end', '最新へ', run(() => move('latest')))
    const footer = el('div', { cls: 'talk-nav' }, later, latest)
    const bottom = () => body.scrollHeight - body.scrollTop - body.clientHeight < 4 + (footer.isConnected ? footer.offsetHeight + 12 : 0)

    async function read(cursor = {}) {
      let { end, skip = 0 } = cursor
      for (;;) {
        const page = await api(`/talk?kind=${kind}&id=${id}${end ? `&before=${end}` : ''}`)
        if (mine !== token) return
        const stop = page.items.length - skip, start = Math.max(0, stop - step)
        const previous = page.before && page.before !== end ? { end: page.before } : null
        if (stop > start || !previous) return {
          cursor: { end: page.end, skip },
          older: start ? { end: page.end, skip: page.items.length - start } : previous,
          entries: page.items.slice(start, Math.max(0, stop)),
        }
        end = previous.end
        skip = 0
      }
    }

    function controls() {
      later.hidden = !newer.length
      if (!newer.length && turn === shown) footer.remove()
      else if (!footer.isConnected) list.append(footer)
    }

    async function move(direction) {
      if (loading || mine !== token) return
      loading = true
      const revision = turn
      try {
        const older = direction === 'older', adjacent = older || direction === 'newer'
        const result = await read(older ? current.older : direction === 'newer' ? newer.at(-1) : undefined)
        if (!result || mine !== token || direction === 'follow' && !bottom()) return
        const { entries, ...page } = result
        if (older) newer.push(current.cursor)
        else if (adjacent) newer.pop()
        else { newer.length = 0; shown = revision }

        const keep = []
        let room = capacity - entries.length
        for (const node of adjacent ? older ? nodes : nodes.slice().reverse() : []) {
          room -= node.n ?? 1
          if (room < 0) break
          if (older) keep.push(node)
          else keep.unshift(node)
        }
        const viewTop = body.getBoundingClientRect().top
        const anchor = keep.find(node => node.getBoundingClientRect().bottom > viewTop) ?? keep.at(-1)
        const anchorTop = anchor?.getBoundingClientRect().top
        nodes = items(entries)
        current = page
        const focused = document.activeElement
        list.replaceChildren(...page.older ? [earlier] : [], ...(older ? [...nodes, ...keep] : [...keep, ...nodes]))
        if (!list.children.length) list.append(el('p', { cls: 'none', textContent: 'まだ会話がありません' }))
        controls()
        if (list.contains(focused)) focused.focus({ preventScroll: true })
        if (anchor) body.scrollTop += anchor.getBoundingClientRect().top - anchorTop
        else body.scrollTop = direction === 'newer' ? 0 : body.scrollHeight
      } finally {
        loading = false
      }
      // Another turn may have come meanwhile.
      follow()
    }

    const refresh = run(() => move('follow'))
    const follow = () => { if (turn !== shown && !newer.length && bottom()) refresh() }
    reading = live ? { follow, changed() { turn++; follow(); controls() } } : null
    try { await move('latest') } catch (e) { if (mine === token) list.replaceChildren(el('p', { cls: 'none', textContent: e.message })) }
  }

  // The order of the tabs.
  const VIEWS = {
    会話() {
      const s = focused()
      if (!s?.conversation) return none(s ? 'まだ会話がありません' : 'セッションを選んでください')
      return talk(s.kind, s.conversation, [], true)
    },
  }
  // ---- Git, files and the note. For looking; the agents do the changing.

  const base = () => focused()?.cwd ?? here()?.root
  const colored = t => el('pre', { cls: 'diff' }, ...t.split('\n').map(l => el('div', { cls: /^(\+\+\+|---|diff |index )/.test(l) ? 'dim' : l[0] === '+' ? 'add' : l[0] === '-' ? 'del' : l.startsWith('@@') ? 'at' : '', textContent: l || ' ' })))
  const back = (to, name) => el('div', { cls: 'top' }, ib('back', '戻る', to), el('span', { cls: 'cut', textContent: name }))
  // Shows what `load` brings, unless something else was opened meanwhile.
  async function view(load, ...above) {
    const mine = ++token
    body.replaceChildren(...above, el('p', { cls: 'none', textContent: '読み込んでいます…' }))
    let got
    try { got = await load() } catch (e) { got = [el('p', { cls: 'none', textContent: e.message })] }
    if (mine === token) { body.replaceChildren(...above, ...got); body.scrollTop = 0 }
  }
  const HOW = { M: '変更', A: '追加', D: '削除', R: '改名', C: '複製', U: '競合', '?': '未追跡', T: '種類' }
  VIEWS.Git = () => {
    const p = here()
    if (!p) return none('Projectを選んでください')
    const url = '/git?project=' + p.id, cwd = base()
    const select = el('select', { ariaLabel: 'Worktree', title: 'Worktree' })
    const picker = el('div', { cls: 'top worktrees' }, icon('git'), select)
    const q = x => url + '&dir=' + encodeURIComponent(select.value) + x
    const entry = path => q('&read=' + encodeURIComponent(path))
    const home = () => view(async () => overview(await api(q(''))), picker)
    select.onchange = home
    function overview(g) {
      const row = (f, staged) => el('button', { cls: 'row', onclick: () => f.how === '??'
        ? f.name.endsWith('/') ? files(f.name.slice(0, -1), home, entry) : read(f.name, home, entry)
        : view(async () => [colored(await api(q('&file=' + encodeURIComponent(f.name) + '&staged=' + staged)))], back(home, f.name)) },
        el('span', { textContent: f.name }), el('small', { textContent: HOW[f.how[staged ? 0 : 1]] ?? '' }))
      const ready = g.files.filter(f => !' ?'.includes(f.how[0])), work = g.files.filter(f => f.how[1] !== ' ')
      return [el('b', { textContent: g.branch }), ...ready.length ? [el('h3', { textContent: `コミット予定（${ready.length}）` }), ...ready.map(f => row(f, true))] : [],
        ...work.length ? [el('h3', { textContent: `変更（${work.length}）` }), ...work.map(f => row(f, false))] : [], !g.files.length && el('p', { cls: 'dim', textContent: '変更はありません' }),
        el('h3', { textContent: '最近のコミット' }), ...g.commits.map(([h, s, t, refs]) => el('button', { cls: 'row', onclick: () => view(async () => [colored(await api(q(`&commit=${h}`)))], back(home, s)) }, el('span', { textContent: s }), el('small', { textContent: `${refs ? refs.split(', ')[0] + ' ' : ''}${when(+t)}` })))].filter(Boolean)
    }
    return view(async () => {
      const trees = await api(url)
      const norm = path => path.replace(/\\/g, '/').replace(/\/+$/, '').toLowerCase()
      const current = norm(cwd ?? '')
      const common = trees.filter(t => t.available && (current === norm(t.path) || current.startsWith(norm(t.path) + '/')))
        .sort((a, b) => b.path.length - a.path.length)[0]
      select.append(...trees.map(t => el('option', {
        value: t.path, disabled: !t.available,
        textContent: t.path.split(/[\\/]/).filter(Boolean).pop() + (t.branch ? ' · ' + t.branch : '') + (t.available ? '' : '（利用不可）'),
      })))
      const first = common ?? trees.find(t => t.available)
      if (!first) return [picker, el('p', { cls: 'none', textContent: '利用できるWorktreeがありません' })]
      select.value = first.path
      try { return [picker, ...overview(await api(q('')))] }
      catch (e) { return [picker, el('p', { cls: 'none', textContent: e.message })] }
    })
  }
  const fileUrl = path => '/file?path=' + encodeURIComponent(path)
  function read(path, to, url = fileUrl) {
    const name = path.split(/[\\/]/).pop()
    if (/\.(png|jpe?g|gif|webp)$/i.test(name)) return view(async () => [el('img', { src: '/api' + url(path), alt: name })], back(to, name))
    return view(async () => {
      const f = await api(url(path))
      return [copier(f.text), ...name.endsWith('.md') ? rich(f.text) : [el('pre', { cls: 'file', textContent: f.text })]]
    }, back(to, name))
  }
  function files(path, to, url = fileUrl) {
    return view(async () => {
      const d = await api(url(path)), sep = /[\\/]$/.test(path) ? '' : '\\'
      const up = () => files(path, to, url)
      return [el('div', { cls: 'items' }, ...d.names.map(n => el('button', { cls: 'row', onclick: () => { const p = path + sep + n; n.endsWith('\\') ? files(p.slice(0, -1), up, url) : read(p, up, url) } }, el('span', { textContent: n }))))]
    }, ...to ? [back(to, path.split(/[\\/]/).filter(Boolean).pop())] : [])
  }
  VIEWS.ファイル = () => base() ? files(base()) : none('Projectを選んでください')
  VIEWS.メモ = () => {
    const p = here()
    if (!p) return none('Projectを選んでください')
    return view(async () => {
      let was = await api(`/note/${p.id}`), wait, saving = Promise.resolve()
      const t = el('textarea', { cls: 'note', value: was, ariaLabel: `${p.name} のメモ`, placeholder: `${p.name} のメモ。自動で保存されます。` }), s = el('small', { cls: 'dim' })
      const put = () => { clearTimeout(wait); saving = saving.then(async () => {
        const now = t.value
        if (now === was) return
        try { await api(`/note/${p.id}`, { text: now, was }); was = now; s.textContent = '保存しました' } catch (e) { s.textContent = e.message }
      }) }
      t.oninput = () => { s.textContent = '…'; clearTimeout(wait); wait = setTimeout(put, 600) }
      t.onblur = put
      return [t, s]
    })
  }

  // ---- what is left, and what it would have cost

  const stamp = t => new Date(t * 1000).toLocaleString('ja', { month: 'numeric', day: 'numeric', weekday: 'short', hour: '2-digit', minute: '2-digit' })
  const until = t => { const m = Math.ceil((t * 1000 - Date.now()) / 60000); return m < 60 ? `あと${m}分` : m < 2880 ? `あと${Math.floor(m / 60)}時間${m % 60}分` : `あと${Math.floor(m / 1440)}日` }
  function meters() {
    const q = live().quota
    return ['claude', 'codex', 'agy'].flatMap(k => q[k] ? [el('h3', { textContent: KIND[k] }), ...q[k].windows.map(w => {
      // Once its time has passed the old number says nothing any more.
      const over = w.reset && w.reset * 1000 < Date.now(), left = Math.round(over ? 100 : w.left)
      const fill = el('b', { cls: left < 20 ? 'low' : '' }); fill.style.width = `${left}%`
      return el('div', { cls: 'meter' }, el('span', { textContent: w.name }), el('span', { textContent: `残り ${left}%` }), el('i', {}, fill),
        el('small', { textContent: over ? '解除済み' : w.reset ? `${stamp(w.reset)} に解除（${until(w.reset)}）` : 'まだ使っていません' }))
    }), el('small', { cls: 'dim', textContent: `${stamp(q[k].at)} 時点` })] : [])
  }
  const money = v => v < .01 ? '$0.01未満' : `$${v < 100 ? v.toFixed(2) : Math.round(v)}`, count = n => n < 1e6 ? `${Math.round(n / 1e3)}千` : `${(n / 1e6).toFixed(1)}百万`
  let days = 7
  async function cost(box) {
    const mine = cost.n = (cost.n ?? 0) + 1
    box.replaceChildren(el('p', { cls: 'none', textContent: '集計しています…' }))
    const rows = await api(`/spend?days=${days}`)
    if (mine !== cost.n || !box.isConnected) return
    const group = key => { const m = new Map(); for (const r of rows) { const k = key(r), g = m.get(k) ?? { usd: 0, tokens: 0 }; g.usd += r.usd ?? 0; g.tokens += r.tokens; g.unknown ||= r.usd == null; m.set(k, g) } return [...m].sort((a, b) => b[1].usd - a[1].usd) }
    const table = (title, list) => [el('h3', { textContent: title }), el('table', {}, ...list.map(([k, g]) => el('tr', {}, el('td', { textContent: k }), el('td', { textContent: g.unknown && !g.usd ? '単価不明' : money(g.usd) + (g.unknown ? '＋' : '') }), el('td', { cls: 'dim', textContent: count(g.tokens) }))))]
    const all = group(() => '合計')[0]?.[1]
    box.replaceChildren(...all ? [
      el('p', { textContent: `API料金に換算すると約 ${money(all.usd)}`, title: '公開単価からの概算。定額契約なので請求額ではありません。右端はトークン数' }),
      ...table('Project', group(r => project(r.project)?.name ?? (r.cwd ? 'その他のフォルダ' : 'フォルダ不明'))), ...table('AIとモデル', group(r => `${KIND[r.kind]} ${r.model}`)),
      ...table('使用量の多い会話', group(r => r.id).slice(0, 10).map(([id, g]) => { const r = rows.find(r => r.id === id); return [r.title || project(r.project)?.name || '（題名なし）', g] }))] : [el('p', { cls: 'none', textContent: 'この期間の記録がありません' })])
  }
  VIEWS.使用量 = async () => {
    const mine = ++token
    const r = await api('/memory'), mb = n => n < 1024 ? `${n} MB` : `${(n / 1024).toFixed(1)} GB`
    if (mine !== token) return
    const used = [...Object.entries(r.sessions).map(([id, n]) => [by(+id) ? `${project(by(+id).project)?.name ?? ''} · ${label(by(+id))}` : '', n]), ['Codexの共有サーバー', r.codex], ['PCの窓（WebView2）', r.window], ['utatane本体', r.core]].filter(x => x[1])
    const ram = el('div', {}, el('h3', { textContent: `メモリ確保量（空き ${mb(r.free)}）` }), el('table', {}, ...used.sort((a, b) => b[1] - a[1]).map(([t, n]) => el('tr', {}, el('td', { textContent: t }), el('td', { textContent: mb(n) })))))
    const m = el('div'), c = el('div'), pick = el('select', { ariaLabel: '期間', onchange: () => { days = +pick.value; run(cost)(c) } }, ...[[1, '24時間'], [7, '7日'], [30, '30日']].map(([v, t]) => el('option', { value: v, textContent: t, selected: v === days })))
    const ask = run(async e => { const b = e.currentTarget; b.disabled = true; try { await api('/quota', {}) } finally { setTimeout(() => { b.disabled = false }, 8000) } })
    body.replaceChildren(ram, el('div', { cls: 'top' }, el('b', { cls: 'cut', textContent: '残り' }), ib('redo', '残りを更新', ask)), m, el('div', { cls: 'top' }, el('b', { textContent: '使用量の概算' }), pick), c)
    body.scrollTop = 0
    meters.box = m; m.replaceChildren(...meters())
    await cost(c)
  }

  // ---- messages to send later

  const repeatLabel = { daily: '毎日', weekdays: '平日', weekly: '毎週' }
  function goes(q) {
    if (q.repeat) {
      const next = (q.repeat.local_at || '').replace('T', ' ')
      return `${repeatLabel[q.repeat.rule]} · ${q.failed ?? `次は ${next || stamp(q.at)}（PC の時刻）`}`
    }
    const s = by(q.session)
    if (q.sending) return '渡しました。読まれるのを待っています'
    if (q.ci) return `PR #${q.ci} の検査の終わり待ち`
    const when = q.at ? `${stamp(q.at)} に送信` : q.now ? 'すぐ送信' : '手が空き次第送信'
    const withReason = reason => q.at ? `${when} · ${reason}` : reason
    if (s && live().quota[s.kind]?.windows.some(w => (!w.name.includes(' ') || w.name.startsWith('Gemini')) && w.left < 0.5 && w.reset * 1000 > Date.now())) return withReason('使用制限の解除待ち')
    if (s?.state !== 'live') return when
    if (s.ask || s.doing === 'waiting') return withReason('回答待ち')
    if (s.draft) return withReason('書きかけの入力待ち')
    if (s.doing === 'working') {
      return withReason(q.now && (s.kind !== 'agy' || s.hosted) && !/^[/!]/.test(q.text) ? '作業の区切りで送信' : '作業の終了待ち')
    }
    if (s.kind === 'agy' && s.background) return withReason('裏の作業の終了待ち')
    return when
  }
  function jobs() {
    const { queue, shares, wishes, gone } = live()
    const to = q => by(q.session) ? `${project(by(q.session).project)?.name ?? ''} · ${label(by(q.session))}` : ''
    return [...wishes.length ? [el('h3', { textContent: `開始待ち ${wishes.length}件` })] : [], ...wishes.map((w, i) => el('div', { cls: 'job' }, el('small', { cls: 'dim', textContent: `${i + 1}番目 · ${project(w.project)?.name ?? ''} · ${KIND[w.kind]}${w.starting ? ' · 始めています' : ''}（${by(w.by) ? label(by(w.by)) : `#${w.by}`} から）` }),
      el('span', {}, !w.starting && ib('x', '開始を取り消す', run(() => command({ do: 'dismiss', n: w.n })))), el('p', { textContent: w.task }))),
    ...wishes.length && queue.length ? [el('h3', { textContent: '送る文' })] : [], ...queue.map(q => el('div', { cls: 'job' }, el('small', { cls: q.failed ? 'bad' : 'dim', textContent: `${to(q)} ${q.repeat ? goes(q) : q.failed ?? goes(q)}${q.by ? `（${q.by}）` : ''}` }),
      el('span', {}, ...q.sending ? [] : [q.failed ? ib('redo', 'もう一度', run(() => command({ do: 'retry', n: q.n }))) : !q.now && !q.ci && !q.repeat && ib('now', 'すぐ送る', run(() => command({ do: 'hurry', n: q.n }))), !q.ci && ib('name', '取り消して編集', run(() => edit(q))), ib('x', '取り消す', run(() => command({ do: 'cancel', n: q.n })))]), el('p', { textContent: q.text }))),
    ...gone.length ? [el('h3', { textContent: '取り消した予約' })] : [], ...gone.toReversed().map(g => el('div', { cls: 'job' }, el('small', { cls: 'dim', textContent: `${to(g)}${g.at ? ` ${stamp(g.at)}` : ''}${g.by ? `（${g.by}）` : ''}${g.who ? ` ${g.who} が取り消しました` : ''}` }),
      el('span', {}, ib('restore', '元に戻す', run(() => command({ do: 'restore', n: g.n }))), g.who && ib('check', '確認した', run(() => command({ do: 'forget', n: g.n })))), el('p', { textContent: g.text }))),
    ...shares.length ? [el('h3', { textContent: '自分の端末に公開中の画面' })] : [], ...shares.map(s => el('div', { cls: 'job' }, el('a', { textContent: `localhost:${s.port}`, href: s.url, target: '_blank', rel: 'noopener noreferrer' }), ib('x', '公開を止める', run(() => command({ do: 'unshare', at: s.at })))))]
  }
  // Back into the box it was written in, below what may be there already.
  async function edit(q) {
    await command({ do: 'unqueue', n: q.n })
    const d = later(q.session), t = q.at && new Date(q.at * 1000 - new Date().getTimezoneOffset() * 60000)
    keepLater(q.session, { text: d.text ? `${d.text}\n${q.text}` : q.text, when: q.repeat || q.at * 1000 > Date.now() ? 'at' : q.now ? 'soon' : 'now', at: q.repeat?.local_at || (t ? t.toISOString().slice(0, 16) : ''), repeat: q.repeat?.rule })
    show(q.session); go('予約'); body.querySelector('textarea')?.focus()
  }
  const later = id => JSON.parse(localStorage[`later${id}`] ?? '{}'), keepLater = (id, d) => { d.text ? localStorage[`later${id}`] = JSON.stringify(d) : delete localStorage[`later${id}`] }
  VIEWS.予約 = () => {
    token++
    const s = focused(), list = el('div'), t = el('textarea', { rows: 3, placeholder: '送る内容', ariaLabel: '送る内容' }), at = el('input', { type: 'datetime-local', ariaLabel: '時刻', hidden: true })
    const w = el('select', { ariaLabel: '送る時' }, ...[['now', '手が空いたら'], ['soon', 'すぐ（作業は止めない）'], ['limit', '使用制限が解けたら'], ['at', '時刻を指定']].map(([v, x]) => el('option', { value: v, textContent: x })))
    const repeat = el('select', { ariaLabel: '繰り返し' }, ...[['', '1 回'], ...Object.entries(repeatLabel)].map(([value, textContent]) => el('option', { value, textContent })))
    const pc = el('small', { cls: 'dim', textContent: '繰り返しの時刻は PC の現地時刻です' })
    const recurring = () => w.value === 'at' && repeat.value
    const showTime = () => { at.hidden = repeat.hidden = w.value !== 'at'; pc.hidden = !recurring() }
    w.onchange = repeat.onchange = showTime
    const d = s ? later(s.id) : {}, keep = () => keepLater(s.id, { text: t.value, when: w.value, at: at.value, repeat: repeat.value })
    if (d.text) { t.value = d.text; w.value = d.when; at.value = d.at; repeat.value = d.repeat ?? '' }
    showTime()
    body.replaceChildren(...s && s.kind !== 'shell' ? [el('form', { oninput: keep, cls: 'later', onsubmit: run(async e => {
      e.preventDefault()
      await command({ do: 'queue', id: s.id, text: t.value, now: w.value === 'soon', after_limit: w.value === 'limit', at: w.value === 'at' && !recurring() ? Math.floor(new Date(at.value) / 1000) : null, ...(recurring() ? { repeat: repeat.value, repeat_at: at.value } : {}) })
      t.value = ''; keep()
    }) }, el('small', { textContent: `${label(s)} に送る` }), t, w, at, repeat, pc, el('button', { cls: 'go', textContent: '予約する' }))] : [el('p', { cls: 'none', textContent: 'AIのセッションを選ぶと、送る内容を予約できます' })], list)
    jobs.box = list; list.replaceChildren(...jobs())
  }

  // What can be done to the session in view. A phone goes back to it, to see that done.
  VIEWS.操作 = () => {
    const s = focused()
    if (!s) return none('セッションを選んでください')
    token++
    // The second of a double click would fall on the session that comes next.
    body.replaceChildren(el('p', { cls: 'dim', textContent: `${project(s.project)?.name ?? ''} · ${label(s)}` }), el('div', { cls: 'acts items' }, ...acts(s, e => e.detail < 2 && void (phone.matches && close()))))
  }

  const none = m => { token++; body.replaceChildren(el('p', { cls: 'none', textContent: m })) }
  const here = () => project(focused()?.project) ?? null

  const PICTURE = { 会話: 'talk', Git: 'git', ファイル: 'file', メモ: 'note', 予約: 'clock', 使用量: 'use', 操作: 'more' }
  function go(t, as = VIEWS[t]) {
    reading = null
    tab = t
    // Gone to for one thing, and not where to begin the next time.
    if (t !== '操作') localStorage.tab = t
    box.hidden = false
    tabs.replaceChildren(el('div', {}, ...Object.keys(VIEWS).filter(t => t !== '使用量' || t === tab).map(t => { const b = el('button', { title: t, ariaLabel: t, onclick: () => go(t) }, icon(PICTURE[t]), t === tab && t); b.setAttribute('aria-pressed', t === tab); return b })), ib('x', '閉じる', close))
    return run(as)()
  }
  const close = () => { reading = null; token++; box.hidden = true; body.replaceChildren() }
  box.replaceChildren(tabs, body)
  let seen, turn
  const changed = {}
  return {
    toggle: () => box.hidden ? go(VIEWS[localStorage.tab] ? localStorage.tab : '会話') : close(),
    go, close,
    // A conversation that is not open. Nothing starts for it.
    read: h => go('会話', () => talk(h.kind, h.id, [el('div', { cls: 'top' }, kind(h.kind), el('span', { cls: 'cut', textContent: h.title }))])),
    // The conversation follows the session in view and its turns.
    changed() {
      const { queue, shares, quota, wishes, gone } = live(), data = JSON.stringify([queue, shares, quota, wishes, gone, queue.map(goes)])
      if (!box.hidden && data !== changed.data) {
        changed.data = data
        if (tab === '使用量') meters.box?.replaceChildren(...meters())
        if (tab === '予約') jobs.box?.replaceChildren(...jobs())
      }
      const s = focused(), what = s && JSON.stringify([s.id, s.project, label(s), s.state, s.conversation])
      if (!box.hidden && tab === '操作' && what !== changed.what) VIEWS.操作()
      changed.what = what
      const now = `${s?.id} ${s?.conversation}`, nextTurn = `${s && state(s)} ${s?.answered}`
      if (now === seen && nextTurn === turn) return
      if (!box.hidden) {
        if (tab === '会話' && now === seen) reading?.changed()
        else if (tab === '会話' || ['予約', 'Git', 'ファイル'].includes(tab) && changed.id !== s?.id || tab === 'メモ' && changed.project !== s?.project) go(tab)
      }
      seen = now; turn = nextTurn
      changed.id = s?.id; changed.project = s?.project
    },
  }
}
