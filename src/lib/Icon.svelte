<script lang="ts" module>
  // One family: 20px grid, 1.5px round strokes.
  const paths = {
    panel: 'M3 5.5A2.5 2.5 0 0 1 5.5 3h9A2.5 2.5 0 0 1 17 5.5v9a2.5 2.5 0 0 1-2.5 2.5h-9A2.5 2.5 0 0 1 3 14.5ZM3 7h14M7.5 7v10',
    folder: 'M2.5 6A2 2 0 0 1 4.5 4h3l2 2.2h6a2 2 0 0 1 2 2V14a2 2 0 0 1-2 2h-11a2 2 0 0 1-2-2Z',
    admin: 'M3 6.5h6M13.5 6.5H17M3 13.5h3.5M11 13.5h6M11.2 4.3a2.2 2.2 0 1 0 0 4.4 2.2 2.2 0 0 0 0-4.4ZM8.8 11.3a2.2 2.2 0 1 0 0 4.4 2.2 2.2 0 0 0 0-4.4Z',
    info: 'M10 2.8a7.2 7.2 0 1 0 0 14.4 7.2 7.2 0 0 0 0-14.4ZM10 9.2v4.2M10 6.6v.01',
    power: 'M10 2.8v6.4M6 5.2a6.4 6.4 0 1 0 8 0',
    shield: 'M10 2.5 16 4.7v4.6c0 3.8-2.5 6.7-6 8.2-3.5-1.5-6-4.4-6-8.2V4.7Z',
    play: 'M6.5 4.2v11.6l9-5.8Z',
    stop: 'M6.5 5h7A1.5 1.5 0 0 1 15 6.5v7a1.5 1.5 0 0 1-1.5 1.5h-7A1.5 1.5 0 0 1 5 13.5v-7A1.5 1.5 0 0 1 6.5 5Z',
    restart: 'M16 10a6 6 0 1 1-1.8-4.3L16 7.5M16 3.5v4h-4',
  }
  export type IconName = keyof typeof paths
</script>

<script lang="ts">
  let { name, size = 20 }: { name: IconName; size?: number } = $props()
</script>

<svg width={size} height={size} viewBox="0 0 20 20" fill="none" stroke="currentColor"
  stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
  <path d={paths[name]} />
</svg>

<style>
  svg { flex: none; }
</style>
