<script>
  import { app, api } from '../lib/state.svelte.js'
  import Icon from '../lib/Icon.svelte'

  let user = $state('user')
  let password = $state('')
  let busy = $state(false)
  let error = $state('')

  async function submit(e) {
    e.preventDefault()
    busy = true
    error = ''
    try {
      await api('/login', { method: 'POST', body: { user, password } })
      const s = await api('/session')
      app.hostname = s.hostname
      app.user = s.user
    } catch (err) {
      error = err.message
      password = ''
    }
    busy = false
  }
</script>

<div class="wrap">
  <form class="box fade-in" onsubmit={submit}>
    <div class="logo-mark big"></div>
    <div class="title">
      <h1>OpenStick</h1>
      <p class="muted">Sign in with the stick's own account.</p>
    </div>
    <label class="field">User
      <input bind:value={user} autocomplete="username" autocapitalize="off" spellcheck="false" required />
    </label>
    <label class="field">Password
      <!-- svelte-ignore a11y_autofocus -->
      <input type="password" bind:value={password} autocomplete="current-password" autofocus required />
    </label>
    {#if error}<div class="err"><Icon name="alert" size={16} />{error}</div>{/if}
    <button class="btn primary" disabled={busy}>
      {#if busy}<Icon name="refresh" class="spin" size={16} />{/if}
      Sign in
    </button>
  </form>
</div>

<style>
  .wrap {
    min-height: 100%; display: grid; place-items: center; padding: 20px;
    background: radial-gradient(1000px 500px at 50% -10%, var(--accent-soft), transparent 70%);
  }
  .box {
    width: 100%; max-width: 360px; display: grid; gap: 16px; padding: 30px 28px;
    background: var(--panel); border: 1px solid var(--line); border-radius: 20px; box-shadow: var(--shadow);
  }
  .big { width: 52px !important; height: 52px !important; border-radius: 15px !important; }
  .title p { margin: 4px 0 0; }
  .btn { height: 42px; margin-top: 4px; }
  input { height: 42px; }
  .err { display: flex; gap: 8px; align-items: center; color: var(--bad); font-size: 13.5px; }
</style>
