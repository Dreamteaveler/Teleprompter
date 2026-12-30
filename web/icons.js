// Shared line icons, drawn on a 24px grid. No icon font or external resources.
const strokes = {
  back:'M19 12H5m6-6-6 6 6 6',
  forward:'M5 12h14m-6-6 6 6-6 6',
  close:'M6 6l12 12M6 18 18 6',
  play:'M7 4.5v15l12-7.5Z', pause:'M8 5v14M16 5v14',
  reset:'M3 5v6h6M3.5 10a9 9 0 1 1 1.8 8',
  panel:'M4 5h16v14H4zM4 14h16M8 17h.5M12 17h4',
  full:'M4 9V4h5m6 0h5v5m0 6v5h-5M9 20H4v-5',
  shrink:'M9 4v5H4m16 0h-5V4M4 15h5v5m6 0v-5h5',
  screenFull:'M3 8V4h5m8 0h5v4m0 8v4h-5M8 20H3v-4M12 7v10M5 12l3-3v6zM19 12l-3-3v6z',
  smaller:'M2 18 7.5 6 13 18M4.2 13h6.6M15 12h7',
  larger:'M2 18 7.5 6 13 18M4.2 13h6.6M15 12h7M18.5 8.5v7',
  guide:'M3 6h18M3 18h18M3 10l3 2-3 2m18-4-3 2 3 2',
  screen:'M2 4h20v13H2zM8 21h8m-4-4v4 M12 7v7m-6-3 2-2v4zM18 11l-2-2v4z',
  settings:'M3 6h4m4 0h10M3 12h10m4 0h4M3 18h4m4 0h10M7 4h4v4H7zM13 10h4v4h-4zM7 16h4v4H7z',
  edit:'M4 20l5-1L21 7l-4-4L5 15zM14 6l4 4M13 20h8',
  save:'M4 4h13l3 3v13H4zM8 4v6h8V4M8 20v-6h8v6',
  check:'M4 13l5 5L20 6',
  undo:'M8 5 3 10l5 5M3 10h11a6 6 0 0 1 6 6v2',
  redo:'M16 5l5 5-5 5m5-5H10a6 6 0 0 0-6 6v2',
  image:'M3 4h18v16H3zM3 17l6-6 4 4 3-3 5 5M15 8a1 1 0 1 1 2 0 1 1 0 0 1-2 0',
  table:'M3 4h18v16H3zM3 9h18M3 14h18M9 9v11M15 9v11',
  list:'M9 6h12M9 12h12M9 18h12M3 6h1M3 12h1M3 18h1',
  left:'M3 5h18M3 10h11M3 15h18M3 20h13',
  center:'M3 5h18M7 10h10M3 15h18M6 20h12',
  highlight:'m6 14 10-10 5 5-10 10zM3 21h7M5 20l3-3',
  key:'M2 5h20v14H2zM6 9h.2m3.8 0h.2m3.8 0h.2m3.8 0h.2M6 12h.2m3.8 0h.2m3.8 0h.2m3.8 0h.2M8 15h8',
  more:'M5 12h.2M12 12h.2M19 12h.2',
  find:'M17 17l4 4M18 10.5a7.5 7.5 0 1 1-15 0 7.5 7.5 0 1 1 15 0',
  export:'M12 15V3m-5 5 5-5 5 5M4 14v6h16v-6',
  clock:'M21 12a9 9 0 1 1-18 0 9 9 0 1 1 18 0M12 7v5l3 2',
  minus:'M5 12h14', plus:'M5 12h14M12 5v14',
  prev:'M6 15l6-6 6 6', next:'M6 9l6 6 6-6',
  bookmark:'M6 3h12v18l-6-4-6 4z',
  trash:'M3 6h18M5 6l1 15h12l1-15M9 6V3h6v3M10 10v7m4-7v7',
};
export function icon(name,size=18) {
  const weight = name === 'pause' ? 3.5 : name === 'more' ? 3 : 1.8;
  const fill = name === 'play' ? 'currentColor' : 'none';
  return `<svg class="ui-icon" aria-hidden="true" width="${size}" height="${size}" viewBox="0 0 24 24" fill="${fill}" stroke="currentColor" stroke-width="${weight}" stroke-linecap="round" stroke-linejoin="round"><path d="${strokes[name] || ''}"/></svg>`;
}
