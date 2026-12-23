<script lang="ts">
  import { quit, uninstall, type PanelState } from '../lib/api'
  import Icon from '../lib/Icon.svelte'
  import Scanner from '../lib/Scanner.svelte'
  import Shield from '../lib/Shield.svelte'

  let { panel }: { panel: PanelState } = $props()

  let step = $state<'ask' | 'working' | 'done'>('ask')
  let keep = $state(false)
  let folderLeft = $state(false)
  let problem = $state('')

  async function start() {
    step = 'working'
    problem = ''
    try {
      const result = await uninstall(keep)
      if (result === 'declined') {
        problem = 'Nothing was removed: Windows needs an administrator to allow this.'
        step = 'ask'
        return
      }
      folderLeft = result === 'folder_left'
      step = 'done'
    } catch (e) {
      problem = String(e)
      step = 'ask'
    }
  }
</script>

<main>
  <Scanner active={false} size={72} />
  {#if step === 'done'}
    <h1 aria-live="polite">TagPoint was removed</h1>
    <p class="muted">This PC no longer receives files from the TagPoint app.</p>
    <ul class="card">
      <li><Icon name="folder" /><span>Received files are still in <strong class="selectable">{panel.config.upload_dir}</strong></span></li>
      {#if keep}
        <li><Icon name="info" /><span>Settings, logs and history are still in <strong class="selectable">{panel.install_dir}</strong></span></li>
      {:else if folderLeft}
        <li><Icon name="info" /><span><strong class="selectable">{panel.install_dir}</strong> still has files that aren’t part of TagPoint, or is open in another window.</span></li>
      {/if}
    </ul>
    <div class="actions"><button class="btn primary" onclick={quit}>Close</button></div>
  {:else if !panel.present}
    <h1>TagPoint isn’t installed on this PC</h1>
    <p class="muted">There is nothing to remove.</p>
    <div class="actions"><button class="btn primary" onclick={quit}>Close</button></div>
  {:else}
    <h1>Uninstall TagPoint?</h1>
    <p class="muted">This PC stops receiving files from the TagPoint app.</p>
    <ul class="card">
      <li><Icon name="panel" /><span>Removes the service, tray icon, Control Panel, desktop shortcut and firewall access</span></li>
      <li><Icon name="folder" /><span>Keeps received files in <strong class="selectable">{panel.config.upload_dir}</strong></span></li>
    </ul>
    <label>
      <input type="checkbox" bind:checked={keep} disabled={step === 'working'} />
      <span>Keep settings, logs and history for a later reinstall</span>
    </label>
    {#if problem}<p class="problem selectable" role="alert">{problem}</p>{/if}
    {#if step === 'working'}
      <div class="progress" role="progressbar" aria-label="Uninstalling"></div>
      <p class="muted" aria-live="polite">Removing TagPoint. This takes a few seconds.</p>
    {:else}
      <div class="actions">
        <button class="btn danger" onclick={start}><Shield /> Uninstall</button>
        <button class="btn" onclick={quit}>Cancel</button>
      </div>
    {/if}
  {/if}
</main>

<style>
  main { display: flex; flex-direction: column; align-items: center; justify-content: safe center; height: 100%; overflow: auto; padding: 24px 32px; text-align: center; }
  h1 { margin-top: 18px; }
  h1 + p { margin-top: 4px; }
  ul { display: grid; gap: 10px; width: 100%; margin: 20px 0 16px; padding: 14px 16px; list-style: none; text-align: left; }
  li { display: flex; gap: 12px; }
  li span { overflow-wrap: anywhere; min-width: 0; }
  label { display: flex; align-items: center; gap: 10px; }
  label input { width: 17px; height: 17px; margin: 0; accent-color: var(--info); }
  .problem { width: 100%; margin-top: 14px; padding: 8px 12px; border: 1px solid var(--bad); border-radius: var(--radius); background: var(--bad-soft); text-align: left; overflow-wrap: anywhere; }
  .actions { display: flex; gap: 8px; margin-top: 20px; }
  .progress { position: relative; width: 100%; height: 4px; margin: 26px 0 10px; border-radius: 2px; background: var(--line); overflow: hidden; }
  .progress::after { content: ''; position: absolute; inset: 0 65% 0 0; border-radius: 2px; background: var(--scan); animation: slide 1.3s cubic-bezier(0.4, 0, 0.2, 1) infinite; }
  @keyframes slide { from { transform: translateX(-100%); } to { transform: translateX(290%); } }
  @media (prefers-reduced-motion: reduce) { .progress::after { inset: 0; } }
</style>
