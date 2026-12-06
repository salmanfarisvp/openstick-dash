<script>
  // Tiny area chart for a series of numbers.
  let { values = [], max = null, height = 44, color = 'var(--accent)' } = $props()
  const W = 200

  let path = $derived.by(() => {
    const v = values.length > 1 ? values : [0, 0]
    const top = max ?? Math.max(...v, 1)
    const step = W / (v.length - 1)
    const pts = v.map((y, i) => [i * step, height - 2 - (Math.min(y, top) / top) * (height - 4)])
    const line = pts.map(([x, y], i) => `${i ? 'L' : 'M'}${x.toFixed(1)},${y.toFixed(1)}`).join('')
    return { line, area: `${line}L${W},${height}L0,${height}Z` }
  })
  const id = 'g' + Math.random().toString(36).slice(2, 8)
</script>

<svg viewBox="0 0 {W} {height}" preserveAspectRatio="none" style="width:100%;height:{height}px;display:block">
  <defs>
    <linearGradient {id} x1="0" x2="0" y1="0" y2="1">
      <stop offset="0" style="stop-color:{color};stop-opacity:0.28" />
      <stop offset="1" style="stop-color:{color};stop-opacity:0" />
    </linearGradient>
  </defs>
  <path d={path.area} fill="url(#{id})" />
  <path d={path.line} fill="none" style="stroke:{color}" stroke-width="1.6" vector-effect="non-scaling-stroke" />
</svg>
