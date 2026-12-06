<script>
  import { onMount } from 'svelte'
  import { api, act, confirmBox, onEvent, when, toast } from '../lib/state.svelte.js'
  import Icon from '../lib/Icon.svelte'

  let up = $state(null)
  let progress = $state(null)
  let running = $state('')
  let q = $state('')
  let results = $state(null)
  let searching = $state(false)

  onMount(() => {
    api('/apt/updates').then((r) => (up = r)).catch((e) => toast(e.message, 'bad'))
    return onEvent((m) => {
      if (m.type === 'apt') {
        progress = m.data
        if (m.data.done) setTimeout(() => { if (progress?.done) progress = null }, 2500)
      }
    })
  })

  async function check() {
    running = 'check'
    const r = await act(() => api('/apt/refresh', { method: 'POST' }))
    if (r) { up = r; toast(r.packages.length ? `${r.packages.length} update${r.packages.length === 1 ? '' : 's'} available` : 'Everything is up to date', 'good') }
    running = ''
  }

  async function installAll() {
    const n = up.packages.length
    if (!(await confirmBox({ title: `Install ${n} update${n === 1 ? '' : 's'}?`, text: 'This can take several minutes on the stick. Keep it powered; the page shows progress.', ok: 'Install' }))) return
    running = 'upgrade'
    const r = await act(() => api('/apt/upgrade', { method: 'POST', body: { ids: [] } }), 'Updates installed')
    if (r) up = await api('/apt/updates')
    running = ''
  }

  async function search(e) {
    e?.preventDefault()
    if (q.trim().length < 2) return
    searching = true
    results = await act(() => api(`/apt/search?q=${encodeURIComponent(q.trim())}`)) ?? results
    searching = false
  }

  async function pkgAction(p, what) {
    const verb = what === 'install' ? 'Install' : 'Remove'
    if (!(await confirmBox({ title: `${verb} ${p.name}?`, text: what === 'install' ? `${p.summary}\n\nIts dependencies are installed too.` : 'Packages that only it needed are removed too.', ok: verb, danger: what === 'remove' }))) return
    running = p.id
    const r = await act(() => api(`/apt/${what}`, { method: 'POST', body: { id: p.id } }), `${p.name} ${what === 'install' ? 'installed' : 'removed'}`)
    running = ''
    if (r) search()
  }

  const TONE = { security: 'bad', important: 'warn', bugfix: 'accent' }
  let security = $derived((up?.packages ?? []).filter((p) => p.info === 'security').length)
</script>

<div class="page">
  <div class="page-head">
    <div>
      <h1>Updates</h1>
      <p>Debian packages, through PackageKit</p>
    </div>
    <button class="btn primary" onclick={check} disabled={!!running}>
      <Icon name="refresh" size={16} class={running === 'check' ? 'spin' : ''} />Check for updates
    </button>
  </div>

  {#if progress}
    <div class="card prog fade-in">
      <div class="row">
        <Icon name={progress.done ? (progress.error ? 'alert' : 'check') : 'refresh'} class={progress.done ? '' : 'spin'} />
        <b>{progress.label}</b>
        <span class="muted ellipsis" style="flex:1">{progress.status ?? ''}{progress.package ? ` · ${progress.package}` : ''}</span>
        <span class="muted">{progress.percentage}%</span>
      </div>
      <div class="meter"><i style="width:{progress.percentage}%"></i></div>
    </div>
  {/if}

  <div class="card flush">
    <div class="card-head">
      <h2>Available updates</h2>
      {#if up?.checked}<span class="sub">Checked {when(up.checked)}</span>{/if}
      {#if up?.packages.length}
        <button class="btn primary sm" onclick={installAll} disabled={!!running}><Icon name="download" size={15} />Install all</button>
      {/if}
    </div>
    {#if up === null}
      <div style="padding:16px"><div class="skeleton" style="height:60px"></div></div>
    {:else if !up.checked}
      <div class="empty"><Icon name="package" size={30} />Check for updates to see what's new.</div>
    {:else if !up.packages.length}
      <div class="empty"><Icon name="check" size={30} />Everything is up to date.</div>
    {:else}
      {#if security}<div class="note" style="margin:0 16px 12px">{security} security update{security === 1 ? '' : 's'}: install these soon.</div>{/if}
      <div class="list">
        {#each up.packages as p (p.id)}
          <div class="list-item">
            <Icon name="package" class="muted" />
            <div class="ellipsis" style="flex:1">
              <div class="row" style="gap:8px"><b>{p.name}</b><span class="muted small mono">{p.version}</span></div>
              <div class="muted small ellipsis">{p.summary}</div>
            </div>
            {#if TONE[p.info]}<span class="pill {TONE[p.info]}">{p.info}</span>{/if}
          </div>
        {/each}
      </div>
    {/if}
  </div>

  <div class="card flush">
    <div class="card-head"><h2>Find and install software</h2></div>
    <form class="row" style="padding:0 16px 14px" onsubmit={search}>
      <input placeholder="Package name, e.g. htop" bind:value={q} />
      <button class="btn" disabled={searching || q.trim().length < 2}><Icon name={searching ? 'refresh' : 'search'} class={searching ? 'spin' : ''} size={16} />Search</button>
    </form>
    {#if results}
      <div class="list">
        {#each results as p (p.id)}
          <div class="list-item">
            <div class="ellipsis" style="flex:1">
              <div class="row" style="gap:8px"><b>{p.name}</b><span class="muted small mono">{p.version}</span></div>
              <div class="muted small ellipsis">{p.summary}</div>
            </div>
            {#if running === p.id}<Icon name="refresh" class="spin" />{/if}
            {#if p.info === 'installed'}
              <span class="pill good">Installed</span>
              <button class="btn sm danger" disabled={!!running} onclick={() => pkgAction(p, 'remove')}>Remove</button>
            {:else}
              <button class="btn sm" disabled={!!running} onclick={() => pkgAction(p, 'install')}>Install</button>
            {/if}
          </div>
        {:else}
          <div class="empty small">No packages found.</div>
        {/each}
      </div>
    {/if}
  </div>
</div>

<style>
  .prog { display: grid; gap: 12px; }
</style>
