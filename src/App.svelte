<script lang="ts">
  import { listen } from '@tauri-apps/api/event'
  import { onMount } from 'svelte'
  import * as api from './lib/api'
  import Shield from './lib/Shield.svelte'
  import About from './views/About.svelte'
  import Activity from './views/Activity.svelte'
  import Overview from './views/Overview.svelte'
  import Settings from './views/Settings.svelte'
  import Setup from './views/Setup.svelte'
  import Uninstall from './views/Uninstall.svelte'

  const views = { overview: 'Overview', activity: 'Activity', settings: 'Settings', about: 'About' }
  type View = keyof typeof views

  const fromHash = () => {
    const name = location.hash.slice(1)
    return name in views ? (name as View) : 'overview'
  }

  let view = $state<View>(fromHash())
  let panel = $state<api.PanelState>()
  let received = $state<api.Received[]>([])
  let busy = $state('')
  let notice = $state<{ kind: 'ok' | 'bad'; text: string }>()
  let noticeTimer: ReturnType<typeof setTimeout> | undefined

  function show(kind: 'ok' | 'bad', text: string) {
    clearTimeout(noticeTimer)
    notice = { kind, text }
    // Errors stay until dismissed.
    if (kind === 'ok') noticeTimer = setTimeout(() => (notice = undefined), 4000)
  }

  async function refresh() {
    try {
      ;[panel, received] = await Promise.all([api.getState(), api.getReceived()])
    } catch (e) {
      show('bad', String(e))
    }
  }

  /** Runs one change at a time. Returns true if it went through. */
  async function run(label: string, done: string, action: () => Promise<boolean | void>) {
    if (busy) return false
    busy = label
    notice = undefined
    try {
      const went = (await action()) !== false
      if (went) show('ok', done)
      else show('bad', 'Nothing was changed: Windows needs an administrator to allow this.')
      return went
    } catch (e) {
      show('bad', String(e))
      return false
    } finally {
      await refresh()
      busy = ''
    }
  }

  async function open(which: 'uploads' | 'log' | 'logs') {
    try {
      await api.openLocation(which)
    } catch (e) {
      show('bad', String(e))
    }
  }

  async function openAsAdmin() {
    try {
      if (!(await api.openAsAdmin())) show('bad', 'Still view only: Windows needs an administrator to allow this.')
    } catch (e) {
      show('bad', String(e))
    }
  }

  onMount(() => {
    refresh()
    const timer = setInterval(() => !busy && !panel?.uninstaller && refresh(), 2000)
    const unlisten = listen<View>('navigate', (event) => (view = event.payload))
    return () => {
      clearInterval(timer)
      unlisten.then((stop) => stop())
    }
  })
</script>

{#snippet toast()}
  <div class="toast-area" aria-live="polite">
    {#if notice}
      <div class="toast {notice.kind}">
        <span class="selectable">{notice.text}</span>
        <button class="link" onclick={() => (notice = undefined)}>Dismiss</button>
      </div>
    {/if}
  </div>
{/snippet}

{#if panel?.uninstaller}
  <Uninstall {panel} />
{:else if panel?.setup}
  <Setup {panel} {busy} {run} />
  {@render toast()}
{:else if panel}
  <div class="shell">
    <nav aria-label="Sections">
      <div class="brand">TagPoint</div>
      {#each Object.entries(views) as [id, title]}
        <button aria-current={view === id ? 'page' : undefined} onclick={() => (view = id as View)}>
          {title}
        </button>
      {/each}
      <div class="version">
        {#if panel.elevated}<strong>Administrator</strong><br />{/if}
        Version {panel.version}
      </div>
    </nav>
    <main>
      {#if !panel.can_edit && panel.status !== 'not_installed' && (view === 'overview' || view === 'settings')}
        <div class="view-only">
          <span>View only. Making changes needs an administrator.</span>
          <button class="btn" onclick={openAsAdmin}><Shield /> Open as administrator</button>
        </div>
      {/if}
      {#if view === 'overview'}
        <Overview {panel} {received} {busy} {run} {open} />
      {:else if view === 'activity'}
        <Activity {open} />
      {:else if view === 'settings'}
        <Settings {panel} {busy} {run} {show} />
      {:else}
        <About {panel} />
      {/if}
    </main>
  </div>
  {@render toast()}
{/if}

<style>
  .shell { display: grid; grid-template-columns: 176px minmax(0, 1fr); height: 100%; }
  nav { display: flex; flex-direction: column; gap: 2px; padding: 18px 10px 14px; background: var(--rail); color: var(--rail-ink); }
  .brand { padding: 0 12px 14px; font-size: 17px; font-weight: 700; }
  nav button { padding: 8px 12px; border: 0; border-radius: 6px; background: none; text-align: left; color: var(--rail-muted); }
  nav button:hover { color: var(--rail-ink); background: color-mix(in srgb, var(--rail-active) 55%, transparent); }
  nav button[aria-current] { color: var(--rail-ink); background: var(--rail-active); font-weight: 600; }
  nav button:focus-visible { outline-color: var(--rail-ink); outline-offset: -2px; }
  .version { margin-top: auto; padding: 0 12px; font-size: 12px; color: var(--rail-muted); }
  main { min-width: 0; height: 100%; overflow: auto; padding: 24px; }

  .view-only {
    display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 8px 16px;
    margin-bottom: 14px; padding: 10px 12px 10px 16px;
    background: var(--warn-soft); border: 1px solid var(--warn); border-radius: var(--radius);
  }

  .toast-area { position: fixed; right: 24px; bottom: 20px; left: 24px; display: flex; justify-content: flex-end; pointer-events: none; }
  .toast {
    display: flex; align-items: baseline; gap: 16px; max-width: 520px; padding: 11px 16px; pointer-events: auto;
    background: var(--surface); border: 1px solid var(--ok); border-radius: var(--radius);
    box-shadow: 0 6px 24px rgb(0 0 0 / 0.18); white-space: pre-line; overflow-wrap: anywhere;
  }
  .toast.bad { border-color: var(--bad); }

  @media (max-width: 720px) {
    .shell { grid-template-columns: 1fr; grid-template-rows: auto minmax(0, 1fr); }
    nav { flex-direction: row; align-items: center; padding: 8px 12px; }
    .brand { padding: 0 10px 0 4px; }
    .version { display: none; }
    main { padding: 16px; }
  }
</style>
