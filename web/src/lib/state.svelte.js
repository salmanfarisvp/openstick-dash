// Shared app state, the API client and the live event stream.

export const app = $state({
  user: null,
  hostname: '',
  checked: false,
  route: [],
  stats: null,
  cpuHist: [],
  netHist: [],
  unread: 0,
  live: false,
  toasts: [],
  confirm: null,
})

// ---------- API ----------

export async function api(path, { method = 'GET', body } = {}) {
  const opts = { method, headers: {}, credentials: 'same-origin' }
  if (method !== 'GET') opts.headers['x-osd'] = '1'
  if (body !== undefined) {
    if (typeof body === 'string') {
      opts.body = body
      opts.headers['content-type'] = 'text/plain'
    } else {
      opts.body = JSON.stringify(body)
      opts.headers['content-type'] = 'application/json'
    }
  }
  let r
  try {
    r = await fetch('/api' + path, opts)
  } catch {
    throw new Error("Can't reach the stick.")
  }
  if (r.status === 401 && path !== '/login' && path !== '/session') {
    app.user = null
  }
  const isJson = (r.headers.get('content-type') || '').includes('json')
  const data = isJson ? await r.json() : await r.text()
  if (!r.ok) throw new Error((isJson && data.error) || r.statusText || 'Request failed')
  return data
}

// ---------- toasts & confirm ----------

let toastId = 0
export function toast(msg, kind = 'info') {
  const id = ++toastId
  app.toasts.push({ id, msg, kind })
  setTimeout(() => (app.toasts = app.toasts.filter((t) => t.id !== id)), kind === 'bad' ? 7000 : 3500)
}

/** Run an API action with a toast on failure. Returns the result or undefined. */
export async function act(fn, okMsg) {
  try {
    const r = await fn()
    if (okMsg) toast(okMsg, 'good')
    return r
  } catch (e) {
    toast(e.message, 'bad')
  }
}

/** Ask before doing something. Resolves true/false. */
export function confirmBox({ title, text, ok = 'Continue', danger = false }) {
  return new Promise((resolve) => {
    app.confirm = { title, text, ok, danger, resolve: (v) => { app.confirm = null; resolve(v) } }
  })
}

// ---------- routing (#/page/arg) ----------

function readRoute() {
  const h = location.hash.replace(/^#\/?/, '')
  app.route = h ? h.split('/').map(decodeURIComponent) : ['overview']
}
readRoute()
addEventListener('hashchange', readRoute)

export function go(...parts) {
  location.hash = '#/' + parts.map(encodeURIComponent).join('/')
}

// ---------- live events ----------

const listeners = new Set()
export function onEvent(fn) {
  listeners.add(fn)
  return () => listeners.delete(fn)
}

let es
export function connectEvents() {
  if (es) es.close()
  es = new EventSource('/api/events')
  es.onopen = () => (app.live = true)
  es.onerror = () => {
    app.live = false
    if (es.readyState === EventSource.CLOSED) setTimeout(connectEvents, 3000)
  }
  es.onmessage = (e) => {
    let m
    try { m = JSON.parse(e.data) } catch { return }
    if (m.type === 'stats') pushStats(m.data)
    if (m.type === 'sms' || m.type === 'sms_read' || m.type === 'sms_thread_deleted') refreshUnread()
    if (m.type === 'sms' && !m.data.outgoing && !m.data.read) notify(m.data)
    for (const f of listeners) f(m)
  }
}
export function disconnectEvents() {
  if (es) es.close()
  es = null
  app.live = false
}

function pushStats(s) {
  app.stats = s
  app.cpuHist = [...app.cpuHist.slice(-59), s.cpu]
  const rx = s.ifaces.reduce((a, i) => a + i.rx_rate, 0)
  const tx = s.ifaces.reduce((a, i) => a + i.tx_rate, 0)
  app.netHist = [...app.netHist.slice(-59), rx + tx]
}

export async function refreshUnread() {
  try {
    const o = await api('/overview')
    app.unread = o.unread
    if (!app.stats && o.stats) pushStats(o.stats)
  } catch {}
}

function notify(m) {
  const viewing = app.route[0] === 'messages' && app.route[1] === m.number && !document.hidden
  if (viewing) return
  toast(`New message from ${m.number}`, 'accent')
}

// ---------- formatting ----------

export function bytes(n, digits = 1) {
  if (n == null) return '–'
  const u = ['B', 'KB', 'MB', 'GB', 'TB']
  let i = 0
  while (n >= 1024 && i < u.length - 1) { n /= 1024; i++ }
  return `${n.toFixed(i === 0 ? 0 : digits)} ${u[i]}`
}

export function rate(n) {
  if (n == null) return '–'
  const bits = n * 8
  if (bits < 1000) return `${bits.toFixed(0)} bit/s`
  if (bits < 1e6) return `${(bits / 1e3).toFixed(1)} kbit/s`
  return `${(bits / 1e6).toFixed(2)} Mbit/s`
}

export function duration(s) {
  if (s == null) return '–'
  const d = Math.floor(s / 86400), h = Math.floor((s % 86400) / 3600), m = Math.floor((s % 3600) / 60)
  if (d) return `${d}d ${h}h`
  if (h) return `${h}h ${m}m`
  return `${m}m`
}

export function when(ts) {
  if (!ts) return ''
  const d = new Date(ts * 1000), now = new Date()
  const sameDay = d.toDateString() === now.toDateString()
  if (sameDay) return d.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' })
  const yest = new Date(now - 86400000)
  if (d.toDateString() === yest.toDateString()) return 'Yesterday'
  if (now - d < 6 * 86400000) return d.toLocaleDateString([], { weekday: 'short' })
  return d.toLocaleDateString([], { day: 'numeric', month: 'short', year: d.getFullYear() === now.getFullYear() ? undefined : 'numeric' })
}

export function fullTime(ts) {
  return new Date(ts * 1000).toLocaleString([], { dateStyle: 'medium', timeStyle: 'short' })
}

const COLORS = ['#6d7cff', '#2fb991', '#e0679a', '#e39b2f', '#4aa8e8', '#9d6cf0', '#e06a4f', '#3ab5b0']
export function colorFor(s) {
  let h = 0
  for (const c of s || '') h = (h * 31 + c.charCodeAt(0)) >>> 0
  return COLORS[h % COLORS.length]
}
export function initials(name, number) {
  if (name) {
    const p = name.trim().split(/\s+/)
    return ((p[0]?.[0] || '') + (p.length > 1 ? p[p.length - 1][0] : '')).toUpperCase()
  }
  return /^\+?\d/.test(number || '') ? '#' : (number || '?')[0].toUpperCase()
}

/** Show +919876543210 as +91 98765 43210. */
export function prettyNumber(n) {
  const m = /^\+91(\d{5})(\d{5})$/.exec(n || '')
  if (m) return `+91 ${m[1]} ${m[2]}`
  return n
}
