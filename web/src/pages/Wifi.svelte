<script>
  import { onMount } from 'svelte'
  import { api, act, confirmBox, toast } from '../lib/state.svelte.js'
  import Icon from '../lib/Icon.svelte'
  import Modal from '../lib/Modal.svelte'

  let w = $state(null)
  let nets = $state(null)
  let scanning = $state(false)
  let join = $state(null)
  let hs = $state(null)
  let busy = $state('')

  async function load() {
    try { w = await api('/wifi') } catch (e) { toast(e.message, 'bad') }
  }
  async function scan() {
    scanning = true
    try { nets = await api('/wifi/scan') } catch (e) { toast(e.message, 'bad') }
    scanning = false
  }
  onMount(load)

  let saved = $derived((w?.connections ?? []).filter((c) => !c.hotspot))
  let hotspot = $derived((w?.connections ?? []).find((c) => c.hotspot))
  let viaWifi = $derived(w?.ipv4 && location.hostname === w.ipv4.split('/')[0])

  const LOSE = 'You are using the dashboard over this Wi-Fi, so this page will lose its connection.'

  async function connAction(c, action, extra = {}) {
    if (action === 'down' && c.active && viaWifi) {
      if (!(await confirmBox({ title: `Disconnect from ${c.ssid}?`, text: `${LOSE} Reconnect from the stick's USB connection or let it rejoin by itself after a reboot.`, ok: 'Disconnect', danger: true }))) return
    }
    if (action === 'delete' && !(await confirmBox({ title: `Forget ${c.ssid}?`, text: 'The saved password is removed too.', ok: 'Forget', danger: true }))) return
    busy = c.name
    await act(() => api(`/wifi/conn/${encodeURIComponent(c.name)}`, { method: 'POST', body: { action, ...extra } }))
    busy = ''
    load()
  }

  async function startHotspot(on) {
    if (on && viaWifi) {
      const ok = await confirmBox({
        title: 'Start the hotspot?',
        text: `The stick has one Wi-Fi radio, so it leaves your Wi-Fi to run the hotspot. ${LOSE} Join the hotspot to reach the dashboard again.`,
        ok: 'Start hotspot',
      })
      if (!ok) return
    }
    connAction(hotspot, on ? 'up' : 'down')
  }

  async function doJoin(e) {
    e.preventDefault()
    if (viaWifi && !(await confirmBox({ title: `Join ${join.ssid}?`, text: `${LOSE} If it fails, the stick goes back to a saved network.`, ok: 'Join' }))) return
    busy = join.ssid
    const r = await act(() => api('/wifi/connect', { method: 'POST', body: { ssid: join.ssid, password: join.password } }), `Joined ${join.ssid}`)
    busy = ''
    if (r) { join = null; load(); scan() }
  }

  async function saveHotspot(e) {
    e.preventDefault()
    const r = await act(() => api('/wifi/hotspot', { method: 'POST', body: hs }), 'Hotspot settings saved. They apply the next time it starts.')
    if (r) { hs = null; load() }
  }
</script>

<div class="page">
  <div class="page-head">
    <div>
      <h1>Wi-Fi</h1>
      <p>Networks the stick joins, and its own hotspot</p>
    </div>
    <button class="btn" onclick={load}><Icon name="refresh" size={16} />Refresh</button>
  </div>

  {#if !w}
    <div class="card skeleton" style="height:160px"></div>
  {:else}
    <div class="card now">
      <div class="big-ico" class:on={w.state === 'connected'}><Icon name="wifi" size={26} /></div>
      <div style="flex:1;min-width:0">
        <div class="muted small">{w.state === 'connected' ? 'Connected to' : 'Wi-Fi'}</div>
        <div class="now-name ellipsis">{w.current ?? (w.radio ? 'Not connected' : 'Radio off')}</div>
        <div class="muted small">{w.ipv4 ?? ''}{w.signal ? ` · ${w.signal}% signal` : ''}{w.device ? ` · ${w.device}` : ''}</div>
      </div>
    </div>

    <div class="grid cols-2">
      <div class="card flush">
        <div class="card-head"><h2>Saved networks</h2></div>
        <div class="list">
          {#each saved as c (c.name)}
            <div class="list-item">
              <span class="dot" class:good={c.active}></span>
              <div class="ellipsis" style="flex:1">
                <div style="font-weight:600" class="ellipsis">{c.ssid || c.name}</div>
                <div class="muted small">{c.active ? 'Connected' : 'Saved'} · {c.autoconnect ? 'joins automatically' : 'manual'}</div>
              </div>
              {#if busy === c.name}<Icon name="refresh" class="spin" />{/if}
              {#if c.active}
                <button class="btn sm" onclick={() => connAction(c, 'down')}>Disconnect</button>
              {:else}
                <button class="btn sm" onclick={() => connAction(c, 'up')} disabled={!!busy}>Connect</button>
              {/if}
              <label class="switch" title="Join automatically">
                <input type="checkbox" checked={c.autoconnect} onchange={(e) => connAction(c, 'autoconnect', { autoconnect: e.target.checked })} />
                <span></span>
              </label>
              <button class="btn ghost icon sm" title="Forget" aria-label="Forget {c.ssid}" onclick={() => connAction(c, 'delete')}><Icon name="trash" size={16} /></button>
            </div>
          {:else}
            <div class="empty">No saved networks.</div>
          {/each}
        </div>
      </div>

      <div class="card">
        <div class="card-head">
          <h2>Hotspot</h2>
          {#if hotspot}
            <span class="pill {hotspot.active ? 'good' : ''}">{hotspot.active ? 'On' : 'Off'}</span>
          {/if}
        </div>
        {#if hotspot}
          <dl class="kv">
            <dt>Network name</dt><dd><b>{hotspot.ssid}</b></dd>
            <dt>Start at boot</dt>
            <dd>
              <label class="switch">
                <input type="checkbox" checked={hotspot.autoconnect} onchange={(e) => connAction(hotspot, 'autoconnect', { autoconnect: e.target.checked })} />
                <span></span>
              </label>
            </dd>
          </dl>
          <p class="note" style="margin:14px 0 0">
            When the hotspot starts at boot the stick doesn't join your Wi-Fi, so keep this off unless you use the stick as a travel router.
          </p>
          <div class="row wrap" style="margin-top:14px">
            {#if hotspot.active}
              <button class="btn" onclick={() => startHotspot(false)}><Icon name="stop" size={15} />Stop hotspot</button>
            {:else}
              <button class="btn primary" onclick={() => startHotspot(true)}><Icon name="hotspot" size={16} />Start hotspot</button>
            {/if}
            <button class="btn" onclick={() => (hs = { name: hotspot.name, ssid: hotspot.ssid, password: '' })}><Icon name="edit" size={15} />Change name or password</button>
          </div>
        {:else}
          <p class="muted">No hotspot is set up on this stick.</p>
        {/if}
      </div>
    </div>

    <div class="card flush">
      <div class="card-head">
        <h2>Nearby networks</h2>
        <button class="btn sm" onclick={scan} disabled={scanning}><Icon name="refresh" size={15} class={scanning ? 'spin' : ''} />{nets ? 'Scan again' : 'Scan'}</button>
      </div>
      <div class="list">
        {#if nets === null}
          <div class="empty small">{scanning ? 'Scanning…' : 'Scan to see the networks around the stick.'}</div>
        {:else}
          {#each nets as n (n.ssid)}
            <div class="list-item">
              <div class="bars" style="--s:{n.signal}"><Icon name="wifi" /></div>
              <div class="ellipsis" style="flex:1">
                <div style="font-weight:600" class="ellipsis">{n.ssid}</div>
                <div class="muted small">{n.signal}% · {n.security || 'Open'} · channel {n.channel}</div>
              </div>
              {#if n.security}<Icon name="lock" size={15} class="muted" />{/if}
              {#if n.in_use}
                <span class="pill good">Connected</span>
              {:else}
                <button class="btn sm" onclick={() => (join = { ssid: n.ssid, secure: !!n.security, password: '' })}>Join</button>
              {/if}
            </div>
          {:else}
            <div class="empty small">No networks found.</div>
          {/each}
        {/if}
      </div>
    </div>
  {/if}
</div>

{#if join}
  <Modal title="Join {join.ssid}" onclose={() => (join = null)}>
    <form id="jf" class="stack" onsubmit={doJoin}>
      {#if join.secure}
        <!-- svelte-ignore a11y_autofocus -->
        <label class="field">Password<input type="password" bind:value={join.password} autocomplete="off" required autofocus /></label>
      {:else}
        <p class="muted" style="margin:0">This network is open (no password).</p>
      {/if}
    </form>
    {#snippet footer()}
      <button class="btn" onclick={() => (join = null)}>Cancel</button>
      <button class="btn primary" form="jf" disabled={busy === join.ssid}>Join</button>
    {/snippet}
  </Modal>
{/if}

{#if hs}
  <Modal title="Hotspot settings" onclose={() => (hs = null)}>
    <form id="hf" class="stack" onsubmit={saveHotspot}>
      <label class="field">Network name<input bind:value={hs.ssid} required /></label>
      <label class="field">New password<input type="password" bind:value={hs.password} placeholder="Leave empty to keep the current one" minlength="8" maxlength="63" autocomplete="new-password" /></label>
    </form>
    {#snippet footer()}
      <button class="btn" onclick={() => (hs = null)}>Cancel</button>
      <button class="btn primary" form="hf">Save</button>
    {/snippet}
  </Modal>
{/if}

<style>
  .now { display: flex; align-items: center; gap: 16px; }
  .big-ico { width: 54px; height: 54px; border-radius: 16px; display: grid; place-items: center; background: var(--panel-2); color: var(--muted); flex: none; }
  .big-ico.on { background: var(--good-soft); color: var(--good); }
  .now-name { font-size: 20px; font-weight: 700; letter-spacing: -0.01em; }
  .bars { color: color-mix(in srgb, var(--good) calc(var(--s) * 1%), var(--muted)); }
</style>
