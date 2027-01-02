// Resolve the optional test dependency before preparing any fixtures.
try {
  require.resolve('playwright-core')
} catch (e) {
  if (e.code !== 'MODULE_NOT_FOUND') throw e
  console.error('playwright-core was not found. Install it and set NODE_PATH as shown in docs/DEVELOPMENT.md (画面の検査).')
  process.exit(1)
}
module.exports = require('playwright-core')
