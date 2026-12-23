<script lang="ts">
  // The tray icon's menu: a borderless window that Rust keeps ready and hidden.
  // Rust sends `menu-open`; this measures itself, asks to be placed, then animates in.
  import { invoke } from '@tauri-apps/api/core'
  import { listen } from '@tauri-apps/api/event'
  import { onMount, tick } from 'svelte'
  import { getState, type PanelState, type Status } from './lib/api'
  import Icon, { type IconName } from './lib/Icon.svelte'
  import Scanner from './lib/Scanner.svelte'

  interface Item { id: string; text: string; icon: IconName; asks?: boolean; danger?: boolean }

  let panel = $state<PanelState>()
  let phase = $state<'closed' | 'open' | 'closing'>('closed')
  let root: HTMLElement
  let menu = $state<HTMLElement>()
  let turn = 0

  const labels: Record<Status, string> = {
    running: 'Running', stopped: 'Stopped', starting: 'Starting…', stopping: 'Stopping…',
    not_installed: 'Not installed', unknown: 'Status unavailable',
  }

  let groups = $derived.by((): Item[][] => {
    const service: Item[] = !panel?.elevated
      ? [{ id: 'open-admin', text: 'Open as administrator', icon: 'admin', asks: true }]
      : panel.status === 'running'
        ? [{ id: 'restart', text: 'Restart service', icon: 'restart' }, { id: 'stop', text: 'Stop service', icon: 'stop' }]
        : panel.status === 'stopped'
          ? [{ id: 'start', text: 'Start service', icon: 'play' }]
          : []
    return [
      [
        { id: 'open', text: 'Open Control Panel', icon: 'panel' },
        { id: 'folder', text: 'Open received files', icon: 'folder' },
        ...service,
      ],
      [
        { id: 'about', text: 'About TagPoint', icon: 'info' },
        { id: 'exit', text: 'Exit and stop service', icon: 'power', asks: !panel?.elevated, danger: true },
      ],
    ]
  })

  async function open() {
    const mine = ++turn
    phase = 'closed'
    panel = await getState()
    await tick()
    await invoke('place_menu', { height: root.offsetHeight })
    if (mine !== turn) return
    phase = 'open'
    menu?.focus()
  }

  function close() {
    if (phase !== 'open') return
    const mine = ++turn
    phase = 'closing'
    setTimeout(() => {
      if (mine !== turn) return
      phase = 'closed'
      invoke('hide_menu')
    }, 110)
  }

  function choose(id: string) {
    // Before closing: Windows only brings its permission prompt to the front
    // for the app that is in front itself.
    invoke('menu_action', { id })
    close()
  }

  function onKey(event: KeyboardEvent) {
    if (event.key === 'Escape') return close()
    const items = [...(menu?.querySelectorAll('button') ?? [])]
    const at = items.indexOf(document.activeElement as HTMLButtonElement)
    const to: Record<string, number> = {
      ArrowDown: (at + 1) % items.length,
      ArrowUp: at <= 0 ? items.length - 1 : at - 1,
      Home: 0,
      End: items.length - 1,
    }
    if (event.key === 'Tab') event.preventDefault()
    if (!(event.key in to)) return
    event.preventDefault()
    items[to[event.key]].focus()
  }

  onMount(() => {
    const stops = [listen('menu-open', open), listen('menu-close', close)]
    // While it is up, keep the status honest.
    const timer = setInterval(async () => {
      if (phase === 'open') panel = await getState()
    }, 1500)
    const noMenu = (e: Event) => e.preventDefault()
    addEventListener('contextmenu', noMenu)
    return () => {
      clearInterval(timer)
      removeEventListener('contextmenu', noMenu)
      stops.forEach((s) => s.then((stop) => stop()))
    }
  })
</script>

<svelte:window onkeydown={onKey} />

<!-- The empty margin holds the shadow; clicking it counts as clicking away. -->
<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<div class="margin" bind:this={root} onclick={(e) => e.target === root && close()}>
  <div class="flyout {phase}" role="menu" tabindex="-1" aria-label="TagPoint" bind:this={menu}>
    {#if panel}
      <header style="--i: 0">
        <Scanner active={panel.status === 'running'} size={38} />
        <div>
          <strong>TagPoint</strong>
          <span class="status {panel.status}"><i></i>{labels[panel.status]}</span>
        </div>
      </header>
      {#each groups as group, g}
        <div class="line" role="separator"></div>
        {#each group as item, n (item.id)}
          <button role="menuitem" tabindex="-1" class={{ danger: item.danger }}
            style="--i: {1 + n + (g ? groups[0].length : 0)}"
            onpointerenter={(e) => e.currentTarget.focus()} onclick={() => choose(item.id)}>
            <span class="icon {item.icon}"><Icon name={item.icon} /></span>
            <span class="text">{item.text}</span>
            {#if item.asks}
              <span class="asks" title="Windows asks for an administrator"><Icon name="shield" size={15} /></span>
            {/if}
          </button>
        {/each}
      {/each}
    {/if}
  </div>
</div>

<style>
  :global(html.tray), :global(html.tray body) { background: transparent; overflow: hidden; }

  .margin { width: 300px; padding: 14px; }
  .flyout {
    padding: 5px; border: 1px solid var(--line); border-radius: 12px; outline: none;
    background: var(--surface); box-shadow: 0 6px 14px rgb(0 0 0 / 0.26);
    transform-origin: 50% 100%; opacity: 0;
  }
  .open { opacity: 1; animation: rise 200ms cubic-bezier(0.1, 0.9, 0.2, 1); }
  .closing { animation: fall 110ms cubic-bezier(0.7, 0, 1, 0.5) forwards; }
  @keyframes rise { from { opacity: 0; transform: translateY(14px) scale(0.96); } }
  @keyframes fall { from { opacity: 1; } to { opacity: 0; transform: translateY(8px) scale(0.98); } }

  header { display: flex; align-items: center; gap: 12px; padding: 9px 11px 10px; }
  header div { display: grid; }
  header strong { font-size: 15px; line-height: 1.3; }
  .status { display: flex; align-items: center; gap: 7px; color: var(--muted); font-size: 13px; }
  .status i { position: relative; width: 8px; height: 8px; border-radius: 50%; background: currentColor; }
  .status.running i { background: #2eae60; }
  .status.stopped i { background: #de483c; }
  .status.starting i, .status.stopping i { background: #e6a028; animation: blink 700ms ease-in-out infinite alternate; }
  .status.running i::after {
    content: ''; position: absolute; inset: 0; border-radius: 50%; background: inherit;
    animation: ping 2s cubic-bezier(0, 0, 0.2, 1) infinite;
  }
  @keyframes ping { from { opacity: 0.6; } 70%, to { opacity: 0; transform: scale(2.8); } }
  @keyframes blink { to { opacity: 0.35; } }

  .line { height: 1px; margin: 4px 0; background: var(--line); }

  button {
    display: flex; align-items: center; gap: 12px; width: 100%; min-height: 38px; padding: 0 11px;
    border: 0; border-radius: 7px; background: none; text-align: left; transition: background 90ms, color 90ms;
  }
  button:focus { outline: none; background: color-mix(in srgb, var(--ink) 9%, transparent); }
  button:active { background: color-mix(in srgb, var(--ink) 15%, transparent); }
  .icon { display: flex; color: var(--muted); transition: transform 180ms cubic-bezier(0.1, 0.9, 0.2, 1), color 90ms; }
  button:focus .icon { color: var(--ink); transform: scale(1.12); }
  button:focus .icon.restart { transform: rotate(90deg); }
  .text { flex: 1; white-space: nowrap; }
  .asks { display: flex; color: var(--muted); }
  button.danger:focus { background: var(--bad-soft); color: var(--bad); }
  button.danger:focus .icon, button.danger:focus .asks { color: var(--bad); }

  /* Rows settle in from the bottom up, following the flyout. */
  .open header, .open button { animation: settle 220ms cubic-bezier(0.1, 0.9, 0.2, 1) backwards; animation-delay: calc(var(--i) * 16ms); }
  @keyframes settle { from { opacity: 0; transform: translateY(8px); } }
</style>
