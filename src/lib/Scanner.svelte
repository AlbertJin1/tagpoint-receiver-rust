<script lang="ts">
  // The app icon, alive: the scan line sweeps while the service is receiving.
  let { active, size = 88 }: { active: boolean; size?: number } = $props()
  const bars = [[91, 40], [141, 18], [187, 39], [245, 10], [268, 19], [315, 40], [369, 19], [402, 19]]
</script>

<svg class={{ active }} width={size} height={size} viewBox="0 0 512 512" aria-hidden="true">
  <rect class="label" x="64" y="114" width="384" height="284" rx="20" />
  {#each bars as [x, width]}
    <rect class="ink" {x} y="162" {width} height="188" />
  {/each}
  <g class="corners">
    <path d="M24 124V24h100M388 24h100v100M488 388v100H388M124 488H24V388" />
  </g>
  <rect class="scan" x="10" y="240" width="492" height="32" rx="16" />
</svg>

<style>
  svg { flex: none; }
  .label { fill: #ececec; }
  .ink { fill: #2d3743; }
  .corners { fill: none; stroke: var(--ink); stroke-width: 29; stroke-linecap: round; stroke-linejoin: round; }
  .scan { fill: #9aa5b1; }
  svg:not(.active) { opacity: 0.6; }
  .active .scan { fill: var(--scan); animation: sweep 2.8s ease-in-out infinite alternate; }
  @keyframes sweep {
    from { transform: translateY(-88px); }
    to { transform: translateY(88px); }
  }
</style>
