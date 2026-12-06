<script>
  import Icon from './Icon.svelte'
  let { title, onclose, children, footer, width = 440 } = $props()

  function key(e) {
    if (e.key === 'Escape') onclose?.()
  }
</script>

<svelte:window onkeydown={key} />

<div class="backdrop" role="presentation" onclick={(e) => e.target === e.currentTarget && onclose?.()}>
  <div class="modal fade-in" role="dialog" aria-modal="true" aria-label={title} style="max-width:{width}px">
    <div class="head">
      <h2>{title}</h2>
      <button class="btn ghost icon sm" onclick={() => onclose?.()} aria-label="Close"><Icon name="x" /></button>
    </div>
    <div class="body">{@render children?.()}</div>
    {#if footer}<div class="foot">{@render footer()}</div>{/if}
  </div>
</div>

<style>
  .backdrop {
    position: fixed; inset: 0; z-index: 50; display: grid; place-items: center; padding: 16px;
    background: rgba(5, 7, 12, 0.55); backdrop-filter: blur(4px);
  }
  .modal {
    width: 100%; background: var(--panel); border: 1px solid var(--line); border-radius: 18px;
    box-shadow: var(--shadow); max-height: calc(100vh - 32px); display: flex; flex-direction: column;
  }
  .head { display: flex; align-items: center; padding: 16px 16px 4px 20px; }
  .head h2 { flex: 1; }
  .body { padding: 10px 20px 18px; overflow: auto; display: grid; gap: 14px; color: var(--text-2); }
  .foot { display: flex; justify-content: flex-end; gap: 10px; padding: 14px 20px; border-top: 1px solid var(--line); }
</style>
