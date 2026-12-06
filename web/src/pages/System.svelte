<script>
  import { onMount } from 'svelte'
  import { app, api, act, confirmBox, bytes, duration, toast } from '../lib/state.svelte.js'
  import Icon from '../lib/Icon.svelte'

  let info = $state(null)
  let logs = $state(null)
  let storage = $state(null)

  onMount(() => {
    api('/overview').then((r) => (info = r)).catch((e) => toast(e.message, 'bad'))
    api('/sms/storage').then((r) => (storage = r)).catch(() => {})
  })
  let s = $derived(app.stats ?? info?.stats)

  async function power(what) {
    const reboot = what === 'reboot'
    const ok = await confirmBox({
      title: reboot ? 'Restart the stick?' : 'Power off the stick?',
      text: reboot
        ? 'It is back in about a minute; VoLTE takes about another minute to register.'
        : 'You will need to press its power button to turn it on again.',
      ok: reboot ? 'Restart' : 'Power off',
      danger: true,
    })
    if (ok) await act(() => api(`/power/${what}`, { method: 'POST' }), reboot ? 'Restarting…' : 'Powering off…')
  }

  async function loadLogs() {
    logs = ''
    try { logs = (await api('/logs')).lines } catch (e) { logs = e.message }
  }

  async function cleanModem() {
    const r = await act(() => api('/sms/clean-modem', { method: 'POST' }))
    if (r) {
      toast(`Freed ${r.removed} message slot${r.removed === 1 ? '' : 's'} on the modem.`, 'good')
      storage = await api('/sms/storage')
    }
  }

  async function logout() {
    await api('/logout', { method: 'POST' }).catch(() => {})
    app.user = null
  }
</script>

<div class="page">
  <div class="page-head">
    <div>
      <h1>System</h1>
      <p>{info ? `${info.hostname} · up ${duration(s?.uptime)}` : ' '}</p>
    </div>
    <button class="btn" onclick={logout}><Icon name="logout" size={16} />Sign out</button>
  </div>

  <div class="grid cols-2">
    <div class="card">
      <div class="card-head"><h2>Device</h2></div>
      <dl class="kv">
        <dt>Model</dt><dd>{info?.model ?? '–'}</dd>
        <dt>System</dt><dd>{info?.os ?? '–'}</dd>
        <dt>Kernel</dt><dd class="mono">{info?.kernel ?? '–'}</dd>
        <dt>Name</dt><dd>{info?.hostname ?? '–'}</dd>
        <dt>Memory</dt><dd>{s ? `${bytes(s.mem_used, 0)} used of ${bytes(s.mem_total, 0)}` : '–'}</dd>
        <dt>Storage</dt><dd>{info ? `${bytes(info.disk_free)} free of ${bytes(info.disk_total)}` : '–'}</dd>
        <dt>Dashboard</dt><dd>openstick-dash {info?.dashboard_version ?? ''}</dd>
      </dl>
    </div>

    <div class="card">
      <div class="card-head"><h2>Power</h2></div>
      <p class="muted" style="margin:0 0 16px">Signed in as <b style="color:var(--text)">{app.user}</b>.</p>
      <div class="row wrap">
        <button class="btn" onclick={() => power('reboot')}><Icon name="refresh" size={16} />Restart</button>
        <button class="btn danger" onclick={() => power('poweroff')}><Icon name="power" size={16} />Power off</button>
      </div>
      <div class="card-head" style="margin:22px 0 10px"><h2>Message storage</h2></div>
      <p class="muted" style="margin:0 0 12px">
        {#if storage}
          {storage.archived} message{storage.archived === 1 ? '' : 's'} saved on the stick; {storage.on_modem} still held in the modem's own small store.
        {:else}&nbsp;{/if}
      </p>
      <button class="btn sm" onclick={cleanModem} disabled={!storage?.on_modem}><Icon name="trash" size={15} />Free modem slots</button>
    </div>
  </div>

  <div class="card">
    <div class="card-head">
      <h2>Other tools</h2>
    </div>
    <div class="row wrap">
      <a class="btn" href="http://{location.hostname}:8080/" target="_blank" rel="noreferrer"><Icon name="camera" size={16} />Camera</a>
      <a class="btn" href="https://{location.hostname}:9090/" target="_blank" rel="noreferrer"><Icon name="external" size={16} />Cockpit</a>
      <a class="btn" href="https://{location.hostname}:8443/" target="_blank" rel="noreferrer"><Icon name="disk" size={16} />File Browser</a>
    </div>
  </div>

  <div class="card">
    <div class="card-head">
      <h2>System log</h2>
      <button class="btn sm" onclick={loadLogs}><Icon name="log" size={15} />{logs === null ? 'Show' : 'Reload'}</button>
    </div>
    {#if logs !== null}
      {#if logs === ''}<div class="skeleton" style="height:200px"></div>{:else}<pre class="log">{logs}</pre>{/if}
    {:else}
      <p class="muted" style="margin:0">The last 300 lines since boot.</p>
    {/if}
  </div>
</div>
