<script>
  import { onMount } from 'svelte'
  import { app, api, go, connectEvents, disconnectEvents, refreshUnread } from './lib/state.svelte.js'
  import Icon from './lib/Icon.svelte'
  import Modal from './lib/Modal.svelte'
  import Login from './pages/Login.svelte'
  import Overview from './pages/Overview.svelte'
  import Messages from './pages/Messages.svelte'
  import Contacts from './pages/Contacts.svelte'
  import Mobile from './pages/Mobile.svelte'
  import Wifi from './pages/Wifi.svelte'
  import Storage from './pages/Storage.svelte'
  import Services from './pages/Services.svelte'
  import Updates from './pages/Updates.svelte'
  import System from './pages/System.svelte'
  import More from './pages/More.svelte'

  const NAV = [
    { id: 'overview', label: 'Overview', icon: 'home' },
    { id: 'messages', label: 'Messages', icon: 'message' },
    { id: 'contacts', label: 'Contacts', icon: 'users' },
    { id: 'mobile', label: 'Mobile', icon: 'antenna' },
    { id: 'wifi', label: 'Wi-Fi', icon: 'wifi' },
    { id: 'storage', label: 'Storage', icon: 'disk' },
    { id: 'services', label: 'Services', icon: 'server' },
    { id: 'updates', label: 'Updates', icon: 'package' },
    { id: 'system', label: 'System', icon: 'settings' },
  ]
  const BOTTOM = ['overview', 'messages', 'mobile', 'wifi']
  const PAGES = { overview: Overview, messages: Messages, contacts: Contacts, mobile: Mobile, wifi: Wifi, storage: Storage, services: Services, updates: Updates, system: System, more: More }

  let page = $derived(PAGES[app.route[0]] ?? Overview)
  let current = $derived(app.route[0] in PAGES ? app.route[0] : 'overview')
  let inMore = $derived(!BOTTOM.includes(current))

  onMount(async () => {
    try {
      const s = await api('/session')
      app.user = s.user
      app.hostname = s.hostname
    } catch {}
    app.checked = true
  })

  $effect(() => {
    if (app.user) {
      connectEvents()
      refreshUnread()
    } else {
      disconnectEvents()
    }
  })

  $effect(() => {
    document.title = (app.unread ? `(${app.unread}) ` : '') + 'OpenStick' + (app.hostname ? ` · ${app.hostname}` : '')
  })

  function signal(s) {
    return s?.battery
  }
</script>

{#if !app.checked}
  <div class="boot"><div class="logo-mark"></div></div>
{:else if !app.user}
  <Login />
{:else}
  <div class="shell">
    <aside class="side">
      <div class="brand">
        <div class="logo-mark"></div>
        <div class="ellipsis">
          <div class="name">OpenStick</div>
          <div class="host ellipsis">{app.hostname}</div>
        </div>
      </div>
      <nav>
        {#each NAV as n}
          <a href="#/{n.id}" class:active={current === n.id}>
            <Icon name={n.icon} />
            <span>{n.label}</span>
            {#if n.id === 'messages' && app.unread}<b class="badge">{app.unread}</b>{/if}
          </a>
        {/each}
      </nav>
      <div class="side-foot">
        <div class="row small muted">
          <span class="dot" class:good={app.live} class:bad={!app.live}></span>
          {app.live ? 'Live' : 'Reconnecting…'}
          {#if app.stats?.battery != null}
            <span class="spacer"></span>
            <Icon name={app.stats.battery_status === 'Charging' ? 'bolt' : 'battery'} size={14} />
            {signal(app.stats)}%
          {/if}
        </div>
      </div>
    </aside>

    <main>
      {#key current}
        {@const Page = page}
        <Page />
      {/key}
    </main>

    <nav class="bottom">
      {#each NAV.filter((n) => BOTTOM.includes(n.id)) as n}
        <a href="#/{n.id}" class:active={current === n.id}>
          <span class="ico">
            <Icon name={n.icon} size={21} />
            {#if n.id === 'messages' && app.unread}<b class="badge">{app.unread}</b>{/if}
          </span>
          <span>{n.label}</span>
        </a>
      {/each}
      <a href="#/more" class:active={inMore}>
        <span class="ico"><Icon name="more" size={21} /></span>
        <span>More</span>
      </a>
    </nav>
  </div>
{/if}

<div class="toasts">
  {#each app.toasts as t (t.id)}
    <div class="toast fade-in {t.kind}">
      <Icon name={t.kind === 'bad' ? 'alert' : t.kind === 'good' ? 'check' : t.kind === 'accent' ? 'message' : 'info'} size={16} />
      <span>{t.msg}</span>
    </div>
  {/each}
</div>

{#if app.confirm}
  {@const c = app.confirm}
  <Modal title={c.title} onclose={() => c.resolve(false)}>
    <p style="margin:0">{c.text}</p>
    {#snippet footer()}
      <button class="btn" onclick={() => c.resolve(false)}>Cancel</button>
      <button class="btn {c.danger ? 'danger solid' : 'primary'}" onclick={() => c.resolve(true)}>{c.ok}</button>
    {/snippet}
  </Modal>
{/if}

<style>
  .boot { height: 100%; display: grid; place-items: center; }
  .boot .logo-mark { width: 44px; height: 44px; animation: pulse 1.2s ease-in-out infinite; }
  @keyframes pulse { 50% { opacity: 0.4; } }

  .shell { display: grid; grid-template-columns: 236px 1fr; height: 100%; }
  .side {
    display: flex; flex-direction: column; gap: 8px; padding: 18px 12px;
    background: var(--bg-2); border-right: 1px solid var(--line); height: 100vh; position: sticky; top: 0;
  }
  .brand { display: flex; align-items: center; gap: 11px; padding: 4px 8px 16px; }
  .name { font-weight: 700; letter-spacing: -0.01em; }
  .host { font-size: 12px; color: var(--muted); }
  :global(.logo-mark) {
    width: 34px; height: 34px; flex: none; border-radius: 10px;
    background: url('/favicon.svg') center / cover;
    box-shadow: 0 4px 14px rgba(88, 104, 245, 0.35);
  }
  nav { display: grid; gap: 2px; }
  .side nav a {
    display: flex; align-items: center; gap: 11px; height: 38px; padding: 0 11px; border-radius: 10px;
    color: var(--text-2); font-weight: 550; text-decoration: none; transition: background 0.12s, color 0.12s;
  }
  .side nav a:hover { background: var(--hover); color: var(--text); }
  .side nav a.active { background: var(--accent-soft); color: var(--accent); }
  .side nav a span { flex: 1; }
  .badge {
    min-width: 20px; height: 20px; padding: 0 6px; border-radius: 99px; background: var(--accent-2); color: #fff;
    font-size: 11.5px; font-weight: 700; display: grid; place-items: center;
  }
  .side-foot { margin-top: auto; padding: 10px; border-top: 1px solid var(--line); }
  main { min-width: 0; overflow-y: auto; height: 100vh; }

  .bottom { display: none; }

  @media (max-width: 760px) {
    .shell { grid-template-columns: 1fr; }
    .side { display: none; }
    main { height: auto; min-height: 100vh; overflow: visible; }
    .bottom {
      display: grid; grid-template-columns: repeat(5, 1fr); position: fixed; left: 0; right: 0; bottom: 0; z-index: 40;
      background: color-mix(in srgb, var(--bg-2) 88%, transparent); backdrop-filter: blur(14px);
      border-top: 1px solid var(--line); padding: 6px 4px calc(6px + env(safe-area-inset-bottom));
    }
    .bottom a {
      display: grid; justify-items: center; gap: 2px; padding: 4px 0; font-size: 11px; font-weight: 600;
      color: var(--muted); text-decoration: none;
    }
    .bottom a.active { color: var(--accent); }
    .ico { position: relative; display: grid; place-items: center; }
    .ico .badge { position: absolute; top: -6px; right: -12px; height: 17px; min-width: 17px; font-size: 10px; }
  }

  .toasts {
    position: fixed; z-index: 60; right: 18px; bottom: 18px; display: grid; gap: 8px; max-width: min(380px, calc(100vw - 36px));
  }
  .toast {
    display: flex; align-items: flex-start; gap: 10px; padding: 11px 14px; border-radius: 12px;
    background: var(--panel); border: 1px solid var(--line-2); box-shadow: var(--shadow); font-size: 13.5px;
  }
  .toast :global(svg) { margin-top: 2px; flex: none; }
  .toast.good :global(svg) { color: var(--good); }
  .toast.bad { border-color: color-mix(in srgb, var(--bad) 40%, var(--line)); }
  .toast.bad :global(svg) { color: var(--bad); }
  .toast.accent :global(svg) { color: var(--accent); }
  @media (max-width: 760px) {
    .toasts { left: 12px; right: 12px; bottom: calc(76px + env(safe-area-inset-bottom)); max-width: none; }
  }
</style>
