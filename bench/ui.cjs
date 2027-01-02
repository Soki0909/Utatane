// Drives the page in Edge, wide and phone-sized. Shells only, and a made-up home
// folder with made-up conversations, so it costs nothing and reads nothing private.
//   NODE_PATH=<node_modules with playwright-core> node bench/ui.cjs <folder for pictures>
const { chromium } = require('./playwright.cjs'), { spawn } = require('child_process'), fs = require('fs'), os = require('os'), path = require('path')
const out = process.argv[2] ?? os.tmpdir(), tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'utatane-ui-')), exe = path.join(__dirname, '../target/release/utatane.exe')
let bad = 0, onFailure = () => {}
const check = (what, ok, more = '') => {
  console.log(ok ? 'PASS' : 'FAIL', what, more)
  if (!ok) { bad++; onFailure(what) }
}
const roots = ['alpha', 'beta'].map(n => { const d = path.join(tmp, n); fs.mkdirSync(d); return d })
const home = path.join(tmp, 'home'), put = (f, lines) => { f = path.join(home, f); fs.mkdirSync(path.dirname(f), { recursive: true }); fs.writeFileSync(f, lines.map(l => JSON.stringify(l)).join('\n') + '\n') }
const uid = n => `00000000-0000-4000-8000-00000000000${n}`, enc = p => p.replace(/[^a-zA-Z0-9]/g, '-')
// Told in days before today, for what is over a month old is folded away.
const ago = d => new Date(Date.now() - d * 86400000)
const said = (type, content, cwd = roots[0]) => ({ type, cwd, timestamp: ago(5).toISOString(), message: { content } })
put(`.claude/projects/${enc(roots[0])}/${uid(1)}.jsonl`, [said('user', '最初の質問'), ...Array.from({ length: 3000 }, (_, i) => said('assistant', [{ type: 'text', text: `途中 ${i} ` + 'あ'.repeat(40) }])),
  said('assistant', [{ type: 'tool_use', name: 'Bash', input: { command: 'ls' } }, { type: 'text', text: '## 見出し\n**太字**と`code`、https://example.com です。\n```python\nprint("MARMALADE")\n```\n<img src=x onerror=alert(1)>' }]), { type: 'ai-title', aiTitle: 'ママレードの話' }])
put(`.claude/projects/${enc(roots[0])}-other/${uid(2)}.jsonl`, [said('user', '別のフォルダの秘密', roots[0] + '-other')])
put(`.codex/sessions/2026/12/02/rollout-2026-12-02T00-00-00-${uid(3)}.jsonl`, [{ type: 'session_meta', payload: { id: uid(3), cwd: roots[0], source: 'cli' } }, { type: 'response_item', payload: { type: 'message', role: 'user', content: [{ text: 'コーデックスへの依頼' }] } }])
put(`.claude/projects/${enc(roots[0])}/${uid(4)}.jsonl`, ['a', 'a', 'b'].map((id, i) => ({ type: 'assistant', cwd: roots[0], timestamp: new Date().toISOString(), message: { id, model: id === 'a' ? 'claude-opus-5-6' : 'claude-unheard-1', content: [], usage: { input_tokens: 1e6, output_tokens: i ? 1e6 : 1 } } })))
put('.codex/session_index.jsonl', [{ id: uid(3), thread_name: 'コーデックスの題名' }])
// Said outside Utatane: to agy, in a folder that has gone, and one that is open elsewhere now.
put(`.gemini/antigravity-cli/brain/${uid(5)}/.system_generated/logs/transcript_full.jsonl`, [{ type: 'USER_INPUT', content: '<USER_REQUEST>アンチグラビティへの依頼</USER_REQUEST>' }, { type: 'PLANNER_RESPONSE', created_at: ago(34).toISOString(), content: 'はい' }])
put('.gemini/antigravity-cli/history.jsonl', [{ display: 'x', workspace: roots[0] }, { display: 'x', workspace: roots[0], conversationId: uid(5) }])
put(`.claude/projects/${enc(roots[1])}-gone/${uid(6)}.jsonl`, [said('user', '消えたフォルダの話', roots[1] + '\\gone'), said('assistant', [{ type: 'text', text: 'ここにいた' }], roots[1] + '\\gone')])
put(`.claude/projects/${enc(roots[1])}/${uid(7)}.jsonl`, [said('user', '別の画面の話', roots[1])])
put('.claude/sessions/1.json', [{ pid: process.pid, sessionId: uid(7) }])
// The desktop apps: Codex lists its threads in a database, with an old one compressed,
// and Antigravity's app keeps its own folder.
const { DatabaseSync } = require('node:sqlite'), db = (f, sql, table, rows) => { f = path.join(home, f); fs.mkdirSync(path.dirname(f), { recursive: true }); const d = new DatabaseSync(f); d.exec(sql); for (const r of rows) d.prepare(`insert into ${table} values (${r.map(() => '?')})`).run(...r); d.close() }
put(`.codex/sessions/2026/06/02/rollout-2026-06-02T00-00-00-${uid(8)}.jsonl.zst`, ['compressed'])
put(`.codex/archived_sessions/rollout-2026-12-02T00-00-00-${uid(0).replace('4000', '4001')}.jsonl`, [{ type: 'session_meta', payload: { id: uid(0).replace('4000', '4001'), cwd: roots[1], source: 'cli' } }])
db('.codex/state_5.sqlite', 'create table threads(id, cwd, name, title, preview, updated_at integer, source)', 'threads', [
  [uid(3), '\\\\?\\' + roots[0], null, '最初の一言', '', Math.floor(ago(6) / 1000), 'cli'], [uid(0).replace('4000', '4001'), roots[1], 'Codexでしまった話', 'x', '', Math.floor(ago(7) / 1000), 'cli'], [uid(8), roots[1], 'アプリでの話', 'x', '', 1780000000, 'vscode'], [uid(0), roots[1], null, '見張り役', '', 1780000000, '{"subagent":"guardian"}']])
db('.codex/thread_history_1.sqlite', 'create table thread_items(thread_id, rollout_ordinal integer, created_at_ms integer, item_type, item_json)', 'thread_items', [
  ...Array.from({ length: 250 }, (_, i) => [uid(8), i, 1780000000000, 'agentMessage', { type: 'agentMessage', text: `古い返事 ${i}` }]), [uid(8), 250, 1780000000000, 'commandExecution', { type: 'commandExecution', command: 'ls' }], [uid(8), 251, 1780000000000, 'userMessage', { type: 'userMessage', content: [{ type: 'text', text: 'TANGERINE の件' }] }]].map(r => [...r.slice(0, 4), JSON.stringify(r[4])]))
const app = '00000000-0000-4000-8000-0000000000a', store = n => `.gemini/antigravity/${n}`
put(store(`conversations/${app}1.db`), ['db']); put(store(`conversations/${app}2.pb`), ['pb']); put(store(`conversations/${app}3.pb`), ['pb'])
put(store(`brain/${app}1/.system_generated/logs/transcript_full.jsonl`), [{ type: 'USER_INPUT', content: '<USER_REQUEST>x</USER_REQUEST>' }, { type: 'PLANNER_RESPONSE', content: 'アプリの返事' }]); put(store(`brain/${app}1/scratch/big.txt`), ['big'])
db(store('conversation_summaries.db'), 'create table conversation_summaries(conversation_id, title, preview, workspace_uris, parent_conversation_id, agent_name, app_data_dir, last_modified_time)', 'conversation_summaries', [
  [`${app}1`, 'アプリの会話', '', JSON.stringify(['file:///' + roots[1].replace(/\\/g, '/').replace(':', '%3A')]), '', '', 'antigravity', '2026-02-20 08:34:56.3+00:00'], [`${app}2`, '', '昔の形の会話', JSON.stringify(['file:///' + roots[1].replace(/\\/g, '/')]), '', '', 'antigravity', '2026-02-20 08:34:56.3+00:00'], [`${app}3`, '下請け', '', JSON.stringify(['file:///' + roots[1].replace(/\\/g, '/')]), '', 'self', 'antigravity', '']])
// Stands in for agy, which would ask this made-up user to sign in. A prompt just waits.
const bin = path.join(tmp, 'bin'); fs.mkdirSync(bin); fs.copyFileSync(path.join(process.env.SystemRoot, 'System32/cmd.exe'), path.join(bin, 'agy.exe'))
const env = { ...process.env, USERPROFILE: home }, PATH = Object.keys(env).find(k => k.toUpperCase() === 'PATH')
env[PATH] = bin + ';' + env[PATH]
for (const key of Object.keys(env)) if (key.toUpperCase() === "CODEX_HOME" || key.toUpperCase().startsWith("UTATANE_")) delete env[key]
// Only in-memory diagnostics from the synthetic test, without URLs or headers.
const cpuTimes = () => os.cpus().reduce((sum, { times }) => {
  sum.total += Object.values(times).reduce((a, b) => a + b)
  sum.idle += times.idle
  return sum
}, { total: 0, idle: 0 })
const clean = text => text.replaceAll(tmp, '[test data]').replaceAll(__dirname, '[bench]')
  .replaceAll(process.env.USERPROFILE || tmp, '[home]').replace(/([?&]t=)[a-zA-Z0-9]+/g, '$1[redacted]')
const tail = f => {
  try { return fs.readFileSync(f, 'utf8').trimEnd().split(/\r?\n/).slice(-50).map(clean) } catch (e) { return [e.code || e.name] }
}
;(async () => {
  const core = spawn(exe, ['--tray', '0', '--port', '18814', '--data', path.join(tmp, 'data')], { env })
  const errors = [], network = [], stderr = [], failures = []
  let browser, firstFailure, phase = 'core startup'
  const capture = async () => {
    fs.mkdirSync(out, { recursive: true })
    const free = os.freemem(), a = cpuTimes()
    const pages = browser?.contexts().flatMap(c => c.pages()) ?? []
    const screenshots = Promise.allSettled(pages.map((p, i) => p.screenshot({
      path: path.join(out, `failure-${i + 1}.png`), timeout: 2500
    })))
    await new Promise(r => setTimeout(r, 250))
    const b = cpuTimes(), total = b.total - a.total
    const cpuPercent = total > 0 ? Math.round(100 * (1 - (b.idle - a.idle) / total)) : null
    return { freeMiB: Math.round(free / 2**20), cpuPercent, screenshots: (await screenshots).map(x => x.status),
      coreLog: tail(path.join(tmp, 'data', 'log.txt')), smallCoreLog: tail(path.join(tmp, 'small', 'log.txt')),
      coreStderr: stderr.slice(-50), pageErrors: errors.slice(-50), network: network.slice(-50) }
  }
  onFailure = what => {
    failures.push({ phase, what })
    firstFailure ??= capture().catch(e => ({ captureError: clean(e.message) }))
  }
  const remember = (list, text) => { if (list.length >= 100) list.shift(); list.push(clean(text)) }
  core.stderr.on('data', b => { const line = clean(String(b).trim()); remember(stderr, line); console.log('core:', line) })
  const linkReady = new Promise((resolve, reject) => {
    core.stdout.once('data', b => resolve(String(b).trim()))
    core.once('error', reject)
    core.once('exit', code => reject(Error(`core exited before its address was read (${code})`)))
  })
  const endpoint = request => {
    const url = new URL(request.url())
    return url.hostname === '127.0.0.1' ? url.pathname : url.protocol
  }
  const watch = p => {
    p.on('pageerror', e => remember(errors, String(e)))
    p.on('console', m => { if (m.type() === 'error' && !/409|410|423/.test(m.text())) remember(errors, m.text()) })
    p.on('requestfailed', r => remember(network, `${r.resourceType()} ${endpoint(r)} · ${r.failure()?.errorText}`))
    p.on('response', r => {
      if (r.status() >= 400) remember(network, `${r.status()} ${endpoint(r)}`)
    })
  }
  try {
    const link = await linkReady
    phase = 'browser launch'
    browser = await chromium.launch({ channel: 'msedge' })
    const ctx = await browser.newContext({ viewport: { width: 1280, height: 760 } }), g = await ctx.newPage()
    watch(g)
    const api = (p, body) => g.evaluate(([p, b]) => fetch('/api' + p, { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify(b) }).then(async r => [r.status, await r.text()]), [p, body])
    const screen = id => g.waitForFunction(t => [...document.querySelectorAll('.xterm-rows')].some(x => x.textContent.includes(t)), id, { timeout: 15000 }).then(() => true, () => false)
    const soon = Math.floor(Date.now() / 1000), w = (name, left, reset) => ({ name, left, reset: reset && soon + reset })
    const quota = { claude: { at: soon, windows: [w('5時間', 60, 5900), w('週', 14, 324000)] }, codex: { at: soon, windows: [w('5時間', 3, -60), w('週', 87, 470000)] }, agy: { at: soon, windows: [w('Gemini 5時間', 97, 9000), w('Gemini 週', 60, 400000)] } }
    // Seed the made-up quota before the first /memory poll can wake any CLI.
    await ctx.request.get(link)
    const seeded = await ctx.request.post(new URL('/api/do', link).href, {
      headers: { Origin: new URL(link).origin }, data: { do: 'import', closed: [], sessions: [], quota },
    })
    if (seeded.status() !== 204) throw Error('could not seed test quota')
    phase = 'first page'
    await g.goto(link); await g.waitForSelector('#panes .go')
    for (const root of roots) await api('/do', { do: 'add_project', root })
    check('a folder cannot be added twice', (await api('/do', { do: 'add_project', root: roots[0] }))[0] === 409)
    await g.waitForSelector('.project:nth-of-type(2)')
    check('Projects start folded', await g.locator('#list [aria-expanded=true]').count() === 0)
    const unfold = async () => { await g.waitForSelector('.project'); for (const n of ['alpha', 'beta']) await g.click(`.project [aria-expanded=false]:has-text("${n}")`); await g.waitForSelector('.older[aria-expanded=false]', { timeout: 5000 }).catch(() => {}); while (await g.locator('.older[aria-expanded=false]').count()) await g.click('.older[aria-expanded=false]') }
    await unfold()
    const start = async n => { await g.click(`[aria-label="${n}で新しく始める"]`); await g.click('dialog button:has-text("シェル")'); await g.waitForSelector('.pane.on .xterm-rows') }
    phase = 'shell terminal'
    await start('alpha'); await g.waitForTimeout(1500); await g.keyboard.type('echo in-$((40+2)); pwd\r')
    check('typing reaches the shell in its folder', await screen(process.env.SHELL ? 'alpha' : 'alpha'))
    await start('beta'); await g.waitForTimeout(1500)
    await g.click('#beside'); await g.click('dialog button:has-text("alpha")')
    await g.waitForTimeout(800)
    check('two Projects side by side', await g.locator('.pane').count() === 2)
    const x = await g.locator('.split > i').boundingBox()
    await g.mouse.move(x.x + 2, x.y + 200); await g.mouse.down(); await g.mouse.move(x.x - 200, x.y + 200, { steps: 4 }); await g.mouse.up()
    check('the divider moves', (await g.locator('.pane').first().boundingBox()).width < x.x - 250 - 150)
    // A question, as Claude's hook would report it.
    await g.locator('.pane.on .term').click()
    const ask = c => `node -e "fetch(process.env.UTATANE_URL+'/event',{method:'POST',headers:{'content-type':'application/json','x-utatane-session':process.env.UTATANE_SESSION,authorization:'Bearer '+process.env.UTATANE_KEY},body:JSON.stringify({hook_event_name:'PermissionRequest',tool_name:'Bash',tool_input:{command:'${c}'}})}).then(r=>console.log('sent',r.status))"\r`
    await g.keyboard.type(ask('npm run build')); await screen('sent 200')
    check('a question shows with buttons', await g.waitForSelector('#ask >> text=npm run build', { timeout: 5000 }).then(() => true, () => false) && await g.locator('#ask button:has-text("許可")').count() === 1)
    await g.screenshot({ path: path.join(out, 'pc.png') })
    phase = 'desktop answer'
    await g.click('#ask button:has-text("拒否")')
    check('and goes once answered', await g.waitForSelector('#ask', { state: 'hidden', timeout: 5000 }).then(() => true, () => false))
    // One too long for the state, on a phone: read to its end, and only then allowed.
    {
    const c = await browser.newContext({ viewport: { width: 390, height: 844 }, hasTouch: true, isMobile: true, storageState: await ctx.storageState() }), h = await c.newPage(); watch(h)
    let give; const held = new Promise(r => { give = r }); await h.route('**/ask/*', async r => { await held; await r.continue() })
    await h.goto(g.url()); await h.waitForTimeout(1500)
    await g.locator('.pane.on .term').click(); await g.keyboard.type(ask(`'+'long '.repeat(2000)+'THE END`)); await h.waitForSelector('#ask button:has-text("許可")', { timeout: 8000 })
    const yes = h.locator('#ask button:has-text("許可")'), early = await yes.isDisabled(); give()
    await h.waitForSelector('#ask >> text=THE END', { timeout: 5000 }); await h.waitForTimeout(200)
    const box = await yes.boundingBox(); await h.screenshot({ path: path.join(out, 'phone-long.png') })
    check('a long question can be read and answered on a phone', early && await yes.isEnabled() && box.y + box.height < 844 && box.x + box.width <= 390, JSON.stringify([early, box]))
    phase = 'phone answer'
    await h.click('#ask button:has-text("拒否")')
    check('and goes once answered there', await h.waitForSelector('#ask', { state: 'hidden', timeout: 5000 }).then(() => true, () => false))
    await c.close() }
    phase = 'other page checks'
    check('an old answer is refused', (await api('/do', { do: 'answer', id: 4, ask: 1, allow: false }))[0] === 409)
    await g.reload(); await g.waitForTimeout(1500)
    check('and folds the Projects again', await g.locator('#list [aria-expanded=true]').count() === 0); await unfold()
    check('the layout survives a reload', await g.locator('.pane').count() === 2)

    await ctx.grantPermissions(['clipboard-read', 'clipboard-write'])
    const imported = { do: 'import', closed: [], sessions: [{ kind: 'claude', id: uid(1), cwd: roots[0], title: 'ママレードの話', at: 1, named: true }, { kind: 'claude', id: uid(9), cwd: roots[0], title: 'ファイルのない会話', at: 1 }],
      quota }
    for (let i = 0; i < 2; i++) await g.evaluate(b => fetch('/api/do', { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify(b) }), imported)
    await g.waitForTimeout(400)
    check('an import adds what exists, once', await g.locator('#list .row:has-text("ママレードの話")').count() === 1 && await g.locator('.row:has-text("ファイルのない会話")').count() === 0)
    await g.waitForFunction(() => /\d+ MB/.test(document.querySelector('#pc').textContent), null, { timeout: 9000 })
    const corner = (await g.innerText('#corner')).replace(/\s+/g, ' ')
    check('the corner shows limits, sessions, CPU and memory', /60% 1時間 14% 3日 \d+%.* \d+%.* 2 \d+% \d+ MB/.test(corner), corner)
    await g.screenshot({ path: path.join(out, 'corner.png') })
    // One agy starting beside another at its work: only once the user says so.
    const begun = []; await g.route('**/api/s', r => { if (r.request().method() !== 'POST') return r.fallback(); begun.push(r.request().postDataJSON()); return r.fulfill(begun.length === 1 ? { status: 423, body: 'ほかのAntigravityが作業中です' } : { status: 409, body: 'ここまで' }) })
    await g.click('[aria-label="alphaで新しく始める"]'); await g.click('dialog button:has-text("Antigravity")'); await g.waitForSelector('dialog[open] .danger')
    const asked = await g.innerText('dialog[open]'); await g.screenshot({ path: path.join(out, 'beside.png') }); await g.click('dialog[open] .danger'); await g.waitForTimeout(400)
    check('starting beside one at work asks first', asked.includes('作業中') && begun.length === 2 && !begun[0].beside && begun[1].beside === true, JSON.stringify(begun)); await g.unroute('**/api/s')
    // While a message is worked on without a screen, a draft waits its turn.
    const apart = await browser.newContext({ viewport: { width: 390, height: 760 } }), h = await apart.newPage(), put_ = []; watch(h)
    await h.routeWebSocket(/\/live$/, w => { w.connectToServer().onMessage(m => { const j = JSON.parse(m); for (const s of j.sessions) if (s.title === 'ママレードの話') Object.assign(s, { state: 'live', hosted: true, doing: 'working', answered: 9e9 }); w.send(JSON.stringify(j)) }) })
    await h.route('**/api/do', r => { put_.push(r.request().postDataJSON()); return r.fulfill({ status: 204 }) })
    await h.goto(link); await h.waitForTimeout(1500); await h.fill('#text', '次の指示'); await h.click('#send button:not([type=button])'); await h.waitForTimeout(300)
    check('a draft for one without a screen is queued', put_.length === 1 && put_[0].do === 'queue' && put_[0].text === '次の指示' && await h.inputValue('#text') === '', JSON.stringify(put_)); await apart.close()
    await g.evaluate(async () => { const s = (await (await fetch('/api/s')).json()).find(s => s.title === 'ママレードの話'); await fetch(`/api/s/${s.id}/close`, { method: 'POST' }) })
    const past = () => g.locator('.was .row span').allTextContents().then(a => a.sort())
    const titled = t => g.waitForFunction(t => [...document.querySelectorAll('.was .row span')].some(x => x.textContent === t), t, { timeout: 5000 }).then(() => true, () => false)
    await titled('ママレードの話')
    check('each Project lists what was ever said in it', (await past()).join() === ['アンチグラビティへの依頼', 'コーデックスの題名', 'ママレードの話', '別の画面の話', '消えたフォルダの話', 'アプリでの話', 'アプリの会話', '昔の形の会話'].sort().join(), (await past()).join(' | '))
    await g.screenshot({ path: path.join(out, 'past.png') })
    const olds = () => g.locator('.older').allInnerTexts().then(t => t.map(x => x.trim()).join())
    const folds = await olds(); await g.click('.older >> nth=0'); const less = await past()
    check('those silent for a month fold away', /^以前の会話 \d+,以前の会話 \d+$/.test(folds) && !less.includes('アンチグラビティへの依頼') && less.includes('コーデックスの題名'), folds + ' | ' + less.join(' | ')); await g.screenshot({ path: path.join(out, 'older.png') })
    await g.click('.older >> nth=0')
    // A folded Project shows its own line and nothing else.
    for (const n of ['alpha', 'beta']) await g.click(`.project [aria-expanded=true]:has-text("${n}")`)
    check('a folded Project keeps them inside', await g.locator('#list > :not(.project)').count() === 0, await g.innerText('#list')); await g.screenshot({ path: path.join(out, 'folded.png') })
    await unfold()
    await g.click('[aria-label="betaの操作"]'); await g.click('dialog button:has-text("アーカイブ（1）")')
    check("one in Codex's archive is in ours", (await g.innerText('dialog')).includes('Codexでしまった話')); await g.click('dialog [aria-label="一覧に戻す"]'); await g.waitForSelector('dialog .none'); await g.keyboard.press('Escape')
    check('and can be listed without a change to Codex', await titled('Codexでしまった話') && fs.readdirSync(path.join(home, '.codex/archived_sessions')).length === 1)
    await api('/do', { do: 'archive', conversation: uid(0).replace('4000', '4001'), archived: true }); await g.reload(); await unfold(); await titled('ママレードの話')
    await g.click('.was:has-text("別の画面の話") .row'); await g.waitForSelector('dialog .danger')
    check('one that is open elsewhere asks first', (await g.innerText('dialog')).includes('別の画面で開いたまま') && await g.locator('.pane').count() === 2)
    await g.click('dialog button:has-text("やめる")')
    await g.click('.was:has-text("消えたフォルダの話") .row'); await g.waitForSelector('.it .say')
    check('one whose folder has gone can still be read', (await g.innerText('.talk')).includes('ここにいた') && (await g.innerText('#msg')).includes('元のフォルダ'))
    await g.click('#panel nav [aria-label="閉じる"]')
    const files = () => fs.readdirSync(home, { recursive: true }).filter(f => f.endsWith('.jsonl')).length, had = files()
    await g.hover('.was:has-text("コーデックスの題名")'); await g.click('.was:has-text("コーデックスの題名") [aria-label="アーカイブ"]'); await g.waitForFunction(() => document.querySelectorAll('.was').length === 7)
    await g.reload(); await unfold(); await titled('ママレードの話')
    check('an archived one leaves the list, not the disk', (await past()).length === 7 && !(await past()).includes('コーデックスの題名') && files() === had)
    await g.click('[aria-label="alphaの操作"]'); await g.click('dialog button:has-text("アーカイブ（1）")'); await g.click('dialog [aria-label="名前を変える"]'); await g.fill('dialog input', '新しい名前'); await g.click('dialog .go')
    await g.waitForSelector('dialog .line:has-text("新しい名前")'); await g.screenshot({ path: path.join(out, 'archive.png') })
    await g.click('dialog [aria-label="一覧に戻す"]'); await g.waitForSelector('dialog .none'); await g.keyboard.press('Escape')
    check('it is renamed there and brought back', await titled('新しい名前'))
    await api('/do', { do: 'rename_past', conversation: uid(3), name: '' }); await g.reload(); await unfold()
    check('an empty name brings back the title', await titled('コーデックスの題名'))
    check('a made-up id is refused', (await api('/do', { do: 'archive', conversation: '../x', archived: true }))[0] === 409)
    const readIt = async t => { await g.click(`.was:has-text("${t}") .row`, { button: 'right' }); await g.click('dialog button:has-text("読む")'); await g.waitForSelector('.talk article, .talk .none') }
    await readIt('アプリでの話'); check("a compressed one is read from Codex's database", (await g.innerText('.talk')).includes('TANGERINE') && await g.locator('.it').count() === 198)
    await g.click('.earlier'); await g.waitForFunction(() => document.querySelectorAll('.it').length === 250, null, { timeout: 5000 }).catch(() => {}); check('to its beginning', await g.locator('.it').count() === 250 && await g.locator('.earlier').count() === 0)
    await readIt('アプリの会話'); check("so is one of Antigravity's app", (await g.innerText('.talk')).includes('アプリの返事'))
    await readIt('昔の形の会話'); check('its older form says how to read it', (await g.innerText('.talk')).includes('再開すると'))
    await g.click('#panel nav [aria-label="閉じる"]')
    await g.fill('#find input', 'tangerine'); await g.waitForFunction(() => document.querySelectorAll('.was').length === 1, null, { timeout: 5000 }).catch(() => {}); check('and the search looks there too', (await past()).join() === 'アプリでの話')
    await g.fill('#find input', ''); await g.waitForFunction(() => document.querySelectorAll('.was').length === 8)
    const under = t => g.evaluate(t => { let p; for (const e of document.querySelector('#list').children) { if (e.matches('.project')) p = e.innerText.trim(); else if (e.innerText.includes(t)) return p } }, t)
    const from = await under('アプリでの話'); await g.click('.was:has-text("アプリでの話") .row', { button: 'right' }); await g.click('dialog button:has-text("別のProjectへ移す")'); await g.click('dialog button:has-text("alpha")'); await g.waitForTimeout(500)
    check('one is filed under another Project', from === 'beta' && await under('アプリでの話') === 'alpha')
    await g.fill('#find input', 'marmalade'); await g.waitForFunction(() => document.querySelectorAll('.was').length === 1, null, { timeout: 5000 }).catch(() => {})
    check('words inside a conversation find it', (await past()).join() === 'ママレードの話'); await g.screenshot({ path: path.join(out, 'find.png') })
    await g.click('.was .row', { button: 'right' }); await g.click('dialog button:has-text("読む")'); await g.waitForSelector('.it .code')
    await g.fill('#find input', ''); await g.waitForFunction(() => document.querySelectorAll('.was').length === 8)
    await g.click('.code button'); await g.waitForTimeout(200)
    check('code is copied alone', await g.evaluate(() => navigator.clipboard.readText()) === 'print("MARMALADE")')
    check('markup in an answer stays text', await g.locator('#panel img').count() === 0)
    await g.screenshot({ path: path.join(out, 'talk.png') })
    const articles = () => g.locator('#panel .talk article').allTextContents()
    const firstArticle = p => p.locator('#panel .talk article').first().innerText()
    const previous = async p => {
      const before = await firstArticle(p)
      await p.click('.earlier')
      await p.waitForFunction(t => document.querySelector('#panel .talk article')?.innerText !== t, before)
    }
    const readTurns = new Set(), remember = a => a.forEach(t => {
      const match = t.match(/途中 (\d+)/)
      if (match) readTurns.add(+match[1])
    })
    const latest = await articles()
    await g.locator('.earlier').scrollIntoViewIfNeeded()
    const y = await g.evaluate(() => {
      window.pagingAnchor = document.querySelector('#panel .talk article')
      return pagingAnchor.getBoundingClientRect().top
    })
    await previous(g)
    const stayed = await g.evaluate(() => {
      const y = pagingAnchor.isConnected && pagingAnchor.getBoundingClientRect().top
      delete window.pagingAnchor
      return y
    })
    check('loading an older part keeps the first visible message in place', stayed !== false && Math.abs(y - stayed) < 3, y + ' → ' + stayed)
    let bounded = (await articles()).length <= 500
    remember(latest); remember(await articles())
    while (await g.locator('#panel .earlier').count()) {
      await previous(g)
      const a = await articles()
      bounded &&= a.length <= 500
      remember(a)
    }
    check('all earlier messages are reachable with at most 500 rendered', bounded && readTurns.size === 3000, String(readTurns.size))
    await g.screenshot({ path: path.join(out, 'talk-history.png') })
    const lastOld = await g.locator('#panel .talk article').last().innerText()
    await g.click('#panel [aria-label="次を読む"]')
    await g.waitForFunction(t => [...document.querySelectorAll('#panel .talk article')].at(-1)?.innerText !== t, lastOld)
    check('the next part can be reopened', (await articles()).some(t => /途中 \d+/.test(t)))
    await g.click('#panel [aria-label="最新へ"]'); await g.waitForSelector('#panel .it .code')
    check('latest restores the end of the conversation', (await articles()).at(-1).includes('MARMALADE'))
    await g.route('**/api/memory', async route => {
      const response = await route.fetch()
      const data = await response.json()
      await route.fulfill({ response, json: { ...data, window: 123 } })
    })
    await g.click('#corner'); await g.waitForSelector('#panel :text("API料金")')
    check('the memory panel includes WebView2', /123 MB/.test(await g.locator('#panel tr:has-text("PCの窓（WebView2）")').innerText()))
    check('opening memory shows the breakdown at the top', await g.locator('#panel .body').evaluate(b => b.scrollTop === 0))
    await g.waitForFunction(() => parseInt(document.querySelector('#pc').lastElementChild.textContent) >= 123)
    await g.unroute('**/api/memory')
    const cost = await g.locator('#panel .body').innerText()
    check('the estimate counts each answer once', cost.includes('約 $24.00') && cost.includes('alpha') && cost.includes('単価不明'), cost.replace(/\s+/g, ' ').slice(0, 200))
    await g.screenshot({ path: path.join(out, 'usage.png') })
    const git = (...a) => require('child_process').execFileSync('git', ['-c', 'user.name=t', '-c', 'user.email=t@example.com', ...a], { cwd: roots[0], stdio: 'pipe' })
    git('init', '-q'); fs.writeFileSync(path.join(roots[0], '日本.md'), '# old\n'); git('add', '.'); git('commit', '-qm', '最初の版')
    fs.writeFileSync(path.join(roots[0], '日本.md'), '# new\n**太い**\n'); fs.writeFileSync(path.join(roots[0], 'page.html'), '<script>top.pwned=1</script>')
    const tab = async (t, sel) => { await g.click(`#panel nav [aria-label="${t}"]`); await g.waitForSelector(sel, { timeout: 8000 }) }
    await g.click('#open .row:has-text("alpha")'); await g.waitForTimeout(400)
    await tab('Git', '#panel h3'); const st = await g.locator('#panel .body').innerText()
    check('Git shows changes and commits', st.includes('日本.md') && st.includes('page.html') && st.includes('未追跡') && st.includes('最初の版'), st.replace(/\s+/g, ' ').slice(0, 120))
    await g.click('#panel .row:has-text("日本.md")'); await g.waitForSelector('.diff .add')
    check('and what changed', (await g.locator('.diff .del').allTextContents()).join() === '-# old'); await g.screenshot({ path: path.join(out, 'git.png') })
    await tab('Git', '#panel h3'); await g.click('#panel .row:has-text("最初の版")'); await g.waitForSelector('.diff .add'); check('and a commit', true)
    await tab('ファイル', '#panel .row'); await g.click('#panel .row:has-text("page.html")'); await g.waitForSelector('pre.file')
    check('a page is shown as text', (await g.textContent('pre.file')).includes('<script>') && await g.evaluate(() => top.pwned === undefined))
    await g.click('.top button'); await g.waitForSelector('#panel .row'); await g.click('#panel .row:has-text("日本.md")'); await g.waitForSelector('.say b'); check('Markdown is readable', true)
    await tab('メモ', '.note'); await g.fill('.note', 'あとで'); await g.waitForTimeout(1100); await tab('Git', '#panel h3'); await tab('メモ', '.note')
    check('a note is kept', await g.inputValue('.note') === 'あとで')
    await g.click('#panes .pane.on .term')
    const pasted = await g.evaluate(async () => {
      const b = await new Promise(r => { const c = document.createElement('canvas'); c.width = c.height = 4; c.toBlob(r) }), d = new DataTransfer()
      d.items.add(new File([b], 'x.png', { type: 'image/png' }))
      document.querySelector('.pane.on .term textarea').dispatchEvent(new ClipboardEvent('paste', { clipboardData: d, bubbles: true, cancelable: true }))
      await new Promise(r => setTimeout(r, 1200)); return document.querySelector('.pane.on .xterm-rows').textContent
    })
    check('a pasted picture becomes a path', /pictures/.test(pasted.replace(/\s/g, '')) && fs.readdirSync(path.join(tmp, 'data/pictures')).length === 1)
    await g.keyboard.press('Control+C')
    await g.click('#setup'); await g.click('dialog button:has-text("起動オプション")'); await g.waitForSelector('dialog textarea')
    const consent = g.locator('dialog label:has-text("Codexの起動時の質問") input'); check('nothing is agreed to beforehand', !await consent.isChecked())
    await g.click('dialog summary'); const folders = await g.locator('dialog details div').allTextContents()
    check('the folders it is about can be seen first', folders.length > 0 && roots.every(r => folders.includes(r)), folders.join())
    const awake = g.locator('dialog label:has-text("画面を消しても動き続ける") input')
    check('keeping the system awake is off by default and describes manual sleep', !await awake.isChecked() && (await g.innerText('dialog')).includes('手動のスリープでは止まります'))
    await consent.check(); await g.screenshot({ path: path.join(out, 'options.png') }); await consent.uncheck(); await g.fill('dialog textarea >> nth=0', '--model\nopus'); await g.click('dialog .go'); await g.waitForTimeout(300)
    check('launch options are kept', JSON.parse(fs.readFileSync(path.join(tmp, 'data/settings.json'))).args.claude.join() === '--model,opus' && JSON.parse(fs.readFileSync(path.join(tmp, 'data/settings.json'))).consent === false)
    await g.click('#panel nav [aria-label="予約"]'); check('a shell takes no messages', await g.locator('#panel form').count() === 0)
    await g.click('#panel nav [aria-label="閉じる"]')
    // To sleep in one press, wide and on a phone; and not while something would be lost.
    {
    const nap = '[aria-label="休眠"]', id = JSON.parse((await api('/s', { kind: 'agy', cwd: roots[0] }))[1]).id, is = async () => (await g.evaluate(() => fetch('/api/s').then(r => r.json()))).find(s => s.id === id)
    const until = (k, v) => g.waitForFunction(([id, k, v]) => fetch('/api/s').then(r => r.json()).then(a => a.find(s => s.id === id)[k] === v), [id, k, v], { timeout: 9000, polling: 200 })
    const type = t => g.evaluate(([id, t]) => new Promise(r => { const ws = new WebSocket(`ws://${location.host}/ws/${id}`); ws.onopen = () => { ws.send(new TextEncoder().encode(t)); setTimeout(() => { ws.close(); r() }, 300) } }), [id, t])
    const tell = async (e, doing, more = '') => { await type(`node -e "fetch(process.env.UTATANE_URL+'/event',{method:'POST',headers:{'content-type':'application/json','x-utatane-session':process.env.UTATANE_SESSION,authorization:'Bearer '+process.env.UTATANE_KEY},body:JSON.stringify({hookEventName:'${e}'${more}})})"\r`); await until('doing', doing) }
    const see = p => p.evaluate(id => { location.hash = id }, id).then(() => p.reload()).then(() => p.waitForSelector('.pane.on .xterm-rows'))
    const wakes = async () => { await g.waitForTimeout(1000); await api(`/s/${id}/wake`, {}); await until('state', 'live'); await g.waitForTimeout(800); await tell('Stop', 'idle') }
    const refused = async why => { await g.click(`.pane.on ${nap}`); await g.waitForFunction(w => document.querySelector('#msg').textContent.includes(w), why, { timeout: 3000 }).catch(() => {}); return (await is()).state === 'live' && (await g.innerText('#msg')).includes(why) }
    await see(g); await tell('UserPromptSubmit', 'working')
    check('each title has its own button to sleep, and a shell none', await g.locator('.pane').count() === 2 && await g.locator(`.pane.on > header ${nap}:visible`).count() === 1 && await g.locator(`${nap}:visible`).count() === 1)
    check('one at work stays awake and says why', await refused('作業中'), await g.innerText('#msg'))
    // Its answer is there, but what it started still runs. The list, the pane and the folded Project say so.
    const marks = async (...where) => (await Promise.all(where.map(q => g.locator(q).evaluateAll(a => a.map(i => `${i.className} ${i.title}`).join())))).join(' | '), places = ['#open [aria-current=true] .dot', '.pane.on > header .dot', '.project:has-text("alpha") .dot']
    const marked = async (want, ...where) => { for (let n = 0; n < 25; n++) { if ((await Promise.all(where.map(q => g.locator(`${q}.${want}`).count()))).every(c => c === 1)) return true; await g.waitForTimeout(200) } return false }
    await tell('Stop', 'idle', ',fullyIdle:false'); check('one whose command still runs is marked so everywhere', await marked('background', ...places) && (await marks(...places)).split('裏で作業中').length === 4, await marks(...places))
    check('and is kept awake', await refused('裏の作業'), await g.innerText('#msg'))
    await tell('Stop', 'idle'); check('and is green once that ends', await marked('idle', ...places.slice(0, 2)) && await g.locator(places[2]).count() === 0, await marks(...places)); await type('x')
    check('and so does one with text not sent', await refused('書きかけの文がある'), await g.innerText('#msg')); await g.screenshot({ path: path.join(out, 'nap-split.png') }); await type('\x7f')
    // From the other pane the first press both goes there and does it.
    await g.locator('.pane:not(.on) .term').click(); await g.click(`.pane:not(.on) ${nap}`)
    const slept = await g.waitForSelector('.pane.on .bird', { timeout: 5000 }).then(() => true, () => false)
    check('one press puts it to sleep, from another pane too', slept && (await is()).state === 'asleep' && await g.locator(`${nap}:visible`).count() === 0 && await g.innerText('#msg') === '', await g.innerText('#msg'))
    await wakes(); await g.click('.pane:not(.on) [aria-label="この区画を外す"]'); await g.waitForSelector(`#bar ${nap}:visible`)
    check('alone, the button is beside the title above', await g.locator(`${nap}:visible`).count() === 1); await g.screenshot({ path: path.join(out, 'nap.png') })
    await tell('Stop', 'idle', ',fullyIdle:false'); const above = await marked('background', '#doing'); await tell('Stop', 'idle'); check('the title above has the mark too', above && await marked('idle', '#doing'), await marks('#doing'))
    // Side by side, at the size they have; and what wants more attention comes first.
    for (const [name, o] of [['pc', { viewport: { width: 1280, height: 760 } }], ['phone', { viewport: { width: 390, height: 844 }, deviceScaleFactor: 3, hasTouch: true, isMobile: true }]]) {
      const c = await browser.newContext({ ...o, storageState: await ctx.storageState() }), h = await c.newPage(); watch(h)
      let as = [['待機', { doing: 'idle' }], ['作業中', { doing: 'working' }], ['裏で作業中', { doing: 'idle', background: 1 }]]
      await h.routeWebSocket(/\/live$/, w => { w.connectToServer().onMessage(m => { const j = JSON.parse(m); j.sessions.forEach((s, i) => as[i] && Object.assign(s, { title: as[i][0], answered: 9e9 - i, ...as[i][1] })); w.send(JSON.stringify(j)) }) })
      const list = async () => { await h.goto(g.url()); await h.reload(); await h.waitForSelector('#open .row', { state: 'attached' }); if (name === 'phone') await h.tap('#menu'); await h.waitForTimeout(500); return h.locator('#open .row').evaluateAll(a => a.map(b => b.querySelector('span').textContent + '=' + b.querySelector('.dot').title).sort().join()) }
      const three = await list(); await h.screenshot({ path: path.join(out, `marks-${name}.png`) }); check(`the three marks are told apart (${name})`, three === '作業中=作業中,待機=待機,裏で作業中=裏で作業中', three)
      as = [['a', { doing: 'waiting', background: 1 }], ['b', { state: 'exited', doing: 'idle', background: 1 }], ['c', { state: 'asleep', doing: 'idle', background: 1 }]]
      const first = await list(); check(`and a question, an end and sleep come before it (${name})`, first === 'a=回答待ち,b=終了,c=休眠', first); await c.close()
    }
    await g.click('#talk'); await g.click('#panel nav [aria-label="操作"]'); check('the panel does not repeat it', await g.locator('.acts button:has-text("名前を変える")').count() === 1 && await g.locator('.acts button:has-text("休眠")').count() === 0); await g.click('#panel nav [aria-label="閉じる"]')
    for (const width of [360, 390]) {
      const c = await browser.newContext({ viewport: { width, height: 740 }, hasTouch: true, isMobile: true, storageState: await ctx.storageState() }), h = await c.newPage(); watch(h)
      await h.goto(g.url()); await see(h); await h.waitForTimeout(400)
      const title = await h.locator('#title').boundingBox(), fits = await h.evaluate(() => document.documentElement.scrollWidth <= innerWidth && [...document.querySelectorAll('#bar button')].every(b => !b.offsetParent || b.offsetWidth >= 44 && b.offsetHeight >= 44))
      check(`on a phone ${width} wide the title keeps its room`, fits && title.width >= width - 260, `${title.width}`); await h.screenshot({ path: path.join(out, `nap-${width}.png`) })
      const at = await h.locator('#talk').boundingBox(); await h.tap(`#bar ${nap}`)
      const slept = await h.waitForSelector('.pane.on .bird', { timeout: 5000 }).then(() => true, () => false), then = await h.locator('#talk').boundingBox()
      check('and one tap puts it to sleep, moving no other button', slept && (await is()).state === 'asleep' && at.x === then.x, await h.innerText('#msg')); await h.screenshot({ path: path.join(out, `nap-${width}-asleep.png`) })
      await c.close(); await wakes()
    }
    await api(`/s/${id}/close`, {}); await g.waitForFunction(() => document.querySelectorAll('#open .row').length === 2, null, { timeout: 5000 }).catch(() => {})
    await g.click('#open .row >> nth=0'); await g.click('#beside'); await g.locator('dialog .items button').first().click(); await g.waitForTimeout(800); await unfold() }
    // An asleep one, for its page has no terminal to start.
    await g.evaluate(b => fetch('/api/do', { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify(b) }), { do: 'import', closed: [], quota: {}, sessions: [{ kind: 'claude', id: uid(1), cwd: roots[0], title: 'ママレードの話', at: 1 }] })
    let woken = 0; await g.route('**/wake', r => { woken++; return r.fulfill({ status: 204 }) })
    await g.waitForTimeout(400); check('one long asleep is left to its Project', await g.locator('#open .row:has-text("ママレードの話")').count() === 0)
    await g.click('#list .row:has-text("ママレードの話")'); await g.waitForSelector('.pane.on .say')
    check('looking at one that sleeps shows its last answer and wakes nothing', woken === 0 && (await g.innerText('.pane.on .say')).includes('MARMALADE'))
    check('and the bird sleeps there, hidden from readers', await g.locator('.pane.on .none > .bird[aria-hidden=true]').count() === 1 && (await g.locator('.pane.on .bird').boundingBox()).width > 24)
    const nap = g.locator('#list .row:has-text("ママレードの話") .dot'); check('a small one marks it in the list, by name', await nap.getAttribute('title') === '休眠' && await nap.locator('[href="#i-doze"]').count() === 1 && await g.locator('.pane.on > header .asleep').count() === 1)
    const moved = await g.evaluate(() => ['.pane.on > header', '#bar'].map(q => { const h = document.querySelector(q), t = h.querySelector('.cut'), i = h.firstElementChild.matches('.dot') ? h.firstElementChild : h.querySelector('#doing'), was = i.className; const x = ['dot asleep', 'dot working', 'dot background', 'dot waiting', 'dot exited'].map(c => { i.className = c; return t.getBoundingClientRect().x }); i.className = was; return new Set(x).size }).join())
    check('the title stays put whatever the mark', moved === '1,1', moved)
    await g.click('#setup'); const inBrowser = await g.locator('dialog button:has-text("この端末で通知を受け取る")').count(); await g.keyboard.press('Escape')
    await g.evaluate(() => { window.chrome ??= {}; window.chrome.webview = {} }); await g.click('#setup'); const inWindow = await g.locator('dialog button:has-text("この端末で通知を受け取る")').count(), test = await g.locator('dialog button:has-text("テスト通知を送る")').count()
    check('a browser can ask to be told, the window of this PC need not', inBrowser === 1 && inWindow === 0 && test === 1); await g.keyboard.press('Escape'); await g.evaluate(() => { delete window.chrome.webview })
    const none = await g.evaluate(async () => { const r = await fetch('/api/push/test', { method: 'POST', headers: { 'content-type': 'application/json' }, body: '{}' }); return r.status + await r.text() }); check('with no icon and no device, a test says so', none.startsWith('409') && none.includes('通知を受け取る端末がありません'), none)
    await g.click('.pane.on .go'); await g.waitForTimeout(300); check('its button does', woken === 1)
    await g.click('#last'); await g.waitForSelector('#last [href="#i-check"]')
    const last = await g.evaluate(() => navigator.clipboard.readText())
    check('the last answer is copied whole', last.startsWith('## 見出し') && last.includes('MARMALADE') && !last.includes('途中'), last.slice(0, 40))
    await g.screenshot({ path: path.join(out, 'asleep.png') })
    // Few buttons above, and the rest in the panel, for the session in view.
    {
    const above = h => h.locator('#bar button:visible').evaluateAll(a => a.map(b => b.ariaLabel).join()), title = () => g.innerText('.pane.on > header .cut'), acts = () => g.locator('.acts button').evaluateAll(a => a.map(b => b.innerText.trim()).join())
    check('above on a PC: copy, side by side, the panel', await above(g) === '最後の回答をコピー,並べる,パネル', await above(g))
    await g.click('#talk'); await g.click('#panel nav [aria-label="操作"]'); await g.waitForSelector('.acts')
    check('the panel holds what the menu above did', await acts() === '名前を変える,再開,アーカイブ,閉じる', await acts()); await g.screenshot({ path: path.join(out, 'acts.png') })
    await g.click('.acts button:has-text("名前を変える")'); await g.fill('dialog input', 'マーマレードの話'); await g.click('dialog .go')
    check('a new name shows there at once', await g.waitForSelector('#panel .body p:has-text("マーマレードの話")', { timeout: 4000 }).then(() => true, () => false))
    const first = await title(); await g.click('.pane:not(.on) > header .cut'); await g.waitForTimeout(300)
    const other = await title(); check('side by side, it goes with the pane that is chosen', other !== first && await g.innerText('#panel .body p') === other && !(await acts()).includes('アーカイブ'), `${first} | ${other} | ${await acts()}`)
    const before = await g.locator('#open .row').count(); await g.click('.acts button:has-text("閉じる")'); const asks = await g.innerText('dialog'); await g.click('dialog button:has-text("やめる")')
    check('closing still asks first, and names that one', asks.includes('を閉じますか？') && asks.includes(other.split(' · ').at(-1)) && await g.locator('#open .row').count() === before, asks.slice(0, 40))
    await g.click('.pane:not(.on) > header .cut'); await g.waitForTimeout(300)
    let put = []; await g.route('**/archive', r => { put.push(r.request().url()); return r.fulfill({ status: 204 }) })
    await g.dblclick('.acts button:has-text("アーカイブ")'); await g.waitForTimeout(300); check('a double click puts away one, not the next too', put.length === 1, put.join()); await g.unroute('**/archive')
    await g.click('#panel nav [aria-label="閉じる"]'); const kept = await g.evaluate(() => localStorage.tab)
    check('and the panel does not begin there the next time', kept !== '操作', kept)
    await g.click('#talk'); await g.click('#panel nav [aria-label="操作"]'); await g.click('.acts button:has-text("名前を変える")'); await g.fill('dialog input', 'ママレードの話'); await g.click('dialog .go'); await g.waitForSelector('#panel .body p:has-text("ママレードの話")'); await g.click('#panel nav [aria-label="閉じる"]')
    // One button for both ways: to the right at once, or below.
    const w = await ctx.newPage(); watch(w); await w.goto(g.url()); await w.waitForSelector('.pane.on'); await w.waitForTimeout(400)
    const split = async down => { const n = await w.locator('.split.v').count(); await w.click('#beside'); if (down) { await w.click('dialog .ways button:has-text("下に")'); await w.screenshot({ path: path.join(out, 'beside.png') }) } const on = await w.innerText('dialog .ways [aria-pressed=true]'); await w.locator('dialog .items button').first().click(); await w.waitForTimeout(500); return [on.trim(), await w.locator('.split.v').count() - n] }
    const layout = await w.evaluate(() => ({ layout: localStorage.layout, focus: localStorage.focus })), right = await split(false), down = await split(true)
    check('beside goes right unless told below', right[0] === '右に' && await w.locator('.pane').count() > 1 && down[0] === '下に' && await w.locator('.split.v').count() === 1, JSON.stringify([right, down]))
    await w.evaluate(l => Object.assign(localStorage, l), layout); await w.close(); await g.reload(); await g.waitForSelector('.pane.on .say'); await unfold()
    for (const width of [360, 390]) {
      const c = await browser.newContext({ viewport: { width, height: 740 }, hasTouch: true, isMobile: true, permissions: ['clipboard-read', 'clipboard-write'], storageState: await ctx.storageState() }), h = await c.newPage(); watch(h)
      await h.goto(g.url()); await h.waitForSelector('.pane .say'); check(`above on a phone ${width} wide, asleep: the panel alone`, await above(h) === '一覧を開く,パネル', await above(h))
      const b = h.locator('#keys > button').first(), box = await b.boundingBox(); await h.screenshot({ path: path.join(out, `copy-${width}.png`) }); await b.tap()
      const told = await h.waitForSelector('#keys > button:first-child [href="#i-check"]', { timeout: 5000 }).then(() => true, () => false), t = await h.evaluate(() => navigator.clipboard.readText())
      check('the last answer is copied from the left end of the keys, and it says so there', told && await b.getAttribute('aria-label') === '最後の回答をコピー' && box.x < 8 && box.width >= 39 && box.height >= 44 && t.includes('MARMALADE'), t.slice(0, 30)); await h.screenshot({ path: path.join(out, `copied-${width}.png`) })
      await h.tap('#talk'); const fits = []
      for (const n of ['会話', 'Git', 'ファイル', 'メモ', '予約', '操作']) { await h.tap(`#panel nav [aria-label="${n}"]`); fits.push(await h.evaluate(() => { const l = document.querySelector('#panel nav > div'), x = document.querySelector('#panel nav > button').getBoundingClientRect(); return l.scrollWidth <= l.clientWidth && x.right <= innerWidth && x.width >= 44 && [...l.children].every(b => b.offsetWidth >= 44 && b.offsetHeight >= 44) })) }
      check('every part of the panel is in view, with the way out', fits.every(Boolean), fits.join()); await h.screenshot({ path: path.join(out, `acts-${width}.png`) })
      await h.tap('.acts button:has-text("閉じる")'); check('there a choice goes back to the session, and asks', !await h.locator('#panel').isVisible() && (await h.innerText('dialog')).includes('ママレードの話 を閉じますか？')); await h.tap('dialog button:has-text("やめる")'); await c.close()
    } }
    const below = n => g.evaluate(n => { const r = []; let p; for (const e of document.querySelector('#list').children) { if (e.matches('.project')) p = e.innerText.trim(); else if (p === n && !e.matches('.older')) r.push((e.matches('.row') ? e : e.querySelector('.row')).querySelector('span').textContent) } return r }, n)
    // Every file was written just now, and one of these is open.
    const order = await below('alpha'); check('the newest answer comes first, open or not', order.slice(1).join() === 'ママレードの話,コーデックスの題名,アンチグラビティへの依頼,アプリでの話', order.join(' | '))
    const shells = []; for (const title of ['先', '後']) { const s = JSON.parse((await api('/s', { kind: 'shell', cwd: roots[1] }))[1]); await api('/do', { do: 'rename_session', id: s.id, name: title }); shells.push(s.id); await g.waitForTimeout(1100) }
    const first = (await below('beta')).filter(t => /^[先後]$/.test(t)).join('')
    const tell = e => `node -e "fetch(process.env.UTATANE_URL+'/event',{method:'POST',headers:{'content-type':'application/json','x-utatane-session':process.env.UTATANE_SESSION,authorization:'Bearer '+process.env.UTATANE_KEY},body:JSON.stringify({hook_event_name:'${e}'})})"\r`
    await g.evaluate(([id, t]) => new Promise(r => { const ws = new WebSocket(`ws://${location.host}/ws/${id}`); ws.onopen = () => { ws.send(new TextEncoder().encode(t)); setTimeout(r, 6000) } }), [shells[0], tell('UserPromptSubmit') + tell('Stop')])
    const then = (await below('beta')).filter(t => /^[先後]$/.test(t)).join(''); check('an answer brings one to the top', first === '後先' && then === '先後', `${first} ${then}`)
    for (const id of shells) await api(`/s/${id}/close`, {})
    await g.waitForFunction(() => document.querySelectorAll('#open .row').length === 3, null, { timeout: 5000 }).catch(() => {})
    const openOnes = await g.locator('#open .row').evaluateAll(b => b.map(x => x.querySelector('span').textContent + '/' + x.querySelector('.of').textContent))
    check('what is open is listed above, whatever its Project', openOnes.length === 3 && openOnes.at(-1) === 'ママレードの話/alpha' && openOnes.some(x => x.endsWith('/beta')), openOnes.join(' | '))
    // One hidden between the two must not swallow a move.
    fs.mkdirSync(path.join(tmp, 'gamma')); await api('/do', { do: 'add_project', root: path.join(tmp, 'gamma') }); await g.waitForSelector('.project:has-text("gamma")')
    const pid = n => g.evaluate(n => new Promise(r => { const w = new WebSocket(`ws://${location.host}/live`); w.onmessage = e => { r(JSON.parse(e.data).projects.find(p => p.name === n).id); w.close() } }), n)
    const [a, bb, c] = [await pid('alpha'), await pid('beta'), await pid('gamma')]; await api('/do', { do: 'order_projects', ids: [a, c, bb] }); await api('/do', { do: 'hide_project', id: c, hidden: true }); await g.waitForTimeout(300)
    const names = () => g.locator('.project').allInnerTexts().then(t => t.map(x => x.trim()).join())
    await g.click('[aria-label="betaの操作"]'); const down = await g.locator('dialog button:has-text("下へ")').count(); await g.click('dialog button:has-text("上へ")'); await g.waitForTimeout(400); const up = await names()
    await g.click('[aria-label="betaの操作"]'); await g.click('dialog button:has-text("下へ")'); await g.waitForTimeout(400)
    check('a Project moves past a hidden one', up === 'beta,alpha' && await names() === 'alpha,beta' && !down, `${up} ${await names()}`)
    // A queued message goes back into the box to be edited.
    await g.click('#list .row:has-text("ママレードの話")'); await g.click('#talk'); await g.click('#panel nav [aria-label="予約"]')
    const repeating = g.locator('.later select[aria-label="繰り返し"]')
    check('repeat is hidden without a time', !await repeating.isVisible())
    await g.selectOption('.later select[aria-label="送る時"]', 'at')
    check('a timed message can repeat', await repeating.isVisible() && (await repeating.locator('option').allTextContents()).join() === '1 回,毎日,平日,毎週')
    await g.fill('.later textarea', '明日の話'); await g.selectOption('.later select[aria-label="送る時"]', 'at'); await g.fill('.later input', new Date(Date.now() + 86400000 - new Date().getTimezoneOffset() * 60000).toISOString().slice(0, 16)); const at = await g.inputValue('.later input'); await g.click('.later .go'); await g.waitForSelector('.job')
    check('a queued message is marked, in the list and above', await g.locator('#open .row:has-text("ママレードの話") .due').count() === 1 && /\d/.test(await g.innerText('#queued')), await g.getAttribute('#queued', 'title')); await g.screenshot({ path: path.join(out, 'queued.png') })
    await g.fill('.later textarea', '書きかけ'); await g.click('#open .row:has-text("シェル")'); await g.click('.job [aria-label="取り消して編集"]'); await g.waitForFunction(() => !document.querySelector('.job'))
    check('taking back a queued message puts it in the box', await g.inputValue('.later textarea') === '書きかけ\n明日の話' && await g.inputValue('.later input') === at && await g.inputValue('.later select[aria-label="送る時"]') === 'at', await g.inputValue('.later textarea'))
    // Sent now, or made to go now, it says how it gets there. Nothing goes: its time is far off, or it is held here.
    await g.selectOption('.later select[aria-label="送る時"]', 'at'); await g.fill('.later input', at); await g.fill('.later textarea', '急がない'); await g.click('.later .go'); await g.waitForSelector('.job')
    const hurried = []; await g.route('**/api/do', r => { hurried.push(r.request().postDataJSON()); r.fulfill({ status: 204 }) })
    await g.click('.job [aria-label="すぐ送る"]'); await g.fill('.later textarea', '急ぎ'); await g.selectOption('.later select[aria-label="送る時"]', 'soon'); await g.click('.later .go'); await g.waitForFunction(() => !document.querySelector('.later textarea').value)
    check('a message can go now, also one that waits', hurried[0].do === 'hurry' && hurried[0].n > 0 && hurried[1].do === 'queue' && hurried[1].now === true && hurried[1].at === null, JSON.stringify(hurried)); await g.unroute('**/api/do')
    await g.screenshot({ path: path.join(out, 'queue.png') }); await g.click('.job [aria-label="取り消して編集"]'); await g.waitForFunction(() => !document.querySelector('.job')); await g.fill('.later textarea', ''); await g.click('#panel nav [aria-label="閉じる"]')
    // Sessions agents asked for and that wait for a place: put into the state on its way here.
    { const q = await ctx.newPage(), sent = []; watch(q)
      await q.routeWebSocket('**/live', w => { const s = w.connectToServer(); s.onMessage(m => { const o = JSON.parse(m); o.wishes = [{ n: 901, project: o.projects[0].id, kind: 'claude', task: '一つ目の依頼', by: o.sessions[0].id, starting: true }, { n: 902, project: o.projects[1].id, kind: 'codex', task: '二つ目の依頼', by: 999, starting: false }]; o.gone = [{ n: 903, session: o.sessions[0].id, text: '利用者の予約', at: null, by: null, who: '#7 調べもの', when: 1 }]; w.send(JSON.stringify(o)) }) })
      await q.route('**/api/do', r => { sent.push(r.request().postDataJSON()); r.fulfill({ status: 204 }) })
      await q.goto(new URL(link).origin); await q.click('#open .row:has-text("開始待ち 2件")'); await q.waitForSelector('.job')
      const rows = await q.locator('.job').allInnerTexts(), gone = rows.pop()
      check('what an agent cancelled is shown, with who did', /#7 調べもの が取り消しました[^]*利用者の予約/.test(gone) && await q.locator('#open .row:has-text("取り消された予約 1件")').count() === 1, gone)
      check('sessions that wait to start are counted and listed in order', rows.length === 2 && /1番目 · alpha · Claude · 始めています/.test(rows[0]) && /2番目 · beta · Codex（#999 から）[^]*二つ目の依頼/.test(rows[1]), JSON.stringify(rows))
      await q.screenshot({ path: path.join(out, 'wishes.png') }); await q.click('.job [aria-label="開始を取り消す"]'); await q.waitForTimeout(200)
      check('one can be cancelled until it starts', await q.locator('[aria-label="開始を取り消す"]').count() === 1 && JSON.stringify(sent) === '[{"do":"dismiss","n":902}]', JSON.stringify(sent))
      await q.click('.job [aria-label="確認した"]'); await q.click('.job [aria-label="元に戻す"]'); await q.waitForTimeout(200); check('and is put back, or cleared away', JSON.stringify(sent.slice(1)) === '[{"do":"forget","n":903},{"do":"restore","n":903}]', JSON.stringify(sent))
      await q.setViewportSize({ width: 390, height: 780 }); await q.click('#panel nav [aria-label="閉じる"]'); await q.click('#menu'); await q.waitForTimeout(400); await q.screenshot({ path: path.join(out, 'wishes-phone.png') }); await q.close() }
    // Taken back without the box, and put back again.
    await g.click('#talk'); await g.click('#panel nav [aria-label="予約"]'); await g.selectOption('.later select[aria-label="送る時"]', 'at'); await g.fill('.later input', at); await g.fill('.later textarea', 'やめる予約'); await g.click('.later .go'); await g.waitForSelector('.job')
    await g.click('.job [aria-label="取り消す"]'); await g.waitForSelector('.job [aria-label="元に戻す"]')
    const left = [await g.inputValue('.later textarea'), await g.locator('.job').count(), await g.locator('#open .due').count(), await g.locator('#open .row:has-text("取り消された予約")').count()]
    await g.screenshot({ path: path.join(out, 'cancelled.png') }); await g.click('.job [aria-label="元に戻す"]'); await g.waitForSelector('.job [aria-label="取り消す"]')
    check('a message can be cancelled without editing, and put back', left.join() === ',1,0,0' && await g.locator('.job').count() === 1 && await g.locator('.job [aria-label="元に戻す"]').count() === 0, left)
    await g.click('.job [aria-label="取り消して編集"]'); await g.waitForFunction(() => !document.querySelector('.job')); await g.fill('.later textarea', ''); await g.click('#panel nav [aria-label="閉じる"]')
    check('icons are named anew', await g.evaluate(async () => { const h = document.querySelector('[rel=apple-touch-icon]').getAttribute('href'), r = await fetch(h); return h.includes('?') && r.ok && r.headers.get('cache-control') === 'no-cache' }))
    // Opened afresh, with two shells side by side: the conversation comes into view.
    await g.evaluate(() => { const s = [...document.querySelectorAll('#open .row')].find(x => x.textContent.includes('シェル')); s.click() }); await g.waitForTimeout(300); await g.reload(); await g.waitForSelector('.pane.on .say')
    check('it opens at the last to answer', (await g.innerText('.pane.on')).includes('MARMALADE') && await g.locator('.pane').count() === 2); await unfold()
    const cli = path.join(home, '.gemini/antigravity-cli'); await api('/s', { kind: 'agy', cwd: roots[1], conversation: `${app}1`, title: 'x', anyway: true }).then(async ([st, t]) => { if (st === 200) await api(`/s/${JSON.parse(t).id}/close`, {}) })
    check('opening one of the app gives the CLI a copy', fs.existsSync(path.join(cli, `conversations/${app}1.db`)) && fs.existsSync(path.join(cli, `brain/${app}1/.system_generated`)) && !fs.existsSync(path.join(cli, `brain/${app}1/scratch`)) && fs.existsSync(path.join(home, store(`conversations/${app}1.db`))))
    check('every picture button has a name', await g.evaluate(() => [...document.querySelectorAll('button')].every(b => b.innerText.trim() || b.ariaLabel)))
    check('every picture exists', await g.evaluate(() => [...document.querySelectorAll('use')].every(u => document.querySelector(u.getAttribute('href')))))

    const pc = await browser.newContext({ viewport: { width: 390, height: 844 }, hasTouch: true, isMobile: true, storageState: await ctx.storageState() }), p = await pc.newPage()
    watch(p)
    await p.goto(link); await p.waitForSelector('.pane')
    check('a phone shows one', await p.locator('.pane').count() === 1)
    check('nothing overflows', await p.evaluate(() => document.documentElement.scrollWidth <= innerWidth && document.body.scrollHeight <= innerHeight))
    await p.screenshot({ path: path.join(out, 'phone.png') })
    await p.tap('#menu'); await p.waitForTimeout(400); await p.screenshot({ path: path.join(out, 'phone-list.png') })
    await p.tap('.row >> nth=0'); await p.fill('#text', '書きかけ'); await p.tap('#menu'); await p.waitForTimeout(300); await p.tap('.row >> nth=1'); await p.waitForTimeout(500)
    check('a draft belongs to its session', await p.inputValue('#text') === '')
    await p.tap('#menu'); await p.waitForTimeout(300); await p.tap('.row >> nth=0'); await p.waitForTimeout(500)
    check('and waits there', await p.inputValue('#text') === '書きかけ')
    // A finger on the terminal scrolls and never brings up the keyboard.
    await p.evaluate(() => { const s = [...document.querySelectorAll('#open .row')].find(x => x.textContent.includes('alpha') && x.textContent.includes('シェル')); s.click() }); await p.waitForSelector('.pane .xterm-rows')
    await p.fill('#text', "1..200 | % { \"line $_\" }"); await p.tap('#send button:not([type=button])'); await p.waitForFunction(() => document.querySelector('.xterm-rows').textContent.includes('line 200'), null, { timeout: 9000 })
    const box = await p.locator('.pane .term').boundingBox(), cdp = await pc.newCDPSession(p), finger = (type, y) => cdp.send('Input.dispatchTouchEvent', { type, touchPoints: type === 'touchEnd' ? [] : [{ x: 150, y }] }), shows = () => p.evaluate(() => document.querySelector('.xterm-rows').textContent)
    await p.tap('#text'); for (const y of [40, 200, 350]) await p.touchscreen.tap(150, box.y + y)
    check('a tap on the terminal brings up no keyboard', await p.evaluate(() => !document.activeElement?.matches('input,textarea')))
    await finger('touchStart', box.y + 60); for (let y = 90; y <= 390; y += 30) { await finger('touchMove', box.y + y); await p.waitForTimeout(16) } await p.waitForTimeout(150); await finger('touchEnd'); await p.waitForTimeout(500)
    const back = await shows(); check('a drag scrolls back', !back.includes('line 200') && /line 1[5-9]\d/.test(back), back.trim().slice(0, 30))
    // Read back, it stays there whatever comes, and what is sent is seen.
    await p.fill('#text', 'sleep 2; "CAME " + "LATER"'); await p.tap('#send button:not([type=button])'); await p.waitForTimeout(600)
    await finger('touchStart', box.y + 60); for (let y = 90; y <= 390; y += 30) { await finger('touchMove', box.y + y); await p.waitForTimeout(16) } await p.waitForTimeout(150); await finger('touchEnd'); await p.waitForTimeout(300)
    const still = await shows(); await p.waitForTimeout(3000); check('new output does not move what is read', still === await shows() && !still.includes('CAME LATER'), still.trim().slice(0, 30))
    await p.fill('#text', '"SENT " + "NOW"'); await p.tap('#send button:not([type=button])'); await p.waitForTimeout(1500); const end = await shows(); check('sending goes back to the end', end.includes('CAME LATER') && end.includes('SENT NOW'), end.trim().slice(-60))
    // One with a screen of its own, which asks for the mouse, gets a wheel and no clicks.
    fs.writeFileSync(path.join(tmp, 'mouse.cjs'), `process.stdin.setRawMode(true); process.stdout.write('\\x1b[?1049h\\x1b[?1000h\\x1b[?1006hOWN'); let up = 0, other = 0; process.stdin.on('data', d => { for (const m of String(d).matchAll(/\\x1b\\[<(\\d+);/g)) m[1] === '64' ? up++ : other++; process.stdout.write('\\x1b[H\\x1b[2JOWN up' + up + ' other' + other + ' ') }); setTimeout(() => { process.stdout.write('\\x1b[?1000l\\x1b[?1049l'); process.exit() }, 6000)`)
    await p.fill('#text', `node "${path.join(tmp, 'mouse.cjs')}"`); await p.tap('#send button:not([type=button])'); await p.waitForFunction(() => document.querySelector('.xterm-rows').textContent.startsWith('OWN'), null, { timeout: 9000 })
    await p.touchscreen.tap(150, box.y + 100); await finger('touchStart', box.y + 60); for (let y = 90; y <= 390; y += 30) { await finger('touchMove', box.y + y); await p.waitForTimeout(16) } await p.waitForTimeout(150); await finger('touchEnd'); await p.waitForTimeout(600)
    const own = await shows(); check('a program of its own screen gets it as a wheel', +own.match(/up(\d+)/)?.[1] >= 10 && own.includes('other0'), own.trim().slice(0, 40)); await p.waitForTimeout(5000)
    // The output that held its modes may have been dropped by the time a phone comes back. A core with a short history.
    {
    const small = spawn(exe, ['--tray', '0', '--port', '18815', '--ring-kb', '32', '--data', path.join(tmp, 'small')], { env }), at = await new Promise(r => small.stdout.once('data', b => r(String(b).trim())))
    try {
      fs.writeFileSync(path.join(tmp, 'much.cjs'), `process.stdin.setRawMode(true); process.stdout.write('\\x1b[?1049h\\x1b[?1000h\\x1b[?1006h'); let n = 0, up = 0
        const draw = w => process.stdout.write('\\x1b[H' + Array.from({ length: 30 }, (_, i) => (w + ' up' + up + ' ' + i + ' ' + Math.random().toString(36).repeat(2)).slice(0, 40).padEnd(40) + '\\r\\n').join(''))
        const t = setInterval(() => { draw(++n < 120 ? 'BUSY' : 'DONE'); if (n >= 120) clearInterval(t) }, 20)
        process.stdin.on('data', d => { if (String(d)[0] === 'q') { process.stdout.write('\\x1b[?1006l\\x1b[?1000l\\x1b[?1049l'); process.exit() } up += (String(d).match(/\\x1b\\[<64;/g) ?? []).length; if (n >= 120) draw('DONE') })`)
      const c = await browser.newContext({ viewport: { width: 390, height: 844 }, hasTouch: true, isMobile: true }), h = await c.newPage(), got = []; watch(h)
      h.on('websocket', w => /\/ws\//.test(w.url()) && w.on('framereceived', f => typeof f.payload !== 'string' && got.push(f.payload)))
      await c.request.get(at); await c.request.post(new URL('/api/do', at).href, { headers: { Origin: new URL(at).origin }, data: { do: 'import', closed: [], sessions: [], quota } })
      await h.goto(at); await h.evaluate(cwd => fetch('/api/s', { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ kind: 'shell', cwd }) }), roots[0]); await h.reload(); await h.waitForSelector('.pane .xterm-rows'); await h.waitForTimeout(1500)
      const type = async t => { await h.fill('#text', t); await h.tap('#send button:not([type=button])') }, has = t => h.waitForFunction(t => document.querySelector('.xterm-rows')?.textContent.includes(t), t, { timeout: 15000 })
      const again = async () => { got.length = 0; await h.reload(); await h.waitForSelector('.pane .xterm-rows'); await h.waitForTimeout(1200); return String(got.reduce((a, b) => b.length > a.length ? b : a, Buffer.alloc(0))) }
      await type(`node "${path.join(tmp, 'much.cjs')}"`); await has('DONE'); const first = await again(), box = await h.locator('.pane .term').boundingBox(), cdp = await c.newCDPSession(h)
      const finger = (type, y) => cdp.send('Input.dispatchTouchEvent', { type, touchPoints: type === 'touchEnd' ? [] : [{ x: 150, y }] })
      await finger('touchStart', box.y + 60); for (let y = 90; y <= 390; y += 30) { await finger('touchMove', box.y + y); await h.waitForTimeout(16) } await h.waitForTimeout(150); await finger('touchEnd'); await h.waitForTimeout(600)
      const up = +(await h.textContent('.xterm-rows')).match(/up(\d+)/)?.[1]; check('it still scrolls after coming back to a long output', up >= 10 && first.startsWith('\x1b[?1049h\x1b[?1000h'), `${up} ${JSON.stringify(first.slice(0, 30))}`)
      await type('q'); await h.waitForTimeout(800); await type('1..9000 | % { "line $_" }; "THE " + "END"'); await has('THE END'); const then = await again()
      check('and what has ended is not brought back', !/\x1b\[\?(1049|1000|1006)h/.test(then) && then.includes('line 8999'), JSON.stringify(then.slice(0, 30))); await c.close()
    } finally { small.kill() } }
    // Every key of a PC, each sent by itself, on the narrowest and a common phone.
    {
    const asked = []; ctx.on('request', r => asked.push(r.url()))
    for (const width of [360, 390]) {
      const c = await browser.newContext({ viewport: { width, height: 640 }, hasTouch: true, isMobile: true, storageState: await ctx.storageState() }), h = await c.newPage(), got = [], loaded = []; watch(h)
      h.on('request', r => loaded.push(endpoint(r))); h.on('websocket', w => /\/ws\//.test(w.url()) && w.on('framesent', f => typeof f.payload !== 'string' && got.push(f.payload.toString('latin1'))))
      await h.goto(link); await h.waitForSelector('.pane'); await h.evaluate(() => { const s = [...document.querySelectorAll('#open .row')].find(x => x.textContent.includes('alpha') && x.textContent.includes('シェル')); s.click() }); await h.waitForSelector('.pane .xterm-rows'); await h.waitForTimeout(800)
      const more = h.locator('#keys [aria-label="その他のキー"]'), box = await more.boundingBox()
      check(`${width}: the way to all keys is in view, and nothing of them loaded`, box.x >= 0 && box.x + box.width <= width && box.height >= 44 && !loaded.includes('/keys.js') && await h.locator('#kbd').count() === 0); await h.screenshot({ path: path.join(out, `keys-${width}-closed.png`) })
      // All of them in view at once, in this order, none over another.
      const row = await h.evaluate(() => { const all = [...document.querySelectorAll('#keys button')]; return { names: all.map(b => b.ariaLabel).join(), tall: document.querySelector('#keys').offsetHeight, wide: Math.min(...all.map(b => b.offsetWidth)),
        bad: all.filter((b, i) => { const r = b.getBoundingClientRect(), y = r.y + r.height / 2; return r.height < 44 || r.x < 0 || r.right > innerWidth || i && r.x < all[i - 1].getBoundingClientRect().right || [r.x + 2, r.x + r.width / 2, r.right - 2].some(x => document.elementFromPoint(x, y)?.closest('button') !== b) }).map(b => b.ariaLabel) } })
      check(`${width}: the row holds the common keys, all in view`, row.names === '最後の回答をコピー,左,上,下,右,ペースト,1文字消す,その他のキー' && !row.bad.length && row.wide >= 39 && row.tall === 52, JSON.stringify(row))
      const hit = async n => { got.length = 0; await h.tap(`#keys [aria-label="${n}"]`); await h.waitForTimeout(150); return got.splice(0).join('|') }
      check('and each sends its own', [await hit('左'), await hit('上'), await hit('下'), await hit('右'), await hit('1文字消す')].join() === '\x1b[D,\x1b[A,\x1b[B,\x1b[C,\x7f')
      // A paste goes into the draft where the caret is, a picture as its button sends it.
      await c.grantPermissions(['clipboard-read', 'clipboard-write'], { origin: new URL(link).origin })
      const clip = t => h.evaluate(t => navigator.clipboard.writeText(t), t), put = (v, a, b) => h.evaluate(([v, a, b]) => { const t = document.querySelector('#text'); t.value = v; t.oninput(); t.focus(); t.setSelectionRange(a, b) }, [v, a, b]), draft = () => h.inputValue('#text')
      await clip('貼る\n文'); await put('前後', 1, 1); const sent = await hit('ペースト'); await h.waitForTimeout(200); const between = await draft(); await put('前xx後', 1, 3); await hit('ペースト'); await h.waitForTimeout(200)
      check('a paste goes in at the caret, and over what is chosen', between === '前貼る\n文後' && await draft() === between && sent === '' && await h.evaluate(() => Object.entries(localStorage).some(([k, v]) => k.startsWith('draft') && v === '前貼る\n文後')), between)
      await h.evaluate(async () => { const a = document.createElement('canvas'); a.width = a.height = 4; a.getContext('2d').fillRect(0, 0, 4, 4); const b = await new Promise(r => a.toBlob(r)); await navigator.clipboard.write([new ClipboardItem({ 'image/png': b })]) })
      await put('', 0, 0); await hit('ペースト'); check('and a picture as a file', await h.waitForFunction(() => /^".*pictures.*\.png" $/.test(document.querySelector('#text').value), null, { timeout: 5000 }).then(() => true, () => false), await draft())
      await clip(''); await put('', 0, 0); await hit('ペースト'); await h.waitForTimeout(300); const none = await h.textContent('#msg'); await h.evaluate(() => { navigator.clipboard.read = () => Promise.reject(Error('NO')) }); await hit('ペースト'); await h.waitForTimeout(200)
      check('with nothing to paste, or no leave to, it says so', none.includes('ありません') && (await h.textContent('#msg')).includes('NO') && await draft() === '', none)
      got.length = 0; await h.tap('#send button:not([type=button])'); await h.waitForTimeout(200); check('sending nothing is Enter', got.splice(0).join('|') === '\r'); await h.waitForFunction(() => !document.querySelector('#msg').textContent, null, { timeout: 9000 })
      await h.fill('#text', '書きかけ'); await more.tap(); await h.waitForSelector('#kbd >> visible=true'); await h.waitForTimeout(400); got.length = 0
      const tap = k => h.tap(`#kbd [data-key=${JSON.stringify(k)}]`), sends = async (...k) => { for (const x of k) await tap(x); return got.splice(0).join('|') }
      const sizes = await h.$$eval('#kbd button', b => b.map(x => [x.offsetWidth, x.offsetHeight, x.scrollWidth > x.offsetWidth, x.getBoundingClientRect().right])), term = await h.locator('.pane .term').boundingBox()
      check(`${width}: each can be hit, and the terminal stays in view`, sizes.every(([w, y, over, right]) => w >= 30 && y >= 44 && !over && right <= width) && term.height >= 270 && await h.evaluate(() => document.documentElement.scrollWidth <= innerWidth && document.body.scrollHeight <= innerHeight) && !await h.locator('#send').isVisible() && !await h.locator('#keys').isVisible(), `${Math.min(...sizes.map(s => s[0]))} × ${Math.min(...sizes.map(s => s[1]))}, ${term.height}`)
      await h.screenshot({ path: path.join(out, `keys-${width}.png`) }); await tap('Shift'); await h.screenshot({ path: path.join(out, `keys-${width}-shift.png`) }); await tap('Shift'); await tap('Fn'); await h.screenshot({ path: path.join(out, `keys-${width}-fn.png`) })
      check(`${width}: so do the names under Fn`, await h.$$eval('#kbd button', b => b.every(x => x.scrollWidth <= x.offsetWidth))); await tap('Fn')
      if (width === 390) { await h.setViewportSize({ width: 740, height: 360 }); await h.waitForTimeout(300); await h.screenshot({ path: path.join(out, 'keys-wide.png') }); check('on its side a phone still shows the terminal', (await h.locator('.pane .term').boundingBox()).height >= 80); await c.close(); continue }
      const want = async (what, k, bytes) => { const r = await sends(...k); check(`keys: ${what}`, r === bytes, JSON.stringify(r)) }
      await want('1 and 2, with nothing after them', ['1!', '2"'], '1|2')
      await want('every letter', [...'qwertyuiopasdfghjklzxcvbnm'], [...'qwertyuiopasdfghjklzxcvbnm'].join('|'))
      await want('digits and signs', ['3#', '4$', '5%', '6&', "7'", '8(', '9)', '0', '-=', '^~', '\\|', '@`', '[{', ']}', ':*', '_', ';+', ',<', '.>', '/?', ' '], [...'34567890-^\\@[]:_;,./ '].join('|'))
      const upper = []; for (const k of ['1!', '2"', '3#', '4$', '5%', '6&', "7'", '8(', '9)', '-=', '^~', '\\|', '@`', '[{', ']}', ':*', ';+', ',<', '.>', '/?', 'a']) upper.push(await sends('Shift', k)); check('keys: Shift makes the other sign', upper.join('') === '!"#$%&\'()=~|`{}*+<>?A', upper.join(''))
      await want('Shift is for one key only', ['Shift', 'a', 'a'], 'A|a')
      await want('Esc, Tab, Enter, Backspace', ['Esc', 'Tab', 'Enter', 'Backspace'], '\x1b|\t|\r|\x7f')
      await want('back with Tab, a new line with Enter', ['Shift', 'Tab', 'Shift', 'Enter'], '\x1b[Z|\x1b\r')
      await want('arrows', ['ArrowLeft', 'ArrowUp', 'ArrowDown', 'ArrowRight'], '\x1b[D|\x1b[A|\x1b[B|\x1b[C')
      const fn = []; for (const k of ['ArrowLeft', 'ArrowRight', 'ArrowUp', 'ArrowDown', 'Backspace']) fn.push(await sends('Fn', k)); check('keys: Home, End, the pages and Delete', fn.join('|') === '\x1b[H|\x1b[F|\x1b[5~|\x1b[6~|\x1b[3~', JSON.stringify(fn))
      const f = []; for (const k of ['1!', '2"', '3#', '4$', '5%', '6&', "7'", '8(', '9)', '0', '-=', '^~']) f.push(await sends('Fn', k)); check('keys: F1 to F12', f.join('|') === ['OP', 'OQ', 'OR', 'OS', '[15~', '[17~', '[18~', '[19~', '[20~', '[21~', '[23~', '[24~'].map(x => '\x1b' + x).join('|'), JSON.stringify(f))
      await want('Ctrl', ['Ctrl', 'r', 'Ctrl', '[{', 'Ctrl', ' ', 'Ctrl', '_', 'c'], '\x12|\x1b|\0|\x1f|c')
      await want('Alt', ['Alt', 'b', 'Alt', 'Enter'], '\x1bb|\x1b\r')
      await want('several at once', ['Ctrl', 'ArrowRight', 'Ctrl', 'Shift', 'ArrowUp', 'Ctrl', 'Alt', 'x', 'Shift', 'Fn', '5%'], '\x1b[1;5C|\x1b[1;6A|\x1b\x18|\x1b[15;2~')
      await want('one held is let go by a second press', ['Ctrl', 'Ctrl', 'a'], 'a')
      await want('and it arrives', ['Ctrl', 'c', ...'echo', ' ', ...'key', '-=', '4$', '2"', 'Enter'], '\x03|e|c|h|o| |k|e|y|-|4|2|\r')
      check('keys: in the shell', await h.waitForFunction(() => (document.querySelector('.xterm-rows').textContent.match(/key-42/g) ?? []).length >= 2, null, { timeout: 5000 }).then(() => true, () => false)); got.length = 0
      // By a reader, which clicks and does not touch.
      await h.evaluate(() => document.querySelector('#kbd [data-key="1!"]').click()); check('keys: a reader can press one', got.splice(0).join() === '1'); await sends('Backspace')
      // Clicks of overlapping touches, however late and in whatever order; and none that never came is held against a reader.
      const events = list => h.evaluate(async l => { for (const [t, k] of l) if (t === 'wait') await new Promise(r => setTimeout(r, k)); else document.querySelector(`#kbd [data-key=${JSON.stringify(k)}]`).dispatchEvent(new PointerEvent(t, { bubbles: true, pointerType: 'touch' })) }, list).then(() => got.splice(0).join('|'))
      const down = k => ['pointerdown', k], up = k => ['pointerup', k], click = k => ['click', k], wait = n => ['wait', n], once = async (what, list, bytes) => { const r = await events(list); check(`keys: ${what}`, r === bytes, JSON.stringify(r)) }
      await once('two thumbs that overlap send each once', [down('a'), down('l'), up('a'), up('l'), click('a'), click('l')], 'a|l')
      await once('and so in the other order', [down('a'), down('l'), up('l'), up('a'), click('l'), click('a')], 'a|l')
      await once('one key twice, its clicks after both', [down('a'), up('a'), down('a'), up('a'), click('a'), click('a')], 'a|a')
      await once('a long press sends one', [down('1!'), wait(900), up('1!'), click('1!')], '1')
      await once('a click that never came costs a reader none', [down('a'), up('a'), wait(800), click('a'), click('a')], 'a|a|a')
      await sends('Ctrl', 'c')
      await h.evaluate(() => { [...document.querySelectorAll('.project button')].find(x => x.textContent === 'alpha').click(); [...document.querySelectorAll('#list > .row')].find(x => x.textContent.includes('ママレード')).click() }); await h.waitForSelector('.pane .bird'); await h.waitForTimeout(200)
      await want('nothing is sent to one that sleeps', ['1!', 'Enter'], ''); check('and it says so', (await h.innerText('#msg')) !== '', await h.innerText('#msg')); await h.screenshot({ path: path.join(out, 'keys-asleep.png') })
      await h.evaluate(() => { const s = [...document.querySelectorAll('#open .row')].find(x => x.textContent.includes('alpha') && x.textContent.includes('シェル')); s.click() }); await h.waitForTimeout(500)
      await tap('Close'); check('closing it brings back the draft', !await h.locator('#kbd').isVisible() && await h.inputValue('#text') === '書きかけ' && await more.isVisible())
      await more.tap(); check('and it opens again, letting go of what was held', await h.locator('#kbd').isVisible() && await h.locator('#kbd [aria-pressed=true]').count() === 0 && loaded.filter(p => p === '/keys.js').length === 1); await c.close()
    }
    check('a PC never loads them, and has no row of keys', !asked.some(u => u.endsWith('/keys.js')) && !await g.locator('#keys').isVisible()) }
    // A message to one that sleeps goes by the queue, which wakes it.
    const sent = []; await p.route('**/api/do', r => { sent.push(r.request().postDataJSON()); return r.fulfill({ status: 204 }) })
    await p.tap('#menu'); await p.waitForTimeout(300); await p.tap('.project button:has-text("alpha")'); await p.tap('#list .row:has-text("ママレードの話")'); await p.waitForSelector('.pane .say'); await p.screenshot({ path: path.join(out, 'phone-asleep.png') })
    await p.fill('#text', '続き'); await p.tap('#send button:not([type=button])'); await p.waitForTimeout(300)
    check('a message to a sleeping one is queued', sent.length === 1 && sent[0].do === 'queue' && sent[0].text === '続き' && await p.inputValue('#text') === '', JSON.stringify(sent))
    const small = await p.$$eval('button', b => b.filter(x => x.offsetParent && (x.offsetHeight < 44 || x.offsetWidth < 44)).map(x => x.textContent))
    check('every button is at least 44 px', !small.length, small.join())
    // One that is open, straight into the archive.
    const mine = '#list > .row:has-text("ママレードの話")', shelf = async () => { await g.click(mine, { button: 'right' }); await g.click('dialog[open] button:has-text("アーカイブ")') }
    await g.evaluate(async at => { const s = (await (await fetch('/api/s')).json()).find(s => s.title === 'ママレードの話'); await fetch('/api/do', { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ do: 'queue', id: s.id, text: 'あとで', at }) }) }, soon + 86400); await g.waitForSelector(mine + ' .due')
    await shelf(); check('archiving one with a queue asks first', (await g.innerText('dialog[open]')).includes('予約1件')); await g.click('dialog[open] .danger')
    await g.waitForFunction(() => ![...document.querySelectorAll('.row')].some(x => x.textContent.includes('ママレードの話')), null, { timeout: 5000 }).catch(() => {}); await g.waitForTimeout(500)
    await g.click('[aria-label="alphaの操作"]'); await g.click('dialog button:has-text("アーカイブ（1）")', { timeout: 5000 }).catch(() => {})
    check('an open one closes into the archive', await g.locator(mine).count() === 0 && await g.locator('.was:has-text("ママレードの話")').count() === 0 && (await g.innerText('dialog[open]')).includes('ママレードの話')); await g.keyboard.press('Escape')
    // Test a turn arriving at the end and while the same conversation is being read back.
    const thread = '00000000-0000-4000-8000-000000000083', title = '読んでいる会話'
    const record = '.claude/projects/' + enc(roots[0]) + '/' + thread + '.jsonl'
    put(record, Array.from({ length: 1000 }, (_, i) => said('assistant', [{ type: 'text', text: 'synthetic ' + i + ' ' + 'text '.repeat(150) }])))
    const publishAt = 2e9
    await api('/do', { do: 'import', closed: [], quota: {}, sessions: [{ kind: 'claude', id: thread, cwd: roots[0], title, named: true, at: publishAt }] })
    const reader = await ctx.newPage(); watch(reader)
    let lastState, socket, revision = publishAt, watched = thread
    const update = () => {
      const session = lastState.sessions.find(s => s.conversation === watched)
      if (session) Object.assign(session, { state: 'live', hosted: true, doing: 'working', answered: revision })
      socket.send(JSON.stringify(lastState))
    }
    await reader.routeWebSocket(/\/live$/, w => {
      socket = w
      w.connectToServer().onMessage(m => { lastState = JSON.parse(m); update() })
    })
    await reader.goto(link)
    await reader.click('#open .row:has-text("' + title + '")')
    await reader.evaluate(() => { localStorage.tab = '会話' })
    await reader.click('#talk')
    await reader.waitForSelector('#panel article:has-text("synthetic 999")')
    const nextTurn = answer => {
      fs.appendFileSync(path.join(home, record), JSON.stringify(said('assistant', [{ type: 'text', text: answer }])) + '\n')
      revision++; update()
    }
    nextTurn('NEWEST_A')
    await reader.waitForSelector('#panel article:has-text("NEWEST_A")')
    check('new turns are followed at the end', await reader.locator('#panel .body').evaluate(b => b.scrollHeight - b.scrollTop - b.clientHeight < 4))
    await previous(reader)
    const position = await reader.locator('#panel .body').evaluate(b => b.scrollTop), olderText = await firstArticle(reader)
    nextTurn('NEWEST_B')
    await reader.waitForTimeout(300)
    check('a new turn leaves the older page and reading position intact',
      await firstArticle(reader) === olderText && await reader.locator('#panel .body').evaluate(b => b.scrollTop) === position)
    await reader.click('#panel [aria-label="最新へ"]')
    await reader.waitForSelector('#panel article:has-text("NEWEST_B")')
    check('latest fetches turns that arrived while reading back', (await reader.locator('#panel .talk article').count()) <= 500)
    // In a conversation too short to scroll, so nothing else asks again.
    const brief = '00000000-0000-4000-8000-000000000084', briefly = '短い会話', short = '.claude/projects/' + enc(roots[0]) + '/' + brief + '.jsonl'
    put(short, [said('assistant', [{ type: 'text', text: 'SHORT_0' }])])
    await api('/do', { do: 'import', closed: [], quota: {}, sessions: [{ kind: 'claude', id: brief, cwd: roots[0], title: briefly, named: true, at: publishAt }] })
    watched = brief
    await reader.click('#open .row:has-text("' + briefly + '")')
    await reader.waitForSelector('#panel article:has-text("SHORT_0")')
    const say = text => { fs.appendFileSync(path.join(home, short), JSON.stringify(said('assistant', [{ type: 'text', text }])) + '\n'); revision++; update() }
    let held
    await reader.route('**/api/talk?*', async route => {
      const response = await route.fetch()
      if (!held) { held = true; say('SHORT_2'); await reader.waitForTimeout(500) }
      await route.fulfill({ response })
    })
    say('SHORT_1')
    check('a turn that ends while another is being read is shown too', await reader.waitForSelector('#panel article:has-text("SHORT_2")', { timeout: 4000 }).then(() => true, () => false))
    await reader.close()
    check('no page errors', !errors.length, errors.join(' | '))
    await g.evaluate(() => { document.querySelectorAll('.term').length })
  } catch (e) {
    onFailure(clean(e.stack ?? String(e)))
    throw e
  } finally {
    try {
      if (firstFailure) {
        fs.mkdirSync(out, { recursive: true })
        const data = await firstFailure
        const report = JSON.stringify({ failures, ...data }, null, 2)
        fs.writeFileSync(path.join(out, 'failure.json'), report + '\n')
      }
    } catch (e) { console.error('could not write test diagnostics:', clean(e.message)) }
    finally { await browser?.close(); core.kill() }
  }
  process.exit(bad ? 1 : 0)
})().catch(e => { console.log(clean(e.stack ?? String(e))); process.exit(1) })
