<script lang="ts">
  import { finishSetup, serviceAction, type PanelState } from '../lib/api'
  import Scanner from '../lib/Scanner.svelte'
  import Shield from '../lib/Shield.svelte'

  let { panel, busy, run }: {
    panel: PanelState
    busy: string
    run: (label: string, done: string, action: () => Promise<boolean | void>) => Promise<boolean>
  } = $props()

  let installed = $derived(panel.status !== 'not_installed')

  async function install() {
    if (await run('Setting up…', 'Service installed and running.', () => serviceAction('install'))) openPanel()
  }
  const openPanel = () => run('Opening…', 'Opening the Control Panel.', finishSetup)
</script>

<main>
  <Scanner active={!!busy} size={112} />
  {#if installed}
    <h1>TagPoint is already on this PC</h1>
    <p class="muted">Install this copy (version {panel.version}) over it, or open the Control Panel that’s there. Your settings are kept either way.</p>
  {:else}
    <h1>Set up this PC to receive files</h1>
    <p class="muted">Installs a background service that receives files from the TagPoint app and starts with Windows.</p>
  {/if}

  <dl class="card">
    <dt>Files are saved to</dt>
    <dd class="selectable">{panel.config.upload_dir}</dd>
    <dt>Name in the app</dt>
    <dd class="selectable">{panel.config.pc_name}</dd>
    <dt>Program folder</dt>
    <dd class="selectable">{panel.install_dir}</dd>
  </dl>

  <div class="actions">
    <button class="btn primary" disabled={!!busy} onclick={install}><Shield /> {busy || (installed ? 'Install this version' : 'Install')}</button>
    {#if installed}
      <button class="btn" disabled={!!busy} onclick={openPanel}>Open Control Panel</button>
    {/if}
  </div>
  <p class="hint muted">Windows will ask for an administrator’s permission. You can change the folder and name later in Settings.</p>
</main>

<style>
  main { display: flex; flex-direction: column; align-items: center; justify-content: safe center; height: 100%; overflow: auto; padding: 28px; text-align: center; }
  h1 { margin-top: 22px; }
  h1 + p { margin-top: 6px; max-width: 54ch; }
  dl { display: grid; grid-template-columns: auto auto; gap: 6px 22px; margin: 22px 0; padding: 14px 22px; text-align: left; }
  dt { color: var(--muted); }
  dd { font-weight: 600; overflow-wrap: anywhere; }
  .actions { display: flex; gap: 8px; }
  .hint { margin-top: 14px; max-width: 54ch; font-size: 13px; }
</style>
