<script lang="ts">
  import type { PanelState } from '../lib/api'
  import Scanner from '../lib/Scanner.svelte'

  let { panel }: { panel: PanelState } = $props()
</script>

<section class="card">
  <Scanner active size={72} />
  <div>
    <h1>TagPoint Service</h1>
    <p class="muted">Version {panel.version}</p>
    <p class="what">
      Receives inventory exports from the TagPoint app over the local network and saves them on this PC.
      It runs in the background, even when nobody is signed in.
    </p>
    <p class="muted">Created by</p>
    <p><strong>Jessie Albert Regualos</strong></p>
    <p>IT Specialist, Store Support (WVM)</p>
    <p class="muted legal">© 2026 Jessie Albert Regualos</p>
  </div>
</section>

<style>
  .card { display: flex; gap: 24px; max-width: 660px; padding: 26px; }
  .what { margin: 14px 0 18px; max-width: 56ch; }
  .legal { margin-top: 14px; font-size: 13px; }
</style>
