// Takes the pictures in the README. Everything in them is made up: the home folder,
// the conversations, and the agents: shells that print a few lines. No CLI is started for
// them, and the page is told that they are Claude, with a conversation each, and how much
// is left of each limit.
//   NODE_PATH=<node_modules with playwright-core> node bench/shots.cjs [folder for pictures]
// UTATANE_EXE names another build.
const { chromium } = require('./playwright.cjs'), { spawn } = require('child_process'), fs = require('fs'), os = require('os'), path = require('path')
const out = process.argv[2] ?? path.join(__dirname, '../docs/images'), exe = process.env.UTATANE_EXE ?? path.join(__dirname, '../target/release/utatane.exe')
const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'utatane-shots-')), home = path.join(tmp, 'home')
fs.mkdirSync(out, { recursive: true })
const uid = n => `00000000-0000-4000-8000-0000000000${String(n).padStart(2, '0')}`, enc = p => p.replace(/[^a-zA-Z0-9]/g, '-')
const root = Object.fromEntries(['tabi-note', 'recipe-api', 'my-blog'].map(n => { const d = path.join(tmp, n); fs.mkdirSync(d); return [n, d] }))
const at = min => new Date(Date.now() - min * 60000).toISOString()
const put = (f, lines) => { f = path.join(home, f); fs.mkdirSync(path.dirname(f), { recursive: true }); fs.writeFileSync(f, lines.map(l => JSON.stringify(l)).join('\n') + '\n') }

// Each: number, CLI, Project, minutes ago, title, question, answer.
const talks = [
  [1, 'claude', 'tabi-note', 1, '地図の表示を速くする', '地図を開くと固まる。原因を調べて直して', '見えている範囲のピンだけを描くようにします。'],
  [2, 'claude', 'recipe-api', 2, '検索のテスト', '検索の処理にテストを足して', 'テストを 6 件足しました。実行して確かめます。'],
  [3, 'claude', 'my-blog', 42, 'ダークモードに対応', 'ダークモードに対応して', '対応しました。\n\n・OS の設定に合わせて切り替えます\n・画像の枠が暗い背景でも見えます\n・印刷は明るい配色のままです\n\n次は、コードの配色も合わせますか？'],
  [4, 'codex', 'recipe-api', 95, '画像の保存先を整理', '画像の保存先を整理して', '保存先を 1 か所にまとめました。'],
  [5, 'agy', 'tabi-note', 180, '旅程の PDF 出力', '旅程を PDF で出せるようにして', 'PDF で出せるようにしました。'],
  [6, 'claude', 'my-blog', 2900, 'RSS の文字化け', 'RSS の文字化けを直して', '直しました。'],
  [7, 'claude', 'my-blog', 4400, '写真の並び順', '写真を撮った順に並べて', '並べ替えました。'],
]
for (const [n, kind, p, min, title, ask, said] of talks.slice(2)) {
  const cwd = root[p], id = uid(n)
  if (kind === 'claude') put(`.claude/projects/${enc(cwd)}/${id}.jsonl`, [{ type: 'user', cwd, timestamp: at(min + 3), message: { content: ask } }, { type: 'assistant', cwd, timestamp: at(min), message: { content: [{ type: 'text', text: said }] } }, { type: 'ai-title', aiTitle: title }])
  if (kind === 'codex') put(`.codex/sessions/2026/12/02/rollout-2026-12-02T00-00-00-${id}.jsonl`, [{ type: 'session_meta', payload: { id, cwd, source: 'cli' } }, ...[['user', ask, min + 3], ['assistant', said, min]].map(([role, text, m]) => ({ timestamp: at(m), type: 'response_item', payload: { type: 'message', role, content: [{ text }] } }))])
  if (kind === 'agy') put(`.gemini/antigravity-cli/brain/${id}/.system_generated/logs/transcript_full.jsonl`, [{ type: 'USER_INPUT', created_at: at(min + 3), content: `<USER_REQUEST>${ask}</USER_REQUEST>` }, { type: 'PLANNER_RESPONSE', created_at: at(min), content: said }])
}
put('.gemini/antigravity-cli/history.jsonl', [{ display: 'x', workspace: root['tabi-note'], conversationId: uid(5) }])

// What the stand-in for Claude prints, and what it reports as Claude's hooks would.
const paint = n => s => `\x1b[${n}m${s}\x1b[0m`, [b, dim, green, red, amber] = [1, 90, 32, 31, 33].map(paint), begun = { hook_event_name: 'UserPromptSubmit' }
const screens = {
  [uid(1)]: [[b('> 地図を開くと固まる。原因を調べて直して'), '', '● 再現できました。ピン 1,240 本を、', '  地図を動かすたびに描き直しています。', '', `● ${b('編集')} src/map/pins.ts`, red('  - pins.forEach(draw)'), green('  + pins.filter(inView).forEach(draw)'), '', '● 見えている範囲のピンだけを描くように', '  しました。動きを測ります。', '', `● ${b('実行')} npm run bench -- map`, dim('  変更前  412 ms'), dim('  変更後   18 ms'), '', amber('● ほかの画面への影響を確認中…')], [begun]],
  [uid(2)]: [[b('> 検索の処理にテストを足して'), '', '● テストを 6 件足しました。', dim('  tests/search.test.ts'), '', '● 実行して確かめます。', '', `● ${b('実行')} npm test`, dim('  確認を待っています')], [begun, { hook_event_name: 'PermissionRequest', tool_name: 'Bash', tool_input: { command: 'npm test' } }]],
}
const agent = path.join(tmp, 'agent.cjs')
fs.writeFileSync(agent, `const all = ${JSON.stringify(screens)}, [lines, events] = all[process.argv.find(a => all[a])] ?? [[], []]
process.stdout.write('\\x1b[2J\\x1b[H\\x1b[?25l' + lines.map(l => ' ' + l).join('\\r\\n'))
;(async () => { for (const e of events) await fetch(process.env.UTATANE_URL + '/event', { method: 'POST', headers: { 'content-type': 'application/json', 'x-utatane-session': process.env.UTATANE_SESSION, authorization: 'Bearer ' + process.env.UTATANE_KEY }, body: JSON.stringify(e) }) })()
setInterval(() => {}, 1000)`)

const env = { ...process.env, USERPROFILE: home }; delete env.CODEX_HOME; delete env.UTATANE_MCP_TOKEN
// Runs in the page, on what the core tells it.
const made = () => {
  const Real = WebSocket, now = Date.now() / 1000, w = (name, left, reset) => ({ name, left, reset: now + reset })
  const quota = { claude: { at: now, windows: [w('5時間', 62, 7900), w('週', 71, 324000)] }, codex: { at: now, windows: [w('5時間', 88, 12000), w('週', 54, 270000)] }, agy: { at: now, windows: [w('Gemini 5時間', 97, 9000), w('Gemini 週', 80, 400000)] } }
  const fix = t => { const m = JSON.parse(t); for (const s of m.sessions) if (s.kind === 'shell') Object.assign(s, { kind: 'claude', conversation: `made-up-${s.id}` }); return JSON.stringify({ ...m, quota }) }
  window.WebSocket = class extends Real { set onmessage(f) { super.onmessage = this.url.endsWith('/live') ? e => f({ data: fix(e.data) }) : f } }
}
;(async () => {
  const core = spawn(exe, ['--tray', '0', '--port', '18815', '--idle-s', '0', '--low-mb', '0', '--data', path.join(tmp, 'data')], { env })
  core.stderr.on('data', b => console.log('core:', String(b).trim()))
  let browser
  try {
    const link = await new Promise((r, no) => { core.stdout.once('data', b => r(String(b).trim())); core.once('exit', c => no(Error(`the core ended: ${c}`))) })
    browser = await chromium.launch({ channel: 'msedge' })
    const ctx = await browser.newContext({ viewport: { width: 1040, height: 570 }, deviceScaleFactor: 2 })
    await ctx.addInitScript(made)
    const g = await ctx.newPage()
    const api = (p, body) => g.evaluate(async ([p, b]) => { const r = await fetch('/api' + p, b && { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify(b) }), t = await r.text(); if (!r.ok) throw Error(p + ' ' + t); return t && JSON.parse(t) }, [p, body])
    await g.goto(link); await g.waitForSelector('#panes .go')
    for (const r of Object.values(root)) await api('/do', { do: 'add_project', root: r })
    await api('/do', { do: 'import', closed: [], quota: {}, sessions: talks.slice(2, 5).map(([n, kind, p, min, title]) => ({ kind, id: uid(n), cwd: root[p], title, at: Math.floor(Date.now() / 1000) - min * 60, named: true })) })
    const begin = async ([n, , p, , title]) => {
      const { id } = await api('/s', { kind: 'shell', cwd: root[p] }); await api('/do', { do: 'rename_session', id, name: title })
      await g.waitForTimeout(3000)
      await g.evaluate(([id, t]) => new Promise(r => { const ws = new WebSocket(`ws://${location.host}/ws/${id}`); ws.onopen = () => { const say = t => ws.send(new TextEncoder().encode(t)); say('\x03'); setTimeout(() => say(t), 500); setTimeout(() => say('\r'), 1500); setTimeout(() => { ws.close(); r() }, 4000) } }), [id, `node "${agent}" ${uid(n)}
`])
      return id
    }
    const dark = (await api('/s')).find(s => s.title === talks[2][4]).id
    // One at work beside one that sleeps.
    const map = await begin(talks[0])
    await g.evaluate(([a, b]) => { localStorage.layout = JSON.stringify({ d: 'h', r: .55, a, b }); localStorage.focus = a }, [map, dark])
    await g.reload(); await g.waitForSelector('.pane .say')
    await g.waitForFunction(() => document.querySelector('.xterm-rows')?.textContent.includes('確認中'), null, { timeout: 15000 })
    for (const n of ['tabi-note', 'my-blog']) await g.click(`.project [aria-expanded=false]:has-text("${n}")`)
    await g.waitForSelector('.was')
    await g.waitForTimeout(6000); await g.mouse.move(700, 590); await g.screenshot({ path: path.join(out, 'pc.png') })
    // The same two, one above the other and without the list, for a page read on a phone.
    await g.setViewportSize({ width: 800, height: 764 })
    await g.evaluate(([a, b]) => { localStorage.layout = JSON.stringify({ d: 'v', r: .46, a, b }); localStorage.focus = a }, [map, dark])
    await g.reload(); await g.waitForSelector('.pane .say'); await g.waitForFunction(() => document.querySelector('.xterm-rows')?.textContent.includes('確認中'), null, { timeout: 15000 })
    await g.addStyleTag({ content: '#side{width:420px!important}' }); await g.waitForTimeout(3000); await g.mouse.move(790, 758); await g.locator('#panes').screenshot({ path: path.join(out, 'pc-small.png') })
    await g.setViewportSize({ width: 1040, height: 570 })

    const test = await begin(talks[1]); await g.waitForSelector('#ask button', { timeout: 15000 })
    const small = await browser.newContext({ viewport: { width: 390, height: 560 }, deviceScaleFactor: 2, hasTouch: true, isMobile: true, storageState: await ctx.storageState() })
    await small.addInitScript(made)
    const p = await small.newPage()
    await p.goto(new URL(link).origin + '/#' + test); await p.waitForSelector('#ask button')
    await p.waitForFunction(() => document.querySelector('.xterm-rows')?.textContent.includes('npm test'), null, { timeout: 15000 })
    await p.waitForTimeout(1500); await p.screenshot({ path: path.join(out, 'phone-ask.png') })
  } finally { await browser?.close(); core.kill() }
  process.exit(0)
})().catch(e => { console.log(e); process.exit(1) })
