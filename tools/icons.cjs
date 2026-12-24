// Draws every icon file from assets/icon.svg. NODE_PATH must reach playwright-core.
const { chromium } = require('playwright-core'), fs = require('fs'), path = require('path')
const dir = path.join(__dirname, '../assets'), svg = fs.readFileSync(path.join(dir, 'icon.svg'), 'utf8')
const round = svg.replace('id="ground"', 'id="ground" rx="112"')
// A phone may cut a circle out of it: everything stays within the middle 80%.
const phone = svg.replace('id="bird"', 'id="bird" transform="translate(61 50) scale(.78)"')
// Under 24 px the eye is only a smudge: leave it out and thicken the wing and the perch.
const tiny = round.replace(/<path id="eye".*/, '').replace('stroke-width="44"', 'stroke-width="58"').replace('height="48"', 'height="64"')
;(async () => {
  const b = await chromium.launch({ channel: 'msedge' }), g = await b.newPage()
  const draw = async (s, n) => {
    await g.setViewportSize({ width: n, height: n })
    await g.setContent(`<style>body{margin:0;background:none}svg{display:block;width:${n}px;height:${n}px}</style>${s}`)
    return g.screenshot({ omitBackground: true })
  }
  // Phones cut the corners themselves; Windows and browser tabs do not.
  for (const n of [180, 192, 512]) fs.writeFileSync(path.join(dir, `icon-${n}.png`), await draw(phone, n))
  const sizes = [16, 20, 24, 32, 48, 64, 256], png = []
  for (const n of sizes) png.push(await draw(n < 24 ? tiny : round, n))
  fs.writeFileSync(path.join(dir, 'icon-win.png'), png.at(-1))
  fs.writeFileSync(path.join(dir, 'icon-tab.png'), png[4])
  const head = Buffer.alloc(6 + 16 * sizes.length); head.writeUInt16LE(1, 2); head.writeUInt16LE(sizes.length, 4)
  let at = head.length
  sizes.forEach((n, i) => { const o = 6 + 16 * i; head[o] = head[o + 1] = n % 256; head.writeUInt16LE(1, o + 4); head.writeUInt16LE(32, o + 6); head.writeUInt32LE(png[i].length, o + 8); head.writeUInt32LE(at, o + 12); at += png[i].length })
  fs.writeFileSync(path.join(dir, 'icon.ico'), Buffer.concat([head, ...png]))
  await g.setViewportSize({ width: 700, height: 300 })
  await g.setContent(`<body style="margin:0;background:#888;display:flex;gap:16px;align-items:center">${[256, 128, 64, 32, 20, 16].map(n => (n < 24 ? tiny : round).replace('<svg', `<svg width=${n} height=${n}`)).join('')}`)
  if (process.argv[2]) await g.screenshot({ path: process.argv[2] })
  await b.close()
})()
