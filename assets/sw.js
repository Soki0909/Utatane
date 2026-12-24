// Shows what the core sends. Whether to send at all was decided there.
addEventListener('install', () => skipWaiting())
addEventListener('activate', e => e.waitUntil(clients.claim()))
// Without the PC there is nothing to show, but a word is better than a blank page.
const AWAY = '<!doctype html><html lang=ja><meta charset=utf-8><meta name=viewport content="width=device-width,viewport-fit=cover"><title>Utatane</title><style>body{margin:0;height:100dvh;display:grid;place-content:center;gap:16px;padding:24px;background:#0b0c0e;color:#e4e6ea;font:16px/1.7 sans-serif}button{min-height:48px;border:0;border-radius:8px;background:#2b5fa8;color:#fff;font:inherit}</style><p>PCにつながりません。<br>PCの電源と、この端末のTailscaleを確かめてください。</p><button onclick="location.reload()">つなぎ直す</button>'
addEventListener('fetch', e => {
  if (e.request.mode === 'navigate') e.respondWith(fetch(e.request).catch(() => new Response(AWAY, { headers: { 'content-type': 'text/html; charset=utf-8' } })))
})
addEventListener('push', e => {
  const m = e.data.json()
  e.waitUntil(registration.showNotification(m.title, { body: m.body, tag: `s${m.id}`, renotify: true, icon: '/icon-512.png?3', data: m.id }))
})
addEventListener('notificationclick', e => {
  e.notification.close()
  e.waitUntil((async () => {
    const [open] = await clients.matchAll({ type: 'window', includeUncontrolled: true })
    if (!open) return clients.openWindow(`/#${e.notification.data}`)
    open.postMessage(e.notification.data)
    return open.focus()
  })())
})
