<script>
  import { onMount, tick } from 'svelte'
  import { app, api, act, go, toast, confirmBox, onEvent, when, fullTime, colorFor, initials, prettyNumber, refreshUnread } from '../lib/state.svelte.js'
  import Icon from '../lib/Icon.svelte'
  import Modal from '../lib/Modal.svelte'

  let threads = $state(null)
  let contacts = $state([])
  let messages = $state([])
  let loadingThread = $state(false)
  let filter = $state('')
  let text = $state('')
  let newNumber = $state('')
  let sending = $state(false)
  let scroller = $state()
  let addContact = $state(null)

  let sel = $derived(app.route[1] ?? null)
  let isNew = $derived(sel === 'new')
  let byNumber = $derived(Object.fromEntries(contacts.map((c) => [c.number, c])))
  let current = $derived(sel && !isNew ? threads?.find((t) => t.number === sel) : null)
  let currentName = $derived(sel && !isNew ? byNumber[sel]?.name ?? null : null)

  let shown = $derived.by(() => {
    const q = filter.trim().toLowerCase()
    if (!threads) return []
    if (!q) return threads
    return threads.filter((t) => (t.name ?? '').toLowerCase().includes(q) || t.number.includes(q) || t.last_text.toLowerCase().includes(q))
  })

  let suggestions = $derived.by(() => {
    const q = newNumber.trim().toLowerCase()
    if (!isNew || !q) return []
    return contacts.filter((c) => c.name.toLowerCase().includes(q) || c.number.includes(q)).slice(0, 6)
  })

  // SMS length: 160 GSM characters per text (153 when split), 70 (67) otherwise.
  const GSM = /^[@£$¥èéùìòÇ\nØø\rÅåΔ_ΦΓΛΩΠΨΣΘΞÆæßÉ !"#¤%&'()*+,\-./0-9:;<=>?¡A-ZÄÖÑÜ§¿a-zäöñüà^{}\\[~\]|€]*$/
  let counter = $derived.by(() => {
    if (!text) return ''
    const gsm = GSM.test(text)
    const len = [...text].length
    const one = gsm ? 160 : 70, per = gsm ? 153 : 67
    const parts = len <= one ? 1 : Math.ceil(len / per)
    const left = parts === 1 ? one - len : parts * per - len
    return `${left} · ${parts} SMS${gsm ? '' : ' · Unicode'}`
  })

  async function loadThreads() {
    try { threads = await api('/sms/threads') } catch (e) { toast(e.message, 'bad'); threads ??= [] }
  }

  async function openThread(n) {
    loadingThread = true
    messages = []
    try {
      messages = await api(`/sms/thread/${encodeURIComponent(n)}`)
      if (messages.some((m) => !m.read)) {
        await api(`/sms/thread/${encodeURIComponent(n)}/read`, { method: 'POST' })
        refreshUnread()
        threads = threads?.map((t) => (t.number === n ? { ...t, unread: 0 } : t))
      }
    } catch (e) { toast(e.message, 'bad') }
    loadingThread = false
    await tick()
    scrollDown()
  }

  function scrollDown() {
    if (scroller) scroller.scrollTop = scroller.scrollHeight
  }

  $effect(() => {
    const n = sel
    text = ''
    if (n && n !== 'new') openThread(n)
    else messages = []
  })

  onMount(() => {
    loadThreads()
    api('/contacts').then((c) => (contacts = c)).catch(() => {})
    return onEvent(async (m) => {
      if (m.type === 'sms') {
        const msg = m.data
        if (msg.number === sel) {
          const i = messages.findIndex((x) => x.id === msg.id)
          if (i >= 0) messages[i] = msg
          else {
            messages.push(msg)
            await tick()
            scrollDown()
            if (!msg.outgoing && !document.hidden) {
              api(`/sms/thread/${encodeURIComponent(sel)}/read`, { method: 'POST' }).then(refreshUnread)
            }
          }
        }
        loadThreads()
      } else if (m.type === 'sms_deleted') {
        messages = messages.filter((x) => x.id !== m.data)
        loadThreads()
      } else if (m.type === 'sms_thread_deleted') {
        loadThreads()
      }
    })
  })

  async function send(e) {
    e?.preventDefault()
    const body = text.trim()
    if (!body || sending) return
    const number = isNew ? newNumber.trim() : sel
    if (!number) return toast('Who is it to? Type a number or a contact.', 'bad')
    sending = true
    try {
      const msg = await api('/sms/send', { method: 'POST', body: { number, text: body } })
      text = ''
      if (msg.state === 'failed') toast(msg.error || 'Not sent.', 'bad')
      if (isNew) {
        newNumber = ''
        go('messages', msg.number)
      }
      loadThreads()
    } catch (err) {
      toast(err.message, 'bad')
    }
    sending = false
  }

  function keydown(e) {
    if (e.key === 'Enter' && !e.shiftKey && !e.isComposing) send(e)
  }

  async function retry(m) {
    text = m.text
    await act(() => api(`/sms/message/${m.id}`, { method: 'DELETE' }))
    send()
  }

  async function delMessage(m) {
    if (await confirmBox({ title: 'Delete message?', text: 'It will be removed from the stick.', ok: 'Delete', danger: true }))
      act(() => api(`/sms/message/${m.id}`, { method: 'DELETE' }))
  }

  async function delThread() {
    if (await confirmBox({ title: 'Delete conversation?', text: `All messages with ${currentName ?? prettyNumber(sel)} will be removed from the stick.`, ok: 'Delete', danger: true })) {
      await act(() => api(`/sms/thread/${encodeURIComponent(sel)}`, { method: 'DELETE' }), 'Conversation deleted')
      go('messages')
    }
  }

  async function saveContact(e) {
    e.preventDefault()
    const c = await act(() => api('/contacts', { method: 'POST', body: addContact }), 'Contact saved')
    if (c) {
      contacts = [...contacts, c]
      addContact = null
      loadThreads()
    }
  }

  // Day separators
  function dayLabel(ts) {
    const d = new Date(ts * 1000), now = new Date()
    if (d.toDateString() === now.toDateString()) return 'Today'
    if (d.toDateString() === new Date(now - 86400000).toDateString()) return 'Yesterday'
    return d.toLocaleDateString([], { weekday: 'long', day: 'numeric', month: 'long' })
  }
  let grouped = $derived.by(() => {
    const out = []
    let last = ''
    for (const m of messages) {
      const d = new Date(m.ts * 1000).toDateString()
      if (d !== last) { out.push({ day: dayLabel(m.ts), key: 'd' + m.id }); last = d }
      out.push(m)
    }
    return out
  })
  const STATE = { sending: 'Sending…', sent: 'Sent', failed: 'Not sent', stored: 'Draft', received: '' }
</script>

<div class="msgs" class:has-sel={!!sel}>
  <!-- conversation list -->
  <section class="threads">
    <div class="t-head">
      <h1>Messages</h1>
      <a class="btn primary icon" href="#/messages/new" aria-label="New message" title="New message"><Icon name="plus" /></a>
    </div>
    <div class="search">
      <Icon name="search" size={16} />
      <input placeholder="Search" bind:value={filter} />
    </div>
    <div class="t-list">
      {#if threads === null}
        {#each [1, 2, 3] as _}<div class="t-skel"><div class="skeleton" style="width:44px;height:44px;border-radius:50%"></div><div style="flex:1;display:grid;gap:6px"><div class="skeleton" style="height:14px;width:60%"></div><div class="skeleton" style="height:12px;width:85%"></div></div></div>{/each}
      {:else}
        {#each shown as t (t.number)}
          <a class="t-item" class:active={t.number === sel} class:unread={t.unread} href="#/messages/{encodeURIComponent(t.number)}">
            <div class="avatar" style="background:{colorFor(t.number)}">{initials(t.name, t.number)}</div>
            <div class="t-body">
              <div class="row"><span class="t-name ellipsis">{t.name ?? prettyNumber(t.number)}</span><span class="t-time">{when(t.last_ts)}</span></div>
              <div class="row">
                <span class="t-last ellipsis">
                  {#if t.last_state === 'failed'}<span class="bad-text">Not sent · </span>{:else if t.last_outgoing}You: {/if}{t.last_text}
                </span>
                {#if t.unread}<span class="t-badge">{t.unread}</span>{/if}
              </div>
            </div>
          </a>
        {:else}
          <div class="empty">
            <Icon name="message" size={30} />
            {filter ? 'Nothing matches.' : 'No messages yet.'}
          </div>
        {/each}
      {/if}
    </div>
  </section>

  <!-- conversation -->
  <section class="convo">
    {#if !sel}
      <div class="empty grow">
        <div class="big-ico"><Icon name="message" size={30} /></div>
        <h2 style="color:var(--text)">Your messages</h2>
        <p style="margin:0">Pick a conversation, or start a new one.</p>
        <a class="btn primary" href="#/messages/new"><Icon name="plus" size={16} />New message</a>
      </div>
    {:else}
      <header class="c-head">
        <a class="btn ghost icon back" href="#/messages" aria-label="Back"><Icon name="back" /></a>
        {#if isNew}
          <div class="to">
            <span class="muted">To</span>
            <!-- svelte-ignore a11y_autofocus -->
            <input bind:value={newNumber} placeholder="Name or number, e.g. +91 77366 26642" autofocus />
            {#if suggestions.length}
              <div class="suggest">
                {#each suggestions as c}
                  <button class="s-item" onclick={() => go('messages', c.number)}>
                    <div class="avatar sm" style="background:{colorFor(c.number)}">{initials(c.name, c.number)}</div>
                    <span>{c.name}</span><span class="muted small">{prettyNumber(c.number)}</span>
                  </button>
                {/each}
              </div>
            {/if}
          </div>
        {:else}
          <div class="avatar" style="background:{colorFor(sel)}">{initials(currentName, sel)}</div>
          <div class="ellipsis" style="flex:1">
            <div class="c-name ellipsis">{currentName ?? prettyNumber(sel)}</div>
            <div class="muted small">{currentName ? prettyNumber(sel) : current ? `${current.count} messages` : ''}</div>
          </div>
          {#if !currentName && /^\+?\d{5,}$/.test(sel)}
            <button class="btn ghost icon" title="Add to contacts" aria-label="Add to contacts" onclick={() => (addContact = { name: '', number: sel, note: '' })}><Icon name="userPlus" /></button>
          {/if}
          <button class="btn ghost icon" title="Delete conversation" aria-label="Delete conversation" onclick={delThread}><Icon name="trash" /></button>
        {/if}
      </header>

      <div class="c-body" bind:this={scroller}>
        {#if loadingThread}
          <div class="empty"><Icon name="refresh" class="spin" /></div>
        {:else if isNew}
          <div class="empty grow"><p style="margin:0">Type the number with country code, or start typing a contact's name.</p></div>
        {/if}
        {#each grouped as m (m.key ?? m.id)}
          {#if m.day}
            <div class="day"><span>{m.day}</span></div>
          {:else}
            <div class="msg" class:out={m.outgoing} class:failed={m.state === 'failed'}>
              <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
              <div class="bubble" tabindex="0" title={fullTime(m.ts)}>{m.text}</div>
              <div class="meta">
                {new Date(m.ts * 1000).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' })}
                {#if m.outgoing && STATE[m.state]}· <span class:bad-text={m.state === 'failed'}>{STATE[m.state]}</span>{/if}
                {#if m.state === 'failed'}
                  <button class="link" onclick={() => retry(m)}>Try again</button>
                {/if}
                <button class="link del" onclick={() => delMessage(m)} aria-label="Delete message"><Icon name="trash" size={13} /></button>
              </div>
              {#if m.error}<div class="err small">{m.error}</div>{/if}
            </div>
          {/if}
        {/each}
      </div>

      <form class="composer" onsubmit={send}>
        <div class="field-wrap">
          <textarea rows="1" placeholder="Text message" bind:value={text} onkeydown={keydown}
            oninput={(e) => { e.target.style.height = 'auto'; e.target.style.height = Math.min(e.target.scrollHeight, 160) + 'px' }}></textarea>
          {#if counter}<span class="count">{counter}</span>{/if}
        </div>
        <button class="btn primary icon send" disabled={!text.trim() || sending} aria-label="Send">
          <Icon name={sending ? 'refresh' : 'send'} class={sending ? 'spin' : ''} />
        </button>
      </form>
    {/if}
  </section>
</div>

{#if addContact}
  <Modal title="Add to contacts" onclose={() => (addContact = null)}>
    <form id="ac" class="stack" onsubmit={saveContact}>
      <!-- svelte-ignore a11y_autofocus -->
      <label class="field">Name<input bind:value={addContact.name} required autofocus /></label>
      <label class="field">Number<input bind:value={addContact.number} required /></label>
    </form>
    {#snippet footer()}
      <button class="btn" onclick={() => (addContact = null)}>Cancel</button>
      <button class="btn primary" form="ac">Save</button>
    {/snippet}
  </Modal>
{/if}

<style>
  .msgs { display: grid; grid-template-columns: 340px 1fr; height: 100vh; }
  .threads { border-right: 1px solid var(--line); display: flex; flex-direction: column; min-height: 0; background: var(--bg); }
  .t-head { display: flex; align-items: center; padding: 22px 18px 12px; }
  .t-head h1 { flex: 1; }
  .search { position: relative; margin: 0 14px 10px; }
  .search :global(svg) { position: absolute; left: 11px; top: 50%; transform: translateY(-50%); color: var(--muted); }
  .search input { padding-left: 34px; height: 38px; border-radius: 12px; }
  .t-list { overflow-y: auto; flex: 1; padding: 0 8px 12px; }
  .t-skel { display: flex; gap: 12px; padding: 12px; align-items: center; }
  .t-item {
    display: flex; gap: 12px; align-items: center; padding: 11px 10px; border-radius: 12px;
    color: inherit; text-decoration: none !important; transition: background 0.12s;
  }
  .t-item:hover { background: var(--hover); }
  .t-item.active { background: var(--accent-soft); }
  .avatar { width: 44px; height: 44px; }
  .avatar.sm { width: 28px; height: 28px; font-size: 12px; }
  .t-body { flex: 1; min-width: 0; display: grid; gap: 1px; }
  .t-name { flex: 1; font-weight: 600; }
  .t-time { font-size: 12px; color: var(--muted); }
  .t-last { flex: 1; color: var(--muted); font-size: 13.5px; }
  .unread .t-name, .unread .t-last { color: var(--text); font-weight: 650; }
  .unread .t-time { color: var(--accent); font-weight: 600; }
  .t-badge {
    min-width: 20px; height: 20px; padding: 0 6px; border-radius: 99px; background: var(--accent-2); color: #fff;
    font-size: 11.5px; font-weight: 700; display: grid; place-items: center;
  }
  .bad-text { color: var(--bad); }

  .convo { display: flex; flex-direction: column; min-height: 0; min-width: 0; background: var(--bg-2); }
  .grow { flex: 1; align-content: center; }
  .big-ico { width: 64px; height: 64px; border-radius: 20px; display: grid; place-items: center; background: var(--accent-soft); color: var(--accent); }
  .c-head {
    display: flex; align-items: center; gap: 12px; padding: 12px 16px; min-height: 68px;
    border-bottom: 1px solid var(--line); background: var(--bg);
  }
  .c-name { font-weight: 650; font-size: 15.5px; }
  .back { display: none; }
  .to { flex: 1; display: flex; align-items: center; gap: 10px; position: relative; }
  .to input { border: 0; background: transparent; box-shadow: none; padding: 8px 0; font-size: 15px; }
  .suggest {
    position: absolute; top: calc(100% + 8px); left: 24px; right: 0; z-index: 5; background: var(--panel);
    border: 1px solid var(--line-2); border-radius: 12px; box-shadow: var(--shadow); padding: 6px;
  }
  .s-item {
    display: flex; align-items: center; gap: 10px; width: 100%; padding: 8px; border: 0; background: none;
    color: var(--text); font: inherit; border-radius: 8px; cursor: pointer; text-align: left;
  }
  .s-item:hover { background: var(--hover); }
  .s-item span:nth-child(2) { flex: 1; font-weight: 550; }

  .c-body { flex: 1; overflow-y: auto; padding: 18px 20px 8px; display: flex; flex-direction: column; gap: 3px; }
  .day { display: flex; justify-content: center; margin: 14px 0 8px; }
  .day span { font-size: 12px; font-weight: 600; color: var(--muted); background: var(--panel); padding: 3px 12px; border-radius: 99px; border: 1px solid var(--line); }
  .msg { display: grid; justify-items: start; max-width: min(78%, 560px); margin-top: 4px; }
  .msg.out { justify-items: end; align-self: flex-end; }
  .bubble {
    padding: 9px 14px; border-radius: 18px 18px 18px 6px; background: var(--bubble-in); color: var(--text);
    white-space: pre-wrap; word-break: break-word; line-height: 1.45; font-size: 14.5px;
  }
  .bubble:focus { outline: none; }
  .out .bubble { background: var(--bubble-out); color: #fff; border-radius: 18px 18px 6px 18px; }
  .failed .bubble { background: var(--bad-soft); color: var(--text); border: 1px solid color-mix(in srgb, var(--bad) 40%, transparent); }
  .meta { display: flex; align-items: center; gap: 5px; font-size: 11.5px; color: var(--muted); padding: 3px 6px 0; }
  .link { border: 0; background: none; color: var(--accent); font: inherit; font-weight: 600; cursor: pointer; padding: 0 2px; }
  .link.del { color: var(--muted); opacity: 0; transition: opacity 0.15s; display: inline-flex; }
  .msg:hover .link.del, .msg:focus-within .link.del { opacity: 1; }
  .err { color: var(--bad); padding: 2px 6px; max-width: 420px; }

  .composer { display: flex; align-items: flex-end; gap: 10px; padding: 12px 16px 16px; background: var(--bg-2); }
  .field-wrap { flex: 1; position: relative; }
  .composer textarea {
    resize: none; border-radius: 22px; padding: 11px 16px; min-height: 44px; max-height: 160px; line-height: 1.4;
    background: var(--panel); display: block;
  }
  .count { position: absolute; right: 14px; top: -20px; font-size: 11.5px; color: var(--muted); }
  .send { width: 44px; height: 44px; border-radius: 50%; flex: none; }

  @media (max-width: 760px) {
    .msgs { grid-template-columns: 1fr; height: calc(100vh - 66px - env(safe-area-inset-bottom)); }
    .msgs.has-sel .threads { display: none; }
    .msgs:not(.has-sel) .convo { display: none; }
    .back { display: inline-flex; margin-left: -8px; }
    .threads { border-right: 0; }
    .t-head { padding: 18px 14px 10px; }
    .c-body { padding: 14px 12px 6px; }
    .msg { max-width: 86%; }
  }
</style>
