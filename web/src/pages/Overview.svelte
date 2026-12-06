<script>
  import { onMount } from 'svelte'
  import { app, api, bytes, rate, duration, when, colorFor, initials, prettyNumber, onEvent } from '../lib/state.svelte.js'
  import Icon from '../lib/Icon.svelte'
  import Spark from '../lib/Spark.svelte'
  import Bars from '../lib/Bars.svelte'

  let info = $state(null)
  let mobile = $state(null)
  let wifi = $state(null)
  let threads = $state([])

  async function load() {
    api('/overview').then((r) => (info = r)).catch(() => {})
    api('/mobile').then((r) => (mobile = r)).catch(() => {})
    api('/wifi').then((r) => (wifi = r)).catch(() => {})
    api('/sms/threads').then((r) => (threads = r.slice(0, 4))).catch(() => {})
  }

  onMount(() => {
    load()
    const t = setInterval(() => api('/mobile').then((r) => (mobile = r)).catch(() => {}), 15000)
    const off = onEvent((m) => {
      if (m.type.startsWith('sms')) api('/sms/threads').then((r) => (threads = r.slice(0, 4))).catch(() => {})
    })
    return () => { clearInterval(t); off() }
  })

  let s = $derived(app.stats ?? info?.stats)
  let memPct = $derived(s ? Math.round((s.mem_used / s.mem_total) * 100) : 0)
  let diskPct = $derived(info ? Math.round(((info.disk_total - info.disk_free) / info.disk_total) * 100) : 0)
  let wwan = $derived(s?.ifaces.find((i) => i.name === 'wwan0'))
  let wlan = $derived(s?.ifaces.find((i) => i.name === 'wlan0'))
  const tone = (p, warn = 70, bad = 90) => (p >= bad ? 'bad' : p >= warn ? 'warn' : 'good')
  let greeting = $derived.by(() => {
    const h = new Date().getHours()
    return h < 5 ? 'Good night' : h < 12 ? 'Good morning' : h < 17 ? 'Good afternoon' : 'Good evening'
  })
</script>

<div class="page">
  <div class="page-head">
    <div>
      <h1>{greeting}</h1>
      <p>{info ? `${info.model} · ${info.os}` : ' '}</p>
    </div>
    <a class="btn primary" href="#/messages/new"><Icon name="send" size={16} />New message</a>
  </div>

  <!-- status strip -->
  <div class="card hero">
    <div class="hero-item">
      <div class="hero-ico" style="--c: var(--accent)"><Bars value={mobile?.signal ?? 0} size={22} /></div>
      <div class="ellipsis">
        <div class="h-label">Mobile</div>
        {#if mobile}
          <div class="h-value">{mobile.operator ?? 'No network'} <span class="muted">· {mobile.tech}</span></div>
        {:else}<div class="skeleton" style="height:18px;width:120px"></div>{/if}
      </div>
    </div>
    <div class="hero-item">
      <div class="hero-ico" style="--c: var(--good)"><Icon name="phone" /></div>
      <div>
        <div class="h-label">VoLTE / SMS</div>
        {#if mobile}
          {#if mobile.ims.registered}
            <div class="h-value good">Ready</div>
          {:else if mobile.ims.registered === false}
            <div class="h-value warn">Not registered</div>
          {:else}
            <div class="h-value muted">Unknown</div>
          {/if}
        {:else}<div class="skeleton" style="height:18px;width:80px"></div>{/if}
      </div>
    </div>
    <div class="hero-item">
      <div class="hero-ico" style="--c: #4aa8e8"><Icon name="globe" /></div>
      <div>
        <div class="h-label">Mobile data</div>
        {#if mobile}
          <div class="h-value" class:good={mobile.data.connected}>{mobile.data.connected ? 'Connected' : 'Off'}</div>
        {:else}<div class="skeleton" style="height:18px;width:80px"></div>{/if}
      </div>
    </div>
    <div class="hero-item">
      <div class="hero-ico" style="--c: #9d6cf0"><Icon name="wifi" /></div>
      <div class="ellipsis">
        <div class="h-label">Wi-Fi</div>
        {#if wifi}
          <div class="h-value ellipsis">{wifi.current ?? 'Not connected'}{#if wifi.signal}<span class="muted"> · {wifi.signal}%</span>{/if}</div>
        {:else}<div class="skeleton" style="height:18px;width:100px"></div>{/if}
      </div>
    </div>
  </div>

  <!-- live tiles -->
  <div class="grid tiles six">
    <div class="card tile">
      <div class="label"><Icon name="cpu" size={15} />CPU</div>
      <div class="value">{s ? s.cpu.toFixed(0) : '–'}<small>%</small></div>
      <Spark values={app.cpuHist} max={100} height={36} />
    </div>
    <div class="card tile">
      <div class="label"><Icon name="memory" size={15} />Memory</div>
      <div class="value">{s ? bytes(s.mem_used, 0) : '–'}<small>of {s ? bytes(s.mem_total, 0) : '–'}</small></div>
      <div class="meter {tone(memPct)}"><i style="width:{memPct}%"></i></div>
      <div class="foot">{memPct}% used</div>
    </div>
    <div class="card tile">
      <div class="label"><Icon name="arrowDown" size={15} />Traffic now</div>
      <div class="value" style="font-size:18px">{rate((wwan?.rx_rate ?? 0) + (wlan?.rx_rate ?? 0))}</div>
      <Spark values={app.netHist} height={30} color="#4aa8e8" />
    </div>
    <div class="card tile">
      <div class="label"><Icon name={s?.battery_status === 'Charging' ? 'bolt' : 'battery'} size={15} />Battery</div>
      <div class="value">{s?.battery ?? '–'}<small>%</small></div>
      <div class="meter {s?.battery < 20 ? 'bad' : s?.battery < 40 ? 'warn' : 'good'}"><i style="width:{s?.battery ?? 0}%"></i></div>
      <div class="foot">{s?.battery_status ?? ''}</div>
    </div>
    <div class="card tile">
      <div class="label"><Icon name="temp" size={15} />Temperature</div>
      <div class="value">{s?.temp != null ? s.temp.toFixed(0) : '–'}<small>°C</small></div>
      <div class="foot">Load {s ? s.load.map((l) => l.toFixed(2)).join(' · ') : '–'}</div>
    </div>
    <div class="card tile">
      <div class="label"><Icon name="disk" size={15} />Storage</div>
      <div class="value">{info ? bytes(info.disk_free, 1) : '–'}<small>free</small></div>
      <div class="meter {tone(diskPct, 80, 92)}"><i style="width:{diskPct}%"></i></div>
      <div class="foot">Up {duration(s?.uptime)}</div>
    </div>
  </div>

  <div class="grid cols-2">
    <!-- recent messages -->
    <div class="card flush">
      <div class="card-head">
        <h2>Recent messages</h2>
        <a class="btn ghost sm" href="#/messages">All<Icon name="chevron" size={15} /></a>
      </div>
      <div class="list" style="padding-bottom:6px">
        {#each threads as t (t.number)}
          <a class="list-item click thread" href="#/messages/{encodeURIComponent(t.number)}">
            <div class="avatar" style="background:{colorFor(t.number)}">{initials(t.name, t.number)}</div>
            <div class="ellipsis" style="flex:1">
              <div class="row"><b class="ellipsis" style="flex:1">{t.name ?? prettyNumber(t.number)}</b><span class="muted small">{when(t.last_ts)}</span></div>
              <div class="row">
                <span class="ellipsis muted small" style="flex:1">{t.last_outgoing ? 'You: ' : ''}{t.last_text}</span>
                {#if t.unread}<span class="pill accent">{t.unread}</span>{/if}
              </div>
            </div>
          </a>
        {:else}
          <div class="empty"><Icon name="message" size={28} />No messages yet.</div>
        {/each}
      </div>
    </div>

    <!-- device -->
    <div class="card">
      <div class="card-head"><h2>This stick</h2><a class="btn ghost sm" href="#/system">Details<Icon name="chevron" size={15} /></a></div>
      <dl class="kv">
        <dt>Name</dt><dd>{info?.hostname ?? '–'}</dd>
        <dt>Wi-Fi address</dt><dd class="mono">{wifi?.ipv4 ?? '–'}</dd>
        <dt>Mobile address</dt><dd class="mono">{mobile?.data.ipv4 ?? '–'}</dd>
        <dt>Phone number</dt><dd>{mobile?.own_number ? prettyNumber('+' + mobile.own_number.replace(/^\+/, '')) : '–'}</dd>
        <dt>Kernel</dt><dd class="mono">{info?.kernel ?? '–'}</dd>
        <dt>Data used</dt><dd>{wwan ? `${bytes(wwan.rx_total)} down · ${bytes(wwan.tx_total)} up` : '–'} <span class="muted small">(since boot)</span></dd>
      </dl>
      <div class="row wrap" style="margin-top:16px">
        <a class="btn sm" href="http://{location.hostname}:8080/" target="_blank" rel="noreferrer"><Icon name="camera" size={15} />Camera</a>
        <a class="btn sm" href="https://{location.hostname}:9090/" target="_blank" rel="noreferrer"><Icon name="external" size={15} />Cockpit</a>
      </div>
    </div>
  </div>
</div>

<style>
  .hero { display: grid; grid-template-columns: repeat(4, 1fr); padding: 6px; }
  .hero-item { display: flex; align-items: center; gap: 12px; padding: 12px 14px; min-width: 0; }
  .hero-item + .hero-item { border-left: 1px solid var(--line); }
  .hero-ico {
    width: 40px; height: 40px; border-radius: 12px; display: grid; place-items: center; flex: none;
    color: var(--c); background: color-mix(in srgb, var(--c) 14%, transparent);
  }
  .h-label { font-size: 12px; color: var(--muted); font-weight: 550; }
  .h-value { font-weight: 650; }
  .h-value.good { color: var(--good); }
  .h-value.warn { color: var(--warn); }
  .thread { color: inherit; text-decoration: none !important; }
  .six { grid-template-columns: repeat(3, 1fr); }
  @media (min-width: 1380px) { .six { grid-template-columns: repeat(6, 1fr); } }
  @media (max-width: 760px) { .six { grid-template-columns: 1fr 1fr; } }
  @media (max-width: 980px) {
    .hero { grid-template-columns: 1fr 1fr; }
    .hero-item:nth-child(3) { border-left: 0; }
    .hero-item:nth-child(n + 3) { border-top: 1px solid var(--line); }
  }
</style>
