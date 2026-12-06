<script>
  import { onMount } from 'svelte'
  import { app, api, act, confirmBox, onEvent, bytes, toast } from '../lib/state.svelte.js'
  import Icon from '../lib/Icon.svelte'
  import Modal from '../lib/Modal.svelte'

  let s = $state(null)
  let busy = $state('')
  let add = $state(null) // { uuid, name, share }
  let fmt = $state(null) // { device, model, label, sure }
  let pw = $state(null) // { password, again }
  let rename = $state(null) // { uuid, name }
  let progress = $state(null)

  async function load() {
    try { s = await api('/storage') } catch (e) { toast(e.message, 'bad') }
  }
  onMount(() => {
    load()
    const t = setInterval(load, 15000)
    const off = onEvent((m) => {
      if (m.type === 'storage') load()
      if (m.type === 'apt' && busy === 'install') progress = m.data
    })
    return () => { clearInterval(t); off() }
  })

  async function run(key, fn, ok) {
    busy = key
    const r = await act(fn, ok)
    busy = ''
    await load()
    return r
  }
  const post = (path, body) => () => api(path, { method: 'POST', body })

  // ----- USB port -----
  async function setUsb(host) {
    const text = host
      ? 'The USB port then powers drives and cameras instead of acting as a USB network link to a computer. Use the dashboard over Wi-Fi.'
      : 'Drives on the USB port stop working, and the port becomes a USB network link to a computer again.'
    if (!(await confirmBox({ title: host ? 'Use the USB port for drives?' : 'Switch the USB port back to device mode?', text, ok: 'Switch' }))) return
    run('usb', post('/storage/usb', { host, at_boot: host }), host ? 'USB port in host mode' : 'USB port in device mode')
  }
  function setUsbBoot(on) {
    run('usb', post('/storage/usb', { host: true, at_boot: on }), on ? 'Host mode stays on after a restart' : 'The port goes back to device mode after a restart')
  }

  // ----- drives -----
  function startAdd(v) {
    add = { uuid: v.uuid, name: (v.label || 'Drive').replace(/[^A-Za-z0-9 _-]/g, '').slice(0, 32) || 'Drive', share: true }
  }
  async function doAdd(e) {
    e.preventDefault()
    const a = add
    const r = await run(a.uuid, post('/storage/disk', { uuid: a.uuid, name: a.name, mount: true, share: a.share }), `${a.name} is ready`)
    if (r) add = null
  }
  async function setOpt(v, key, value) {
    if (key === 'mount' && !value && !(await confirmBox({ title: `Unmount ${v.cfg.name}?`, text: 'Close files that are open on it first. You can unplug it once it is unmounted.', ok: 'Unmount' }))) return
    run(v.uuid, post('/storage/disk', { uuid: v.uuid, [key]: value }), key === 'mount' ? (value ? 'Mounted' : 'Unmounted: safe to unplug') : 'Saved')
  }
  async function doRename(e) {
    e.preventDefault()
    const r = await run(rename.uuid, post('/storage/disk', { uuid: rename.uuid, name: rename.name }), 'Renamed')
    if (r) rename = null
  }
  async function forget(c) {
    if (!(await confirmBox({ title: `Forget ${c.name}?`, text: 'The stick unmounts it and stops sharing it. Nothing on the drive is deleted.', ok: 'Forget' }))) return
    run(c.uuid, post('/storage/forget', { uuid: c.uuid }), `${c.name} forgotten`)
  }
  async function doFormat(e) {
    e.preventDefault()
    const f = fmt
    fmt = null
    toast('Formatting… this takes up to a minute.', 'info')
    await run(f.device, post('/storage/format', { device: f.device, label: f.label, confirm: true }), `${f.label} is formatted and ready`)
  }

  // ----- Samba -----
  async function installSamba() {
    const ok = await confirmBox({
      title: 'Install file sharing?',
      text: 'This installs Samba (Windows, macOS, Linux, phones) and avahi-daemon (so Macs find the stick by name). About 60 MB of downloads, and Samba uses about 20 MB of memory while on.',
      ok: 'Install',
    })
    if (!ok) return
    const r = await run('install', post('/storage/samba/install'), 'File sharing installed')
    progress = null
    if (r) pw = { password: '', again: '' }
  }
  function setSamba(on) {
    run('samba', post('/storage/samba', { enabled: on }), on ? 'File sharing on' : 'File sharing off')
  }
  async function doPassword(e) {
    e.preventDefault()
    if (pw.password !== pw.again) return toast("The passwords don't match.", 'bad')
    const r = await run('pw', post('/storage/samba/password', { password: pw.password }), 'Password set')
    if (r) pw = null
  }

  function copy(t) {
    navigator.clipboard?.writeText(t).then(() => toast('Copied', 'good'), () => {})
  }

  let host = location.hostname
  let shares = $derived((s?.drives ?? []).flatMap((d) => d.volumes).filter((v) => v.share))
  const usage = (v) => (v.used != null && v.avail != null ? v.used / (v.used + v.avail) : null)
  const tone = (f) => (f > 0.9 ? 'bad' : f > 0.75 ? 'warn' : 'good')
</script>

<div class="page">
  <div class="page-head">
    <div>
      <h1>Storage</h1>
      <p>USB drives and SSDs, shared on your network</p>
    </div>
    <button class="btn" onclick={load}><Icon name="refresh" size={16} />Refresh</button>
  </div>

  {#if !s}
    <div class="card skeleton" style="height:180px"></div>
  {:else}
    {#if !s.helper_installed}
      <div class="note">The storage helper isn't installed on this stick. Run the installer again (see docs/install.md).</div>
    {/if}

    <!-- USB port -->
    <div class="card">
      <div class="card-head">
        <h2>USB port</h2>
        <span class="pill {s.usb_role === 'host' ? 'good' : ''}">{s.usb_role === 'host' ? 'Host mode' : s.usb_role === 'device' ? 'Device mode' : 'Unknown'}</span>
      </div>
      {#if s.usb_role === 'device'}
        <p class="muted" style="margin:0 0 14px">
          The port is a USB network link to a computer right now. To plug in a drive, switch it to host mode.
          Most SSDs and hard disks need more power than the stick gives: use a <b>powered USB hub</b> or an adapter with its own power.
        </p>
        <button class="btn primary" onclick={() => setUsb(true)} disabled={!!busy}><Icon name="usb" size={16} />Use the port for drives</button>
      {:else if s.usb_role === 'host'}
        <div class="row wrap" style="gap:14px">
          <label class="row small" style="gap:10px">
            <span class="switch">
              <input type="checkbox" checked={s.usb_host_at_boot} disabled={!!busy} onchange={(e) => setUsbBoot(e.target.checked)} />
              <span></span>
            </span>
            Stay in host mode after a restart
          </label>
          <span class="spacer"></span>
          <button class="btn sm" onclick={() => setUsb(false)} disabled={!!busy}>Back to device mode</button>
        </div>
      {:else}
        <p class="muted" style="margin:0">This stick's USB port can't be switched from here.</p>
      {/if}
    </div>

    <!-- drives -->
    <div class="card flush">
      <div class="card-head"><h2>Drives</h2></div>
      {#each s.drives as d (d.path)}
        <div class="drive">
          <div class="drive-head">
            <div class="ico"><Icon name="disk" /></div>
            <div style="flex:1;min-width:0">
              <b class="ellipsis">{d.model || 'USB drive'}</b>
              <div class="muted small">{bytes(d.size)} · {d.path}</div>
            </div>
            {#if busy === d.path}<Icon name="refresh" class="spin" />{/if}
            <button class="btn ghost sm danger" onclick={() => (fmt = { device: d.path, model: d.model || 'USB drive', label: 'Storage', sure: false })} disabled={!!busy}>Erase and format…</button>
          </div>
          {#each d.volumes as v (v.path)}
            {@const f = usage(v)}
            <div class="vol">
              <div class="row" style="gap:10px">
                <div style="flex:1;min-width:0">
                  <div class="row" style="gap:8px">
                    <b class="ellipsis">{v.cfg?.name ?? v.label ?? v.path}</b>
                    <span class="pill">{v.fstype ?? 'empty'}</span>
                    {#if v.mountpoint}<span class="pill good">Mounted</span>{/if}
                    {#if v.share}<span class="pill accent">Shared</span>{/if}
                  </div>
                  <div class="muted small ellipsis">
                    {bytes(v.size)}{#if v.mountpoint} · {bytes(v.avail)} free · <span class="mono">{v.mountpoint}</span>{/if}
                  </div>
                </div>
                {#if busy === v.uuid}<Icon name="refresh" class="spin" />{/if}
                {#if !v.cfg}
                  {#if v.supported && v.uuid}
                    <button class="btn primary sm" onclick={() => startAdd(v)} disabled={!!busy}><Icon name="plus" size={15} />Use this drive</button>
                  {:else}
                    <span class="muted small">{v.fstype ? `${v.fstype} isn't supported` : 'Not formatted'}: format it to use it</span>
                  {/if}
                {/if}
              </div>
              {#if f != null}<div class="meter {tone(f)}" style="margin-top:10px"><i style="width:{f * 100}%"></i></div>{/if}
              {#if v.error}<div class="note" style="margin-top:10px">{v.error}</div>{/if}
              {#if v.cfg}
                <div class="opts">
                  <label class="opt"><span class="switch"><input type="checkbox" checked={v.cfg.mount} disabled={!!busy} onchange={(e) => setOpt(v, 'mount', e.target.checked)} /><span></span></span>Mounted</label>
                  <label class="opt" class:off={!s.samba.enabled}><span class="switch"><input type="checkbox" checked={v.cfg.share} disabled={!!busy} onchange={(e) => setOpt(v, 'share', e.target.checked)} /><span></span></span>Shared</label>
                  <label class="opt"><span class="switch"><input type="checkbox" checked={v.cfg.readonly} disabled={!!busy || !v.cfg.share} onchange={(e) => setOpt(v, 'readonly', e.target.checked)} /><span></span></span>Read-only share</label>
                  {#if v.unix}
                    <label class="opt"><span class="switch"><input type="checkbox" checked={v.cfg.timemachine} disabled={!!busy || !v.cfg.share} onchange={(e) => setOpt(v, 'timemachine', e.target.checked)} /><span></span></span>Time Machine</label>
                  {/if}
                  <span class="spacer"></span>
                  <button class="btn ghost sm" onclick={() => (rename = { uuid: v.uuid, name: v.cfg.name })} disabled={!!busy}><Icon name="edit" size={14} />Rename</button>
                  <button class="btn ghost sm" onclick={() => forget(v.cfg)} disabled={!!busy}>Forget</button>
                </div>
              {/if}
            </div>
          {/each}
        </div>
      {:else}
        <div class="empty">
          <Icon name="disk" size={30} />
          {#if s.usb_role === 'device'}Switch the USB port to host mode, then plug in a drive.{:else}No USB drive found. Plug one in (through a powered hub for SSDs and hard disks).{/if}
        </div>
      {/each}
      {#if s.missing.length}
        <div class="list">
          {#each s.missing as c (c.uuid)}
            <div class="list-item">
              <Icon name="disk" class="muted" />
              <div style="flex:1"><b>{c.name}</b><div class="muted small">Not plugged in. It mounts by itself when you plug it in.</div></div>
              <button class="btn ghost sm" onclick={() => forget(c)} disabled={!!busy}>Forget</button>
            </div>
          {/each}
        </div>
      {/if}
    </div>

    <!-- sharing -->
    <div class="card">
      <div class="card-head">
        <h2>File sharing (Samba)</h2>
        {#if s.samba.installed}
          <label class="switch" title="File sharing">
            <input type="checkbox" checked={s.samba.enabled} disabled={!!busy} onchange={(e) => setSamba(e.target.checked)} />
            <span></span>
          </label>
        {/if}
      </div>
      {#if !s.samba.installed}
        <p class="muted" style="margin:0 0 14px">
          Share the drives with computers and phones on your network: Finder on a Mac, File Explorer on Windows,
          the Files app on iPhone and Android, and any Linux file manager. Sharing works only on your home network, never over the mobile network.
        </p>
        {#if progress && busy === 'install'}
          <div class="row small" style="margin-bottom:8px"><Icon name="refresh" class="spin" size={15} /><span class="ellipsis" style="flex:1">{progress.status ?? progress.label}{progress.package ? ` · ${progress.package}` : ''}</span><span class="muted">{progress.percentage}%</span></div>
          <div class="meter" style="margin-bottom:14px"><i style="width:{progress.percentage}%"></i></div>
        {/if}
        <button class="btn primary" onclick={installSamba} disabled={!!busy}><Icon name="download" size={16} />{busy === 'install' ? 'Installing…' : 'Install file sharing'}</button>
      {:else}
        <dl class="kv">
          <dt>Status</dt>
          <dd>
            {#if !s.samba.enabled}Off{:else if s.samba.active}<span class="pill good"><span class="dot good"></span>Running</span>{:else}<span class="pill warn">Not running</span>{/if}
          </dd>
          <dt>Sign in as</dt>
          <dd><b>{s.owner}</b> · {#if s.samba.password_set}password set{:else}<span class="warn-text">no password yet</span>{/if}
            <button class="btn ghost sm" onclick={() => (pw = { password: '', again: '' })}>{s.samba.password_set ? 'Change' : 'Set password'}</button></dd>
          <dt>Found by name</dt>
          <dd>{s.samba.discovery ? `Yes, as ${app.hostname}.local` : 'No: use the address below'}</dd>
        </dl>
        {#if s.samba.enabled && !s.samba.password_set}
          <div class="note" style="margin-top:14px">Set a password before connecting. It is separate from the stick's login password.</div>
        {/if}
        {#if s.samba.enabled}
          {#if shares.length}
            <div class="shares">
              {#each shares as v (v.uuid)}
                <div class="share">
                  <b>{v.share}</b>
                  <div class="addr"><span class="muted small">Mac, Linux</span><code>smb://{host}/{v.share}</code><button class="btn ghost icon sm" title="Copy" onclick={() => copy(`smb://${host}/${v.share}`)}><Icon name="copy" size={14} /></button></div>
                  <div class="addr"><span class="muted small">Windows</span><code>\\{host}\{v.share}</code><button class="btn ghost icon sm" title="Copy" onclick={() => copy(`\\\\${host}\\${v.share}`)}><Icon name="copy" size={14} /></button></div>
                </div>
              {/each}
            </div>
          {:else}
            <p class="muted" style="margin:14px 0 0">No drive is shared yet. Add a drive above and leave <b>Shared</b> on.</p>
          {/if}
        {/if}
      {/if}
    </div>
  {/if}
</div>

{#if add}
  <Modal title="Use this drive" onclose={() => (add = null)}>
    <form id="af" class="stack" onsubmit={doAdd}>
      <label class="field">Name<input bind:value={add.name} required maxlength="32" pattern="[A-Za-z0-9 _\-]+" /></label>
      <label class="row small" style="gap:10px"><span class="switch"><input type="checkbox" bind:checked={add.share} /><span></span></span>Share it on the network</label>
      <p class="muted small" style="margin:0">It is mounted at /srv/storage and mounts by itself whenever it is plugged in. Nothing on it is changed.</p>
    </form>
    {#snippet footer()}
      <button class="btn" onclick={() => (add = null)}>Cancel</button>
      <button class="btn primary" form="af" disabled={busy === add.uuid}>Use drive</button>
    {/snippet}
  </Modal>
{/if}

{#if rename}
  <Modal title="Rename drive" onclose={() => (rename = null)}>
    <form id="rf" class="stack" onsubmit={doRename}>
      <label class="field">Name<input bind:value={rename.name} required maxlength="32" pattern="[A-Za-z0-9 _\-]+" /></label>
      <p class="muted small" style="margin:0">The share and the folder under /srv/storage take the new name.</p>
    </form>
    {#snippet footer()}
      <button class="btn" onclick={() => (rename = null)}>Cancel</button>
      <button class="btn primary" form="rf">Rename</button>
    {/snippet}
  </Modal>
{/if}

{#if fmt}
  <Modal title="Erase {fmt.model}?" onclose={() => (fmt = null)}>
    <form id="ff" class="stack" onsubmit={doFormat}>
      <p style="margin:0">Everything on <b>{fmt.model}</b> ({fmt.device}) is deleted. The stick makes one partition with the Linux ext4 filesystem: the fastest and safest choice for a drive that stays on the stick. Computers reach it over file sharing.</p>
      <label class="field">Name<input bind:value={fmt.label} required maxlength="32" pattern="[A-Za-z0-9 _\-]+" /></label>
      <label class="row small" style="gap:10px"><input type="checkbox" bind:checked={fmt.sure} />I understand everything on this drive will be erased</label>
    </form>
    {#snippet footer()}
      <button class="btn" onclick={() => (fmt = null)}>Cancel</button>
      <button class="btn danger solid" form="ff" disabled={!fmt.sure}>Erase and format</button>
    {/snippet}
  </Modal>
{/if}

{#if pw}
  <Modal title="File-sharing password" onclose={() => (pw = null)}>
    <form id="pf" class="stack" onsubmit={doPassword}>
      <p class="muted small" style="margin:0">Computers ask for this when they connect, with the user name <b>{s.owner}</b>. It is separate from the stick's login password.</p>
      <!-- svelte-ignore a11y_autofocus -->
      <label class="field">Password<input type="password" bind:value={pw.password} minlength="8" maxlength="127" required autocomplete="new-password" autofocus /></label>
      <label class="field">Again<input type="password" bind:value={pw.again} minlength="8" maxlength="127" required autocomplete="new-password" /></label>
    </form>
    {#snippet footer()}
      <button class="btn" onclick={() => (pw = null)}>Cancel</button>
      <button class="btn primary" form="pf" disabled={busy === 'pw'}>Set password</button>
    {/snippet}
  </Modal>
{/if}

<style>
  .drive { border-top: 1px solid var(--line); }
  .drive-head { display: flex; align-items: center; gap: 12px; padding: 14px 16px; }
  .ico { width: 38px; height: 38px; border-radius: 11px; display: grid; place-items: center; background: var(--accent-soft); color: var(--accent); flex: none; }
  .vol { margin: 0 16px 14px 66px; padding: 12px 14px; border-radius: 12px; background: var(--panel-2); border: 1px solid var(--line); }
  .opts { display: flex; flex-wrap: wrap; align-items: center; gap: 8px 18px; margin-top: 12px; }
  .opt { display: flex; align-items: center; gap: 8px; font-size: 13px; font-weight: 550; color: var(--text-2); }
  .opt.off { opacity: 0.55; }
  .shares { display: grid; gap: 10px; margin-top: 16px; }
  .share { padding: 12px 14px; border-radius: 12px; background: var(--panel-2); border: 1px solid var(--line); display: grid; gap: 6px; }
  .addr { display: grid; grid-template-columns: 82px 1fr auto; align-items: center; gap: 8px; }
  .addr code { font-size: 13px; overflow-wrap: anywhere; }
  .warn-text { color: var(--warn); font-weight: 600; }
  @media (max-width: 760px) {
    .vol { margin-left: 16px; }
  }
</style>
