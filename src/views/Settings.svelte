<script lang="ts">
  import { untrack } from 'svelte'
  import { downloadsFolder, openUninstaller, pickFolder, saveSettings, type Config, type PanelState } from '../lib/api'
  import Shield from '../lib/Shield.svelte'

  let { panel, busy, run, show }: {
    panel: PanelState
    busy: string
    run: (label: string, done: string, action: () => Promise<boolean>) => Promise<boolean>
    show: (kind: 'ok' | 'bad', text: string) => void
  } = $props()

  const copy = (config: Config) => ({ ...config, pc_name: config.pc_name ?? '' })
  let form = $state(untrack(() => copy(panel.config)))

  let dirty = $derived(
    panel.config_error !== null || JSON.stringify(form) !== JSON.stringify(copy(panel.config)),
  )

  const badPort = (port: unknown) =>
    typeof port === 'number' && Number.isInteger(port) && port >= 1 && port <= 65535
      ? '' : 'Enter a number from 1 to 65535.'
  let httpError = $derived(badPort(form.http_port))
  let udpError = $derived(badPort(form.udp_port))
  let folderError = $derived(
    /^([a-z]:[\\/]|\\\\)/i.test(form.upload_dir.trim()) ? '' : `Enter a full path, such as ${panel.default_upload_dir}.`,
  )
  let valid = $derived(!httpError && !udpError && !folderError)

  async function save(event: SubmitEvent) {
    event.preventDefault()
    if (!valid || !dirty) return
    const saved = await run('Saving…', 'Settings saved and in effect.', () => saveSettings({ ...form }))
    if (saved) form = copy(panel.config)
  }

  async function choose(source: Promise<string | null>) {
    const folder = await source
    if (folder) form.upload_dir = folder
  }

  const uninstall = () => openUninstaller().catch((e) => show('bad', String(e)))
</script>

<h1>Settings</h1>

<form class="card" onsubmit={save} novalidate>
<fieldset disabled={!panel.can_edit}>
  <div class="field">
    <label for="folder">Save received files to</label>
    <input id="folder" type="text" spellcheck="false" bind:value={form.upload_dir}
      aria-invalid={!!folderError} aria-describedby={folderError ? 'folder-error' : undefined} />
    {#if folderError}<p id="folder-error" class="error">{folderError}</p>{/if}
    <div class="row">
      <button type="button" class="btn" onclick={() => choose(pickFolder(form.upload_dir))}>Browse…</button>
      <button type="button" class="btn" onclick={() => choose(downloadsFolder())}>Use my Downloads</button>
      <button type="button" class="btn" disabled={form.upload_dir === panel.default_upload_dir}
        onclick={() => (form.upload_dir = panel.default_upload_dir)}>Use {panel.default_upload_dir}</button>
    </div>
  </div>

  <div class="field">
    <label for="name">Name in the TagPoint app</label>
    <input id="name" type="text" spellcheck="false" maxlength="60" bind:value={form.pc_name} aria-describedby="name-hint" />
    <p id="name-hint" class="hint">Leave empty to use this PC’s Windows name.</p>
  </div>

  <div class="ports">
    <div class="field">
      <label for="http">File upload port (HTTP)</label>
      <input id="http" type="number" min="1" max="65535" bind:value={form.http_port}
        aria-invalid={!!httpError} aria-describedby={httpError ? 'http-error' : undefined} />
      {#if httpError}<p id="http-error" class="error">{httpError}</p>{/if}
    </div>
    <div class="field">
      <label for="udp">Discovery port (UDP)</label>
      <input id="udp" type="number" min="1" max="65535" bind:value={form.udp_port}
        aria-invalid={!!udpError} aria-describedby="udp-hint" />
      {#if udpError}<p class="error">{udpError}</p>{/if}
    </div>
    <p id="udp-hint" class="hint">Discovery only works if the TagPoint app uses the same UDP port.</p>
  </div>

  <footer>
    <button class="btn primary" disabled={!!busy || !dirty || !valid}>{busy === 'Saving…' ? busy : 'Save changes'}</button>
    <button type="button" class="btn" disabled={!!busy || !dirty} onclick={() => (form = copy(panel.config))}>Discard</button>
    <span class="hint">{panel.status === 'running' ? 'Saving restarts the service for a moment.' : ''}</span>
  </footer>
</fieldset>
</form>

<section class="card">
  <h2>Uninstall</h2>
  <p class="hint">Removes TagPoint from this PC. Needs an administrator. Received files are kept.</p>
  <div class="row">
    <button class="btn danger" disabled={!!busy || !panel.present} onclick={uninstall}><Shield /> Uninstall…</button>
  </div>
</section>

<p class="hint path selectable">Settings file: {panel.install_dir}\config.json</p>

<style>
  .card { max-width: 660px; margin-top: 14px; padding: 20px 24px; }
  fieldset { min-width: 0; margin: 0; padding: 0; border: 0; }
  input:disabled { background: var(--sunken); border-color: var(--line); color: var(--muted); }
  .field + .field, .field + .ports { margin-top: 18px; }
  label { display: block; margin-bottom: 4px; font-weight: 600; }
  .row { display: flex; flex-wrap: wrap; gap: 8px; margin-top: 8px; }
  .hint { color: var(--muted); font-size: 13px; }
  .field .hint, .error { margin-top: 4px; }
  .error { color: var(--bad); font-size: 13px; }
  [aria-invalid='true'] { border-color: var(--bad); }
  .ports { display: grid; grid-template-columns: 1fr 1fr; gap: 6px 18px; }
  .ports .field + .field { margin-top: 0; }
  .ports > .hint { grid-column: 1 / -1; }
  footer { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; margin-top: 20px; padding-top: 16px; border-top: 1px solid var(--line); }
  footer .hint { margin-left: 6px; }
  .path { margin-top: 14px; overflow-wrap: anywhere; }
</style>
