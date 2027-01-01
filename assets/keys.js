// The keys of a PC, for a phone. Loaded when first opened. Each key goes to the terminal
// by itself, at once; Ctrl, Alt, Shift and Fn wait for the next one.
const ESC = '\x1b'
// Each row begins with the key that begins it on a PC. The second letter is what Shift
// makes of the first, on a Japanese keyboard.
const ROWS = [
  ['Esc', '1!', '2"', '3#', '4$', '5%', '6&', "7'", '8(', '9)', '0'],
  ['Tab', ...'qwertyuiop'],
  ['Ctrl', ...'asdfghjkl', ';+'],
  ['Shift', ...'zxcvbnm', ',<', '.>', '/?'],
  ['Fn', 'Alt', '-=', '^~', '\\|', '@`', '[{', ']}', ':*', '_', 'Backspace'],
  ['Close', ' ', 'ArrowLeft', 'ArrowUp', 'ArrowDown', 'ArrowRight', 'Enter'],
]
const HELD = ['Ctrl', 'Alt', 'Shift', 'Fn']
// As on the small keyboard of a laptop.
const FN = { ...Object.fromEntries([...'1234567890-^'].map((c, i) => [c, `F${i + 1}`])), ArrowLeft: 'Home', ArrowRight: 'End', ArrowUp: 'PageUp', ArrowDown: 'PageDown', Backspace: 'Delete' }
const FACE = { Shift: '⇧', Backspace: '⌫', Enter: '⏎', ArrowLeft: '←', ArrowUp: '↑', ArrowDown: '↓', ArrowRight: '→', PageUp: 'PgUp', PageDown: 'PgDn', Delete: 'Del', ' ': '' }
const NAME = { ' ': 'スペース', Close: 'キーボードを閉じる', Backspace: '1文字消す', ArrowLeft: '左', ArrowUp: '上', ArrowDown: '下', ArrowRight: '右' }
// What a terminal sends: by a letter, or by a number and `~`.
const LETTER = { ArrowUp: 'A', ArrowDown: 'B', ArrowRight: 'C', ArrowLeft: 'D', Home: 'H', End: 'F', F1: 'P', F2: 'Q', F3: 'R', F4: 'S' }
const NUMBER = { Delete: 3, PageUp: 5, PageDown: 6, F5: 15, F6: 17, F7: 18, F8: 19, F9: 20, F10: 21, F11: 23, F12: 24 }

function code(key, { Ctrl, Alt, Shift }) {
  const m = 1 + Shift + 2 * Alt + 4 * Ctrl
  if (LETTER[key]) return m > 1 ? `${ESC}[1;${m}${LETTER[key]}` : (/^F/.test(key) ? `${ESC}O` : `${ESC}[`) + LETTER[key]
  if (NUMBER[key]) return `${ESC}[${NUMBER[key]}${m > 1 ? `;${m}` : ''}~`
  if (key === 'Tab') return Shift ? `${ESC}[Z` : (Alt ? ESC : '') + '\t'
  // Shift+Enter is a new line in the prompt, as from the keyboard of the PC.
  if (key === 'Enter') return (Alt || Shift ? ESC : '') + '\r'
  let c = key === 'Esc' ? ESC : key === 'Backspace' ? (Ctrl ? '\b' : '\x7f') : key
  if (Ctrl && c.length === 1) {
    if (/[@-_a-z]/.test(c)) c = String.fromCharCode(c.charCodeAt() & 31)
    else c = { ' ': '\0', '/': '\x1f', '?': '\x7f' }[c] ?? c
  }
  return (Alt ? ESC : '') + c
}

const STYLE = `
.phone #main.typing>#keys,.phone #main.typing>#send,#kbd{display:none}
.phone #main.typing>#kbd{display:grid;grid-template-columns:repeat(11,1fr);gap:3px 2px;padding:4px 3px;flex:none;touch-action:manipulation;user-select:none;-webkit-user-select:none;-webkit-touch-callout:none}
.phone #kbd button{min-width:0;min-height:44px;padding:0;display:grid;place-items:center;border:1px solid var(--line);background:var(--up);font:17px "Cascadia Mono",Menlo,monospace}
.phone #kbd button.word{font:10px system-ui,sans-serif;color:var(--dim)}.phone #kbd button:active{background:#2b5fa8}.phone #kbd [aria-pressed=true]{background:#2b5fa8!important;color:#fff!important}
#kbd [data-key=" "]{grid-column:span 4}#kbd [data-key=Enter]{grid-column:span 2}
@media(max-height:480px){.phone #kbd button{min-height:32px}}`

export default ({ $, el, icon, input }) => {
  const held = Object.fromEntries(HELD.map(k => [k, false]))
  // What a key is just now, under Shift or Fn.
  const now = k => held.Fn && FN[k[0]] || held.Fn && FN[k] || (k.length === 1 ? held.Shift ? k.toUpperCase() : k : k.length === 2 && k !== 'Fn' ? k[+held.Shift] : k)
  const all = ROWS.flat().map(k => [k, el('button', { type: 'button' }, k === 'Close' && icon('x'))])
  const box = el('div', { id: 'kbd', role: 'group', ariaLabel: 'キーボード' }, el('style', { textContent: STYLE }), ...all.map(([k, b]) => { b.dataset.key = k; return b }))
  const paint = () => {
    for (const [k, b] of all) {
      const n = now(k)
      if (k !== 'Close') b.textContent = FACE[n] ?? n
      b.className = b.textContent.length > 1 ? 'word' : ''; b.ariaLabel = NAME[n] ?? n
      if (HELD.includes(k)) b.setAttribute('aria-pressed', held[k])
    }
  }
  const press = k => {
    if (k === 'Close') return toggle()
    if (HELD.includes(k)) held[k] = !held[k]
    else if (input(code(now(k), held))) for (const h of HELD) held[h] = false
    paint()
  }
  const toggle = () => { for (const h of HELD) held[h] = false; paint(); $('main').classList.toggle('typing') }
  // On touch rather than on a click: two thumbs overlap, and then the second has none.
  // To close waits for the click, or that would land on what is beneath.
  const at = f => e => { const b = e.target.closest('button'); if (b) f(b, b.dataset.key) }, touched = new Map(), touch = b => touched.set(b, performance.now())
  box.onpointerdown = at((b, k) => { if (k !== 'Close') { touch(b); press(k) } })
  box.onpointerup = box.onpointercancel = at((b, k) => { if (k !== 'Close') touch(b) })
  // The clicks of touches may come late, in any order, or never. One long after any touch of its key is a reader's.
  box.onclick = at((b, k) => { if (!(performance.now() - touched.get(b) < 700)) press(k) })
  $('keys').after(box)
  return toggle
}
