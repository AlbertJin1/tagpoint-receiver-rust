<script lang="ts">
  import { onMount, tick } from 'svelte'
  import { readLog } from '../lib/api'
  import { parseLog, type LogLine } from '../lib/format'

  let { open }: { open: (which: 'log' | 'logs') => void } = $props()

  const names: Record<string, string> = {
    OK: 'Info', START: 'Start', FILE: 'File', FOUND: 'Found', WARN: 'Warning', ERROR: 'Error',
  }
  const filters = { all: 'All', files: 'Files', problems: 'Problems' }
  type Filter = keyof typeof filters

  let lines = $state<LogLine[]>([])
  let filter = $state<Filter>('all')
  let follow = $state(true)
  let loaded = $state(false)
  let list: HTMLElement
  let offset = 0

  let shown = $derived(
    lines.filter((l) =>
      filter === 'all' ? true : filter === 'files' ? l.tag === 'FILE' : l.tag === 'WARN' || l.tag === 'ERROR',
    ),
  )

  async function toEnd() {
    await tick()
    if (follow && list) list.scrollTop = list.scrollHeight
  }

  // Scrolling up to read pauses following; returning to the end resumes it.
  function onScroll() {
    follow = list.scrollHeight - list.scrollTop - list.clientHeight < 24
  }

  onMount(() => {
    let stopped = false
    let timer: ReturnType<typeof setTimeout>
    async function poll() {
      try {
        const chunk = await readLog(offset)
        offset = chunk.offset
        const fresh = parseLog(chunk.text)
        if (chunk.reset || fresh.length) {
          lines = (chunk.reset ? fresh : [...lines, ...fresh]).slice(-1000)
          toEnd()
        }
      } catch {
        // The file can be locked for a moment; the next round picks it up.
      }
      loaded = true
      if (!stopped) timer = setTimeout(poll, 1000)
    }
    poll()
    return () => {
      stopped = true
      clearTimeout(timer)
    }
  })
</script>

<div class="view">
  <header>
    <h1>Activity</h1>
    <div class="filters" role="group" aria-label="Show">
      {#each Object.entries(filters) as [id, title]}
        <button aria-pressed={filter === id} onclick={() => { filter = id as Filter; follow = true; toEnd() }}>{title}</button>
      {/each}
    </div>
    <div class="files">
      <button class="btn" onclick={() => open('log')}>Open in Notepad</button>
      <button class="btn" title="Full detail for IT support" onclick={() => open('logs')}>Technical logs</button>
    </div>
  </header>

  <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
  <div class="card log selectable" bind:this={list} onscroll={onScroll} tabindex="0" role="log" aria-label="Activity log">
    {#each shown as line (line.id)}
      <div class="line {line.tag.toLowerCase()}">
        <span class="time">{line.time}</span>
        <span class="tag">{names[line.tag] ?? line.tag}</span>
        <span class="message">{line.message}</span>
      </div>
    {:else}
      {#if loaded}
        <p class="muted empty">
          {lines.length ? 'Nothing here matches this filter.' : 'No activity yet. Entries appear once the service has started.'}
        </p>
      {/if}
    {/each}
  </div>
  {#if !follow}
    <button class="btn primary latest" onclick={() => { follow = true; toEnd() }}>Jump to latest</button>
  {/if}
</div>

<style>
  .view { position: relative; display: flex; flex-direction: column; height: 100%; min-height: 260px; }
  header { display: flex; flex-wrap: wrap; align-items: center; gap: 10px 18px; margin-bottom: 14px; }
  .filters { display: flex; padding: 2px; border: 1px solid var(--line); border-radius: 7px; background: var(--surface); }
  .filters button { padding: 4px 12px; border: 0; border-radius: 5px; background: none; color: var(--muted); }
  .filters button:hover { color: var(--ink); }
  .filters button[aria-pressed='true'] { background: var(--primary); color: var(--primary-ink); font-weight: 600; }
  .files { display: flex; gap: 8px; margin-left: auto; }

  .log { flex: 1; min-height: 0; overflow: auto; padding: 8px 0; }
  .line { display: grid; grid-template-columns: 158px 64px minmax(0, 1fr); gap: 12px; padding: 4px 18px; }
  .time { color: var(--muted); font-variant-numeric: tabular-nums; }
  .tag { font-weight: 600; color: var(--muted); }
  .message { overflow-wrap: anywhere; }
  .start .tag { color: var(--ok); }
  .file .tag, .found .tag { color: var(--info); }
  .warn { background: var(--warn-soft); }
  .warn .tag { color: var(--warn); }
  .error { background: var(--bad-soft); }
  .error .tag { color: var(--bad); }
  .empty { padding: 14px 18px; }
  .latest { position: absolute; bottom: 14px; left: 50%; translate: -50% 0; }

  @media (max-width: 720px) {
    .line { grid-template-columns: auto 1fr; gap: 0 12px; }
    .message { grid-column: 1 / -1; }
    .files { margin-left: 0; }
  }
</style>
