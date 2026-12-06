<script>
  // Signal bars for a 0–100 quality value.
  let { value = 0, size = 20 } = $props()
  let n = $derived(value >= 75 ? 4 : value >= 50 ? 3 : value >= 25 ? 2 : value > 0 ? 1 : 0)
  let tone = $derived(n >= 3 ? 'var(--good)' : n === 2 ? 'var(--warn)' : 'var(--bad)')
</script>

<svg width={size} height={size} viewBox="0 0 20 20" aria-label="{value}% signal">
  {#each [0, 1, 2, 3] as i}
    <rect x={1 + i * 5} y={14 - i * 4} width="3.4" height={5 + i * 4} rx="1.2"
      style="fill:{i < n ? tone : 'var(--line-2)'}" />
  {/each}
</svg>
