<script>
  import { onMount } from 'svelte'
  import { api, act, confirmBox, toast } from '../lib/state.svelte.js'
  import Icon from '../lib/Icon.svelte'
  import Modal from '../lib/Modal.svelte'

  let list = $state(null)
  let q = $state('')
  let showAll = $state(false)
  let busy = $state('')
  let logs = $state(null)

  async function load() {
    try { list = await api('/services') } catch (e) { toast(e.message, 'bad'); list ??= [] }
  }
  onMount(load)

  // The stick's own services first; then everything else.
  let mine = $derived((list ?? []).filter((s) => s.name.startsWith('openstick-')))
  let rest = $derived.by(() => {
    const s = q.trim().toLowerCase()
    return (list ?? []).filter(
      (x) => !x.name.startsWith('openstick-') &&
        (showAll || x.active === 'active' || x.active === 'failed' || x.enabled === 'enabled') &&
        (!s || x.name.toLowerCase().includes(s) || x.description.toLowerCase().includes(s)),
    )
  })
  let failed = $derived((list ?? []).filter((s) => s.active === 'failed').length)

  const tone = (s) => (s.active === 'active' ? 'good' : s.active === 'failed' ? 'bad' : s.active.endsWith('ing') ? 'warn' : '')
  const label = (s) => (s.active === 'active' ? (s.sub === 'exited' ? 'done' : s.sub) : s.active)
  const CRITICAL = ['openstick-dash.service', 'ssh.service', 'dbus.service', 'NetworkManager.service', 'ModemManager.service', 'polkit.service', 'systemd-logind.service']

  async function action(s, a) {
    if ((a === 'stop' || a === 'disable') && CRITICAL.includes(s.name)) {
      if (!(await confirmBox({ title: `${a === 'stop' ? 'Stop' : 'Disable'} ${s.name}?`, text: 'The stick needs this to stay reachable. You may lose access to the dashboard until a reboot.', ok: a === 'stop' ? 'Stop' : 'Disable', danger: true }))) return
    }
    busy = s.name
    await act(() => api(`/services/${encodeURIComponent(s.name)}`, { method: 'POST', body: { action: a } }))
    setTimeout(async () => { await load(); busy = '' }, 700)
  }

  async function showLogs(s) {
    logs = { name: s.name, lines: null }
    try { logs.lines = (await api(`/services/${encodeURIComponent(s.name)}/logs`)).lines || 'No log lines.' } catch (e) { logs.lines = e.message }
  }
</script>

{#snippet row(s)}
  <div class="list-item svc">
    <span class="dot {tone(s)}"></span>
    <div class="ellipsis" style="flex:1">
      <div class="row" style="gap:8px"><b class="ellipsis">{s.name.replace(/\.service$/, '')}</b><span class="pill {tone(s)}">{label(s)}</span></div>
      <div class="muted small ellipsis">{s.description || ' '}</div>
    </div>
    {#if busy === s.name}<Icon name="refresh" class="spin" />{/if}
    <div class="actions">
      {#if s.active === 'active'}
        <button class="btn ghost icon sm" title="Restart" aria-label="Restart {s.name}" onclick={() => action(s, 'restart')}><Icon name="refresh" size={16} /></button>
        <button class="btn ghost icon sm" title="Stop" aria-label="Stop {s.name}" onclick={() => action(s, 'stop')}><Icon name="stop" size={15} /></button>
      {:else}
        <button class="btn ghost icon sm" title="Start" aria-label="Start {s.name}" onclick={() => action(s, 'start')}><Icon name="play" size={15} /></button>
      {/if}
      <button class="btn ghost icon sm" title="Logs" aria-label="Logs of {s.name}" onclick={() => showLogs(s)}><Icon name="log" size={16} /></button>
    </div>
    {#if s.enabled === 'enabled' || s.enabled === 'disabled'}
      <label class="switch" title="Start at boot">
        <input type="checkbox" checked={s.enabled === 'enabled'} onchange={(e) => action(s, e.target.checked ? 'enable' : 'disable')} />
        <span></span>
      </label>
    {:else}
      <span class="muted small boot">{s.enabled}</span>
    {/if}
  </div>
{/snippet}

<div class="page">
  <div class="page-head">
    <div>
      <h1>Services</h1>
      <p>{list ? `${list.filter((s) => s.active === 'active').length} running${failed ? ` · ${failed} failed` : ''}` : ' '}</p>
    </div>
    <button class="btn" onclick={load}><Icon name="refresh" size={16} />Refresh</button>
  </div>

  {#if list === null}
    <div class="card skeleton" style="height:240px"></div>
  {:else}
    <div class="card flush">
      <div class="card-head"><h2>OpenStick</h2><span class="sub">The switch starts a service at boot</span></div>
      <div class="list">{#each mine as s (s.name)}{@render row(s)}{/each}</div>
    </div>

    <div class="card flush">
      <div class="card-head">
        <h2>System</h2>
        <label class="row small muted" style="gap:8px">
          <span class="switch"><input type="checkbox" bind:checked={showAll} /><span></span></span>Show all
        </label>
      </div>
      <div class="filter"><input placeholder="Filter services" bind:value={q} /></div>
      <div class="list">
        {#each rest as s (s.name)}{@render row(s)}{:else}<div class="empty small">Nothing matches.</div>{/each}
      </div>
    </div>
  {/if}
</div>

{#if logs}
  <Modal title={logs.name} width={900} onclose={() => (logs = null)}>
    {#if logs.lines === null}<div class="empty"><Icon name="refresh" class="spin" /></div>
    {:else}<pre class="log">{logs.lines}</pre>{/if}
    {#snippet footer()}
      <button class="btn" onclick={() => showLogs({ name: logs.name })}><Icon name="refresh" size={15} />Reload</button>
      <button class="btn primary" onclick={() => (logs = null)}>Close</button>
    {/snippet}
  </Modal>
{/if}

<style>
  .filter { padding: 0 16px 12px; }
  .filter input { max-width: 360px; }
  .actions { display: flex; gap: 2px; }
  .boot { width: 40px; text-align: center; font-size: 11px; }
  .svc { padding: 10px 16px; }
  @media (max-width: 760px) {
    .svc { flex-wrap: wrap; }
  }
</style>
