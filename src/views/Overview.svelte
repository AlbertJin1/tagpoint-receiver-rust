<script lang="ts">
  import type { Operation, PanelState, Received, Status } from '../lib/api'
  import { serviceAction } from '../lib/api'
  import { isToday, size, when } from '../lib/format'
  import Scanner from '../lib/Scanner.svelte'
  import Shield from '../lib/Shield.svelte'

  let { panel, received, busy, run, open }: {
    panel: PanelState
    received: Received[]
    busy: string
    run: (label: string, done: string, action: () => Promise<boolean>) => Promise<boolean>
    open: (which: 'uploads') => void
  } = $props()

  const text: Record<Status, [string, string]> = {
    running: ['Ready to receive files', 'Pick this PC in the TagPoint app to send files here.'],
    stopped: ['Not receiving files', 'The service is stopped. The TagPoint app can’t find this PC until you start it.'],
    starting: ['Starting…', 'This takes a few seconds.'],
    stopping: ['Stopping…', 'This takes a few seconds.'],
    not_installed: ['Not installed', 'Install the service so this PC can receive files from the TagPoint app. Needs an administrator.'],
    unknown: ['Status unavailable', 'Windows didn’t report the state of the service.'],
  }

  let today = $derived(received.filter((r) => isToday(r.time)).length)
  const act = (operation: Operation, label: string, done: string) =>
    run(label, done, () => serviceAction(operation))
</script>

<section class="card hero">
  <Scanner active={panel.status === 'running'} />
  <div class="state">
    <h1 aria-live="polite">{busy || text[panel.status][0]}</h1>
    <p class="muted">{text[panel.status][1]}</p>
  </div>
  <div class="actions">
    {#if panel.status === 'not_installed'}
      <button class="btn primary" disabled={!!busy} onclick={() => act('install', 'Installing…', 'Service installed and running.')}><Shield /> Install service</button>
    {:else if panel.status === 'stopped'}
      <button class="btn primary" disabled={!!busy || !panel.elevated} onclick={() => act('start', 'Starting…', 'Service started.')}>Start</button>
    {:else}
      <button class="btn" disabled={!!busy || !panel.elevated || panel.status !== 'running'} onclick={() => act('restart', 'Restarting…', 'Service restarted.')}>Restart</button>
      <button class="btn" disabled={!!busy || !panel.elevated || panel.status !== 'running'} onclick={() => act('stop', 'Stopping…', 'Service stopped.')}>Stop</button>
    {/if}
  </div>
</section>

{#if panel.config_error}
  <p class="problem selectable">
    The settings file can’t be read, so default settings are in use. Save the Settings page to replace it.
    {panel.config_error}
  </p>
{/if}

<dl class="card facts">
  <div>
    <dt>Name in the app</dt>
    <dd class="selectable">{panel.config.pc_name}</dd>
  </div>
  <div>
    <dt>{panel.ips.length > 1 ? 'Addresses' : 'Address'}</dt>
    <dd class="selectable">
      {#each panel.ips as ip}<span class="ip">{ip}:{panel.config.http_port}</span>{/each}
    </dd>
  </div>
  <div class="wide">
    <dt>Files are saved to</dt>
    <dd class="folder">
      <span class="selectable">{panel.config.upload_dir}</span>
      <button class="link" onclick={() => open('uploads')}>Open folder</button>
    </dd>
  </div>
</dl>

<section class="card files">
  <header>
    <h2>Received files</h2>
    <span class="muted">{today} today</span>
  </header>
  {#if received.length}
    <table>
      <thead><tr><th>File</th><th>From</th><th class="num">Size</th><th class="num">Received</th></tr></thead>
      <tbody>
        {#each received.slice(0, 100) as file}
          <tr>
            <td class="name selectable" title={file.name}>{file.name}</td>
            <td class="from" title={file.device}>{file.device === 'unknown_device' ? 'Unknown device' : file.device}</td>
            <td class="num">{size(file.size)}</td>
            <td class="num">{when(file.time)}</td>
          </tr>
        {/each}
      </tbody>
    </table>
  {:else}
    <p class="empty muted">Nothing received yet. Files sent from the TagPoint app are listed here.</p>
  {/if}
</section>

<style>
  .hero { display: flex; align-items: center; gap: 22px; padding: 22px 24px; }
  .state { flex: 1; min-width: 0; }
  .state p { margin-top: 4px; max-width: 52ch; }
  .actions { display: flex; gap: 8px; }

  .problem { margin-top: 14px; padding: 10px 14px; border: 1px solid var(--warn); border-radius: var(--radius); background: var(--warn-soft); overflow-wrap: anywhere; }

  .facts { display: grid; grid-template-columns: 1fr 1fr 1.7fr; gap: 16px 28px; margin-top: 14px; padding: 16px 24px; }
  .facts > div { min-width: 0; }
  dt { color: var(--muted); font-size: 13px; }
  dd { font-weight: 600; overflow-wrap: anywhere; }
  .ip { display: block; font-variant-numeric: tabular-nums; }
  .folder { display: flex; flex-wrap: wrap; gap: 0 14px; }

  .files { margin-top: 14px; }
  .files header { display: flex; align-items: baseline; justify-content: space-between; padding: 14px 24px 10px; }
  table { width: 100%; border-collapse: collapse; table-layout: fixed; }
  th { padding: 6px 12px; font-size: 13px; font-weight: 400; text-align: left; color: var(--muted); }
  td { padding: 8px 12px; border-top: 1px solid var(--line); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  th:first-child, td:first-child { padding-left: 24px; }
  th:last-child, td:last-child { padding-right: 24px; }
  th:nth-child(2) { width: 25%; }
  th:nth-child(3) { width: 90px; }
  th:nth-child(4) { width: 170px; }
  .name { font-weight: 600; }
  .num { text-align: right; font-variant-numeric: tabular-nums; }
  .empty { padding: 6px 24px 22px; }

  @media (max-width: 720px) {
    .hero { flex-wrap: wrap; gap: 14px 18px; padding: 16px; }
    .state { flex-basis: 60%; }
    .facts { grid-template-columns: 1fr 1fr; padding: 14px 16px; }
    .wide { grid-column: 1 / -1; }
    .files header { padding: 12px 16px 8px; }
    th:first-child, td:first-child { padding-left: 16px; }
    th:last-child, td:last-child { padding-right: 16px; }
    th:nth-child(4) { width: 130px; }
  }
</style>
