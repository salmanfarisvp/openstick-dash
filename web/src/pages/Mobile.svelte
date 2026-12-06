<script>
  import { onMount } from 'svelte'
  import { api, act, confirmBox, prettyNumber, toast } from '../lib/state.svelte.js'
  import Icon from '../lib/Icon.svelte'
  import Bars from '../lib/Bars.svelte'
  import Modal from '../lib/Modal.svelte'

  let m = $state(null)
  let busy = $state(false)
  let reveal = $state(false)
  let apn = $state(null)

  // Common APNs (India first; the stick was set up on Jio). Any APN can be typed.
  const APNS = [
    ['Jio', 'jionet'],
    ['Airtel', 'airtelgprs.com'],
    ['Vi', 'www'],
    ['BSNL', 'bsnlnet'],
  ]

  async function saveApn(e) {
    e.preventDefault()
    const fresh = !m.data.connection
    busy = true
    const r = await act(
      () => api('/mobile/apn', { method: 'POST', body: { apn: apn.value } }),
      fresh ? 'Mobile data is set up' : m.data.connected ? 'APN saved. Turn mobile data off and on to use it now.' : 'APN saved',
    )
    busy = false
    if (r) { apn = null; load() }
  }

  async function load() {
    try { m = await api('/mobile') } catch (e) { toast(e.message, 'bad') }
  }
  onMount(() => {
    load()
    const t = setInterval(load, 10000)
    return () => clearInterval(t)
  })

  // Rough LTE quality bands.
  function band(v, [great, good, fair]) {
    if (v == null) return { label: '–', tone: '' }
    if (v >= great) return { label: 'Excellent', tone: 'good' }
    if (v >= good) return { label: 'Good', tone: 'good' }
    if (v >= fair) return { label: 'Fair', tone: 'warn' }
    return { label: 'Weak', tone: 'bad' }
  }
  let rsrp = $derived(band(m?.lte.rsrp, [-80, -90, -100]))
  let rsrq = $derived(band(m?.lte.rsrq, [-10, -15, -20]))
  let snr = $derived(band(m?.lte.snr, [20, 13, 0]))

  async function toggleData(on) {
    if (!on && !(await confirmBox({ title: 'Turn mobile data off?', text: 'The stick stops using the mobile network for internet. Texts keep working.', ok: 'Turn off' }))) return
    busy = true
    await act(() => api('/mobile/data', { method: 'POST', body: { on } }), on ? 'Mobile data on' : 'Mobile data off')
    busy = false
    load()
  }

  async function restartVolte() {
    const ok = await confirmBox({
      title: 'Restart VoLTE?',
      text: 'This re-runs the VoLTE setup. If VoLTE is not registered it reloads the Jio profile and restarts the modem, so mobile data and texts can be unavailable for about two minutes.',
      ok: 'Restart',
    })
    if (!ok) return
    busy = true
    await act(() => api('/mobile/volte/restart', { method: 'POST' }), 'VoLTE is restarting. Give it about two minutes.')
    busy = false
    setTimeout(load, 5000)
  }

  const mask = (s, keep = 4) => (s && !reveal ? '•'.repeat(Math.max(0, s.length - keep)) + s.slice(-keep) : s ?? '–')
</script>

<div class="page">
  <div class="page-head">
    <div>
      <h1>Mobile</h1>
      <p>Modem, signal, VoLTE and mobile data</p>
    </div>
    <button class="btn" onclick={load}><Icon name="refresh" size={16} />Refresh</button>
  </div>

  {#if !m}
    <div class="grid cols-2"><div class="card skeleton" style="height:220px"></div><div class="card skeleton" style="height:220px"></div></div>
  {:else}
    <div class="grid cols-2">
      <!-- signal -->
      <div class="card">
        <div class="card-head"><h2>Network</h2><span class="pill {m.state === 'connected' || m.state === 'registered' ? 'good' : 'warn'}">{m.state}</span></div>
        <div class="sig">
          <Bars value={m.signal} size={56} />
          <div>
            <div class="sig-op">{m.operator ?? 'No network'}</div>
            <div class="muted">{m.tech} · {m.registration} · {m.signal}% signal</div>
          </div>
        </div>
        <div class="metrics">
          <div class="metric"><span class="muted small">RSRP</span><b>{m.lte.rsrp ?? '–'} <small>dBm</small></b><span class="pill {rsrp.tone}">{rsrp.label}</span></div>
          <div class="metric"><span class="muted small">RSRQ</span><b>{m.lte.rsrq ?? '–'} <small>dB</small></b><span class="pill {rsrq.tone}">{rsrq.label}</span></div>
          <div class="metric"><span class="muted small">SNR</span><b>{m.lte.snr?.toFixed(1) ?? '–'} <small>dB</small></b><span class="pill {snr.tone}">{snr.label}</span></div>
        </div>
      </div>

      <!-- volte -->
      <div class="card">
        <div class="card-head">
          <h2>VoLTE (IMS)</h2>
          {#if m.ims.registered}<span class="pill good"><span class="dot good"></span>Registered</span>
          {:else if m.ims.registered === false}<span class="pill warn"><span class="dot warn"></span>{m.ims.text}</span>
          {:else}<span class="pill">Unknown</span>{/if}
        </div>
        <p class="muted" style="margin:0 0 14px">
          Jio only carries texts over VoLTE, so this must say <b>Registered</b> for messages to send.
          The stick sets it up by itself at every boot.
        </p>
        <dl class="kv">
          <dt>Setup service</dt><dd><span class="pill {m.ims.service === 'active' ? 'good' : m.ims.service === 'activating' ? 'warn' : ''}">{m.ims.service === 'activating' ? 'working…' : m.ims.service}</span></dd>
          <dt>Status</dt><dd>{m.ims.text}</dd>
        </dl>
        <div class="row" style="margin-top:16px">
          <button class="btn" onclick={restartVolte} disabled={busy || m.ims.service === 'activating'}><Icon name="refresh" size={16} />Restart VoLTE</button>
        </div>
      </div>

      <!-- data -->
      <div class="card">
        <div class="card-head">
          <h2>Mobile data</h2>
          <label class="switch" title="Mobile data">
            <input type="checkbox" checked={m.data.connected} disabled={busy || !m.data.connection} onchange={(e) => toggleData(e.target.checked)} />
            <span></span>
          </label>
        </div>
        <dl class="kv">
          <dt>Status</dt><dd>{m.data.connected ? 'Connected' : 'Off'}</dd>
          <dt>APN</dt><dd class="mono">{m.data.apn ?? '–'}</dd>
          <dt>IPv4</dt><dd class="mono">{m.data.ipv4 ?? '–'}</dd>
          <dt>IPv6</dt><dd class="mono ellipsis">{m.data.ipv6 ?? '–'}</dd>
          <dt>Connection</dt><dd>{m.data.connection ?? '–'} {#if m.data.device}<span class="muted">on {m.data.device}</span>{/if}</dd>
        </dl>
        <div class="row" style="margin-top:16px">
          {#if m.data.connection}
            <button class="btn" onclick={() => (apn = { value: m.data.apn ?? '' })} disabled={busy}><Icon name="edit" size={15} />Change APN</button>
          {:else}
            <button class="btn primary" onclick={() => (apn = { value: '' })} disabled={busy}><Icon name="globe" size={16} />Set up mobile data</button>
          {/if}
        </div>
      </div>

      <!-- sim & modem -->
      <div class="card">
        <div class="card-head">
          <h2>SIM and modem</h2>
          <button class="btn ghost sm" onclick={() => (reveal = !reveal)}><Icon name="lock" size={14} />{reveal ? 'Hide' : 'Show'} numbers</button>
        </div>
        <dl class="kv">
          <dt>SIM</dt><dd>{m.sim_operator ?? '–'}</dd>
          <dt>Phone number</dt><dd>{m.own_number ? prettyNumber('+' + m.own_number.replace(/^\+/, '')) : '–'}</dd>
          <dt>ICCID</dt><dd class="mono">{mask(m.iccid)}</dd>
          <dt>IMSI</dt><dd class="mono">{mask(m.imsi)}</dd>
          <dt>IMEI</dt><dd class="mono">{mask(m.imei)}</dd>
          <dt>Firmware</dt><dd class="mono small">{m.revision ?? '–'}</dd>
        </dl>
      </div>
    </div>
  {/if}
</div>

{#if apn}
  <Modal title={m.data.connection ? 'Change APN' : 'Set up mobile data'} onclose={() => (apn = null)}>
    <form id="apnf" class="stack" onsubmit={saveApn}>
      <p class="muted small" style="margin:0">
        The APN (access point name) tells the network how the stick connects. Your operator lists it on their website;
        the common ones are below.
      </p>
      <div class="row wrap" style="gap:6px">
        {#each APNS as [op, v]}
          <button type="button" class="btn sm" class:primary={apn.value === v} onclick={() => (apn.value = v)}>{op} · {v}</button>
        {/each}
      </div>
      <!-- svelte-ignore a11y_autofocus -->
      <label class="field">APN<input bind:value={apn.value} required maxlength="62" pattern="[A-Za-z0-9._\-]+" autocomplete="off" autofocus /></label>
      {#if m.data.connected}<p class="note" style="margin:0">Mobile data stays on with the old APN until it reconnects. On Jio, VoLTE (texts) needs <b>jionet</b>.</p>{/if}
    </form>
    {#snippet footer()}
      <button class="btn" onclick={() => (apn = null)}>Cancel</button>
      <button class="btn primary" form="apnf" disabled={busy}>{m.data.connection ? 'Save' : 'Connect'}</button>
    {/snippet}
  </Modal>
{/if}

<style>
  .sig { display: flex; align-items: center; gap: 18px; padding: 6px 0 18px; }
  .sig-op { font-size: 22px; font-weight: 700; letter-spacing: -0.02em; }
  .metrics { display: grid; grid-template-columns: repeat(3, 1fr); gap: 10px; }
  .metric { display: grid; gap: 4px; justify-items: start; padding: 12px; border-radius: 12px; background: var(--panel-2); border: 1px solid var(--line); }
  .metric b { font-size: 18px; }
  .metric small { font-size: 12px; color: var(--muted); font-weight: 500; }
</style>
