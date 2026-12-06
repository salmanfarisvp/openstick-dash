<script>
  import { app } from '../lib/state.svelte.js'
  import Icon from '../lib/Icon.svelte'

  const ITEMS = [
    { id: 'contacts', label: 'Contacts', icon: 'users', sub: 'People you text' },
    { id: 'storage', label: 'Storage', icon: 'disk', sub: 'USB drives and file sharing' },
    { id: 'services', label: 'Services', icon: 'server', sub: 'Start, stop, logs' },
    { id: 'updates', label: 'Updates', icon: 'package', sub: 'Packages and software' },
    { id: 'system', label: 'System', icon: 'settings', sub: 'Power, device, logs' },
  ]
</script>

<div class="page">
  <div class="page-head"><div><h1>More</h1><p>{app.hostname}</p></div></div>
  <div class="card flush list">
    {#each ITEMS as i}
      <a class="list-item click item" href="#/{i.id}">
        <div class="ico"><Icon name={i.icon} /></div>
        <div style="flex:1"><b>{i.label}</b><div class="muted small">{i.sub}</div></div>
        <Icon name="chevron" class="muted" />
      </a>
    {/each}
    <a class="list-item click item" href="http://{location.hostname}:8080/" target="_blank" rel="noreferrer">
      <div class="ico"><Icon name="camera" /></div>
      <div style="flex:1"><b>Camera</b><div class="muted small">Opens the camera page</div></div>
      <Icon name="external" class="muted" />
    </a>
  </div>
</div>

<style>
  .item { color: inherit; text-decoration: none !important; padding: 14px 16px; }
  .ico { width: 38px; height: 38px; border-radius: 11px; display: grid; place-items: center; background: var(--accent-soft); color: var(--accent); }
</style>
