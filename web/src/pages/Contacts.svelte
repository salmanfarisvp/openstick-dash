<script>
  import { onMount } from 'svelte'
  import { api, act, go, confirmBox, colorFor, initials, prettyNumber, toast } from '../lib/state.svelte.js'
  import Icon from '../lib/Icon.svelte'
  import Modal from '../lib/Modal.svelte'

  let contacts = $state(null)
  let q = $state('')
  let edit = $state(null)
  let fileInput = $state()

  async function load() {
    try { contacts = await api('/contacts') } catch (e) { toast(e.message, 'bad'); contacts = [] }
  }
  onMount(load)

  let shown = $derived.by(() => {
    const s = q.trim().toLowerCase()
    const list = contacts ?? []
    return s ? list.filter((c) => c.name.toLowerCase().includes(s) || c.number.includes(s)) : list
  })
  let groups = $derived.by(() => {
    const g = {}
    for (const c of shown) {
      const k = /[a-z]/i.test(c.name[0]) ? c.name[0].toUpperCase() : '#'
      ;(g[k] ??= []).push(c)
    }
    return Object.entries(g).sort(([a], [b]) => (a === '#' ? 1 : b === '#' ? -1 : a.localeCompare(b)))
  })

  async function save(e) {
    e.preventDefault()
    const c = edit
    const r = c.id
      ? await act(() => api(`/contacts/${c.id}`, { method: 'PUT', body: c }), 'Contact saved')
      : await act(() => api('/contacts', { method: 'POST', body: c }), 'Contact added')
    if (r) { edit = null; load() }
  }

  async function remove(c) {
    if (await confirmBox({ title: `Delete ${c.name}?`, text: 'Their messages stay; they just show as a number.', ok: 'Delete', danger: true })) {
      await act(() => api(`/contacts/${c.id}`, { method: 'DELETE' }), 'Contact deleted')
      edit = null
      load()
    }
  }

  async function importFile(e) {
    const f = e.target.files?.[0]
    if (!f) return
    const text = await f.text()
    const r = await act(() => api('/contacts/import', { method: 'POST', body: text }))
    if (r) toast(`Imported ${r.added} contact${r.added === 1 ? '' : 's'}${r.skipped ? `, skipped ${r.skipped}` : ''}.`, 'good')
    e.target.value = ''
    load()
  }
</script>

<div class="page">
  <div class="page-head">
    <div>
      <h1>Contacts</h1>
      <p>{contacts ? `${contacts.length} saved on the stick` : ' '}</p>
    </div>
    <input type="file" accept=".vcf,text/vcard" bind:this={fileInput} onchange={importFile} hidden />
    <button class="btn" onclick={() => fileInput.click()}><Icon name="upload" size={16} />Import vCard</button>
    <a class="btn" href="/api/contacts/export" download><Icon name="download" size={16} />Export</a>
    <button class="btn primary" onclick={() => (edit = { name: '', number: '', note: '' })}><Icon name="plus" size={16} />Add</button>
  </div>

  <div class="search">
    <Icon name="search" size={16} />
    <input placeholder="Search contacts" bind:value={q} />
  </div>

  {#if contacts === null}
    <div class="card"><div class="skeleton" style="height:120px"></div></div>
  {:else if !shown.length}
    <div class="card empty">
      <Icon name="users" size={30} />
      {#if q}Nothing matches “{q}”.{:else}
        <div>No contacts yet. Add one, or import a <b>.vcf</b> file exported from your phone.</div>
      {/if}
    </div>
  {:else}
    {#each groups as [letter, list]}
      <div class="group">
        <div class="letter">{letter}</div>
        <div class="card flush list">
          {#each list as c (c.id)}
            <div class="list-item">
              <div class="avatar" style="background:{colorFor(c.number)}">{initials(c.name, c.number)}</div>
              <div class="ellipsis" style="flex:1">
                <div style="font-weight:600" class="ellipsis">{c.name}</div>
                <div class="muted small">{prettyNumber(c.number)}{c.note ? ` · ${c.note}` : ''}</div>
              </div>
              <button class="btn ghost icon" title="Message" aria-label="Message {c.name}" onclick={() => go('messages', c.number)}><Icon name="message" /></button>
              <button class="btn ghost icon" title="Edit" aria-label="Edit {c.name}" onclick={() => (edit = { ...c })}><Icon name="edit" /></button>
            </div>
          {/each}
        </div>
      </div>
    {/each}
  {/if}
</div>

{#if edit}
  <Modal title={edit.id ? 'Edit contact' : 'New contact'} onclose={() => (edit = null)}>
    <form id="cf" class="stack" onsubmit={save}>
      <!-- svelte-ignore a11y_autofocus -->
      <label class="field">Name<input bind:value={edit.name} required autofocus /></label>
      <label class="field">Number<input bind:value={edit.number} placeholder="+91 …" inputmode="tel" required /></label>
      <label class="field">Note<input bind:value={edit.note} placeholder="Optional" /></label>
    </form>
    {#snippet footer()}
      {#if edit.id}<button class="btn danger" style="margin-right:auto" onclick={() => remove(edit)}><Icon name="trash" size={16} />Delete</button>{/if}
      <button class="btn" onclick={() => (edit = null)}>Cancel</button>
      <button class="btn primary" form="cf">Save</button>
    {/snippet}
  </Modal>
{/if}

<style>
  .search { position: relative; max-width: 420px; }
  .search :global(svg) { position: absolute; left: 12px; top: 50%; transform: translateY(-50%); color: var(--muted); }
  .search input { padding-left: 36px; height: 40px; }
  .group { display: grid; gap: 8px; }
  .letter { font-size: 12px; font-weight: 700; color: var(--accent); padding-left: 6px; }
</style>
