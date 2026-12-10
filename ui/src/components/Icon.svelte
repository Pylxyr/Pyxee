<script lang="ts">
  const paths: Record<string, string> = {
    home: 'M3 11l9-8 9 8v10h-6v-6H9v6H3z',
    explore: 'M12 3a9 9 0 100 18 9 9 0 000-18zm3.5 5.5l-2 5-5 2 2-5z',
    settings: 'M18.7 10.0 L21.7 10.3 L21.7 13.7 L18.7 14.0 L18.2 15.3 L20.0 17.6 L17.6 20.0 L15.3 18.2 L14.0 18.7 L13.7 21.7 L10.3 21.7 L10.0 18.7 L8.7 18.2 L6.4 20.0 L4.0 17.6 L5.8 15.3 L5.3 14.0 L2.3 13.7 L2.3 10.3 L5.3 10.0 L5.8 8.7 L4.0 6.4 L6.4 4.0 L8.7 5.8 L10.0 5.3 L10.3 2.3 L13.7 2.3 L14.0 5.3 L15.3 5.8 L17.6 4.0 L20.0 6.4 L18.2 8.7z M15 12a3 3 0 11-6 0 3 3 0 016 0z',
    library: 'M4 4v16M9 4v16M14 6l6 14',
    chart: 'M4 20h16M7 17v-5M12 17V6M17 17v-8',
    search: 'M11 4a7 7 0 100 14 7 7 0 000-14zm9 16l-4-4',
    play: 'M7 4l13 8-13 8z',
    pause: 'M8 5v14M16 5v14',
    prev: 'M6 5v14M19 5L9 12l10 7z',
    next: 'M18 5v14M5 5l10 7-10 7z',
    shuffle: 'M3 7h4l10 10h4M3 17h4l3-3M14 10l3-3h4M18 4l3 3-3 3M18 14l3 3-3 3',
    repeat: 'M17 2l3 3-3 3M4 11V9a4 4 0 014-4h12M7 22l-3-3 3-3M20 13v2a4 4 0 01-4 4H4',
    heart: 'M12 20s-8-5-8-11a4.5 4.5 0 018-2.8A4.5 4.5 0 0120 9c0 6-8 11-8 11z',
    volume: 'M4 9v6h4l5 4V5L8 9zM17 9a4 4 0 010 6',
    up: 'M6 15l6-6 6 6',
    down: 'M6 9l6 6 6-6',
    more: 'M12 5h.01M12 12h.01M12 19h.01',
    drag: 'M9 6h.01M9 12h.01M9 18h.01M15 6h.01M15 12h.01M15 18h.01',
    close: 'M6 6l12 12M18 6L6 18',
    top: 'M5 4h14M12 20V9M6 14l6-6 6 6',
    expand: 'M14 4h6v6M10 20H4v-6M20 4l-7 7M4 20l7-7',
    moon: 'M20.5 13.5A8.5 8.5 0 1110.5 3.5a6.5 6.5 0 0010 10z',
    plus: 'M12 5v14M5 12h14',
    queue: 'M4 6h12M4 12h12M4 18h7M17 14v6l5-3z',
    trash: 'M4 7h16M10 11v6M14 11v6M6 7l1 13h10l1-13M9 7V4h6v3',
    user: 'M12 12a4 4 0 100-8 4 4 0 000 8zM4 21a8 8 0 0116 0',
    radio: 'M4.9 19.1a10 10 0 010-14.2M19.1 4.9a10 10 0 010 14.2M8 16a5.7 5.7 0 010-8M16 8a5.7 5.7 0 010 8M12 12h.01',
    lyrics: 'M4 5h16v11H9l-5 4zM8 9h8M8 12.5h5',
    palette: 'M12 3a9 9 0 100 18c1.1 0 1.8-.9 1.5-1.9-.3-1 .4-2.1 1.5-2.1H17a4 4 0 004-4c0-5-4-10-9-10zM7.5 12h.01M9 8h.01M14 7.5h.01M17 10h.01',
    layout: 'M3 4h18v16H3zM3 9h18M9 9v11',
    monitor: 'M3 5h18v11H3zM8 21h8M12 16v5',
    phone: 'M8 2h8a2 2 0 012 2v16a2 2 0 01-2 2H8a2 2 0 01-2-2V4a2 2 0 012-2zM11 18h2',
    plug: 'M9 3v5M15 3v5M6 8h12v4a6 6 0 01-12 0zM12 18v3',
    refresh: 'M20 11a8 8 0 00-14.5-3.5M4 4v4h4M4 13a8 8 0 0014.5 3.5M20 20v-4h-4',
    info: 'M12 3a9 9 0 100 18 9 9 0 000-18zM12 11v6M12 7.5h.01',
    check: 'M5 12l5 5L20 7',
    'list-plus': 'M4 6h12M4 12h8M4 18h8M17 12v8M13 16h8',
    bug: 'M9 9a3 3 0 016 0v6a3 3 0 01-6 0zM12 6V3M5 8l3 2M19 8l-3 2M4 14h4M16 14h4M6 20l3-2M18 20l-3-2',
    chevron: 'M9 6l6 6-6 6',
    back: 'M15 6l-6 6 6 6',
    forward: 'M9 6l6 6-6 6',
    clock: 'M12 3a9 9 0 100 18 9 9 0 000-18zM12 7v5l3 2',
    download: 'M12 4v11M7 10l5 5 5-5M5 20h14',
    offline: 'M3 3l18 18M8.5 16.5a5 5 0 017 0M5 13a10 10 0 015.2-2.8M19 13a10 10 0 00-2.4-1.7M12 20h.01',
    speaker: 'M7 3h10v18H7zM12 12.5a2.5 2.5 0 100 5 2.5 2.5 0 000-5zM12 7h.01',
    mini: 'M3 5h18v14H3zM12 12h7v5h-7z',
    fullscreen: 'M4 9V4h5M20 9V4h-5M4 15v5h5M20 15v5h-5',
    folder: 'M3 7a2 2 0 012-2h4l2 2h8a2 2 0 012 2v8a2 2 0 01-2 2H5a2 2 0 01-2-2z',
    panel: 'M3 4h18v16H3zM15 4v16',
    album: 'M12 3a9 9 0 100 18 9 9 0 000-18zM12 10a2 2 0 100 4 2 2 0 000-4zM7.5 12a4.5 4.5 0 014.5-4.5',
    music: 'M9 18V5l11-2v13M9 18a3 3 0 11-6 0 3 3 0 016 0zm11-2a3 3 0 11-6 0 3 3 0 016 0z',
  };
  let { name, size = 22, fill = false }: { name: keyof typeof paths | string; size?: number; fill?: boolean } = $props();
</script>

<svg
  width={size}
  height={size}
  viewBox="0 0 24 24"
  fill={fill ? 'currentColor' : 'none'}
  stroke="currentColor"
  stroke-width="2"
  stroke-linecap="round"
  stroke-linejoin="round"
  aria-hidden="true"
>
  <path d={paths[name] ?? ''} />
</svg>
