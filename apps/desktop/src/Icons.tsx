const strokes = {
  folder: 'M2.5 6V5a1 1 0 0 1 1-1h6l2.5 3h8.5a1 1 0 0 1 1 1v10.5a1 1 0 0 1-1 1h-17a1 1 0 0 1-1-1V6Zm0 4h19',
  folderOpen: 'M2 17V5h7l3 3h8v3M2 19l3-8h17l-3 8Z',
  world: 'M21 12a9 9 0 1 1-18 0 9 9 0 1 1 18 0ZM3 12h18M12 3c-5 4-5 14 0 18 5-4 5-14 0-18Z',
  curve: 'M3 3v17h18M4 15C8 15 7 7 11 7s3 7 6 7 3-6 4-9',
  graph: 'M3 4h6v5H3zM15 15h6v5h-6zM9 6.5c8 0-2 11 6 11M14 6.5h3M20 6.5h1M3 17.5h2',
  film: 'M3 4h18v16H3zM3 8h18M3 16h18M8 4v4m8-4v4M8 16v4m8-4v4',
  image: 'M3 4h18v16H3zM3 17l5-5 3 3 4-5 6 7M8 8h.1',
  clockLine: 'M2 12h6m8 0h6M8 9h8v6H8ZM4 6v3m16 6v3M12 3v3m0 12v3',
  more: 'M5 12h.5m6 0h.5m6 0h.5',
  link: 'm9 15 6-6m-4-3 2-2a5 5 0 1 1 7 7l-2 2m-5 5-2 2a5 5 0 1 1-7-7l2-2',
  minus: 'M5 12h14',
  plus: 'M5 12h14M12 5v14',
  up: 'm6 15 6-6 6 6',
  fit: 'M3 9V4h5m8 0h5v5m0 6v5h-5M8 20H3v-5M8 9h8v6H8Z',
  splitX: 'M3 4h18v16H3zM12 4v16',
  splitY: 'M3 4h18v16H3zM3 12h18',
  merge: 'M3 5h5v14H3zM16 5h5v14h-5M9 12h10m-5-4-4 4 4 4',
  copy: 'M8 8h12v13H8zM15 5V3H3v13h2',
  reset: 'M4 11a8 8 0 1 1 2 7M4 5v6h6',
  undo: 'M8 5 3 10l5 5m-5-5h11c4 0 6 2 6 6v2',
  redo: 'M16 5l5 5-5 5m5-5H10c-4 0-6 2-6 6v2',
  download: 'M12 3v12m-5-5 5 5 5-5M4 16v4h16v-4',
  trash: 'M3 6h18M9 6V3h6v3M6 6l1 15h10l1-15m-8 4v7m4-7v7',
  keyboard: 'M2 5h20v14H2zM6 9h.2m3.8 0h.2m3.8 0h.2m3.8 0h.2M6 12h.2m3.8 0h.2m3.8 0h.2m3.8 0h.2M8 15h8',
  mouse: 'M5 9a7 7 0 0 1 14 0v6a7 7 0 0 1-14 0ZM12 2v7M5 9h14',
  grip: 'M9 5h.25M9 12h.25M9 19h.25M15 5h.25M15 12h.25M15 19h.25',
  filter: 'M3 4h18l-7 9v6l-4 1v-7Z',
  type: 'M4 8V5h16v3M12 5v14m-4 0h8',
  view: 'M2 12s4-7 10-7 10 7 10 7-4 7-10 7S2 12 2 12Zm13 0a3 3 0 1 1-6 0 3 3 0 1 1 6 0Z',
  map: 'M3 6l6-3 6 3 6-3v15l-6 3-6-3-6 3ZM9 3v15M15 6v15',
  tag: 'M3 12V3h9l9 9-9 9ZM8 8h.1',
  cube: 'm12 3 9 5v9l-9 5-9-5V8ZM3 8l9 5 9-5M12 13v9',
  info: 'M21 12a9 9 0 1 1-18 0 9 9 0 1 1 18 0ZM12 11v5M12 7h.1',
  pinView: 'M9 3h6v7l3 3v2H6v-2l3-3ZM12 15v6M7 3h10',
  cursor: 'M4 3l16 10-7 1-3 7Z',
  saved: 'M4 4h13l3 3v13H4ZM8 4v6h8V4M8 20v-6h8v6',
  book: 'M12 6c-3-2-6-2-10-1v14c4-1 7-1 10 1 3-2 6-2 10-1V5c-4-1-7-1-10 1Zm0 0v14',
  layers: 'm3 7 9-5 9 5-9 5-9-5Zm0 5 9 5 9-5M3 17l9 5 9-5',
  grid: 'M3 3h7v7H3zM14 3h7v7h-7zM3 14h7v7H3zM14 14h7v7h-7z',
  outline: 'M4 4h6v5H4zM7 9v10h5M7 13h5M15 11h5v4h-5zM15 17h5v4h-5z',
  pen: 'm15 5 4 4m-2-6a2 2 0 0 1 3 0l1 1a2 2 0 0 1 0 3L8 20l-5 1 1-5ZM5 15l4 4',
  people: 'M15 21v-2a6 6 0 0 0-12 0v2M9 11a4 4 0 1 0 0-8 4 4 0 0 0 0 8Zm8-7a3.5 3.5 0 0 1 0 7m1 3a5 5 0 0 1 3 5v2',
  search: 'M17 10a7 7 0 1 1-14 0 7 7 0 0 1 14 0Zm-2 5 6 6',
  down: 'm6 9 6 6 6-6',
  left: 'm15 6-6 6 6 6',
  right: 'm9 6 6 6-6 6',
  arrow: 'M4 12h16m-6-6 6 6-6 6',
  focus: 'M3 9V4h5m8 0h5v5m0 6v5h-5M8 20H3v-5',
  unfocus: 'M8 4v5H3m18 0h-5V4M3 15h5v5m8 0v-5h5',
  display: 'M3 4h18v13H3zM8 21h8m-4-4v4',
  panels: 'M3 4h18v16H3zM8 4v16m8-16v16',
  startPanel: 'M3 4h18v16H3zM9 4v16',
  endPanel: 'M3 4h18v16H3zM15 4v16',
  pin: 'M19 10c0 5-7 11-7 11S5 15 5 10a7 7 0 1 1 14 0Zm-4.5 0a2.5 2.5 0 1 1-5 0 2.5 2.5 0 1 1 5 0Z',
  clock: 'M21 12a9 9 0 1 1-18 0 9 9 0 0 1 18 0ZM12 7v5l3 2',
  sun: 'M16 12a4 4 0 1 1-8 0 4 4 0 0 1 8 0ZM12 2v2m0 16v2M2 12h2m16 0h2M5 5l1.4 1.4m11.2 11.2L19 19m0-14-1.4 1.4M6.4 17.6 5 19',
  moon: 'M10 3a9 9 0 1 0 11 11A8.5 8.5 0 0 1 10 3Z',
  density: 'M4 5h16M4 12h16M4 19h16',
  close: 'm6 6 12 12M18 6 6 18',
  check: 'm4 12 5 5L20 6',
  settings: 'M3 7h4m5 0h9M3 17h9m5 0h4M12 7a2.5 2.5 0 1 1-5 0 2.5 2.5 0 1 1 5 0Zm5 10a2.5 2.5 0 1 1-5 0 2.5 2.5 0 1 1 5 0Z',
  document: 'M5 3h9l5 5v13H5zM14 3v5h5M9 12h6m-6 4h4',
  home: 'M2 11 12 3l10 8M5 9v12h5v-7h4v7h5V9',
  file: 'M5 3h9l5 5v13H5ZM14 3v5h5',
  filePlus: 'M5 3h9l5 5v13H5ZM14 3v5h5M9 14h6m-3-3v6',
  folderPlus: 'M2.5 6V5a1 1 0 0 1 1-1h6l2.5 3h8.5a1 1 0 0 1 1 1v10.5a1 1 0 0 1-1 1h-17a1 1 0 0 1-1-1V6ZM9 13h6m-3-3v6',
  refresh: 'M4 10a8 8 0 0 1 13.7-3.6L20 9m0-5v5h-5m5 5a8 8 0 0 1-13.7 3.6L4 15m0 5v-5h5',
  warning: 'M12 3 2 20h20ZM12 9v4m0 3h.1',
  chevrons: 'm8 9 4-4 4 4m-8 6 4 4 4-4',
  chevronsLeft: 'm12 6-6 6 6 6m6-12-6 6 6 6',
  chevronsRight: 'm6 6 6 6-6 6m6-12 6 6-6 6',
  menu: 'M3 6h18M3 12h18M3 18h18',
  external: 'M11 5H4v15h15v-7M14 3h7v7m0-7L10 14',
  history: 'M3 11a9 9 0 1 1 2 7M3 5v6h6M12 7v5l3 2',
  checkCircle: 'M21 12a9 9 0 1 1-18 0 9 9 0 1 1 18 0ZM8 12l3 3 5-6',
  writing: 'M13 4H4v16h16v-7M9 15l1-4 9-9 3 3-9 9ZM17 4l3 3',
  text: 'M4 5h16M4 10h13M4 15h16M4 20h9',
} as const

const icons = {
  ...strokes,
  save: strokes.saved,
  pencil: strokes.pen,
  chevronUp: strokes.up,
  chevronDown: strokes.down,
  chevronLeft: strokes.left,
  chevronRight: strokes.right,
} as const

export type IconName = keyof typeof icons

export function Icon({ name, size = 16 }: { name: IconName; size?: number }) {
  return <svg aria-hidden="true" className="icon" width={size} height={size} viewBox="0 0 24 24"
    stroke="currentColor" strokeWidth="1.65" strokeLinecap="round" strokeLinejoin="round" fill="none">
    <path d={icons[name]} />
  </svg>
}

export function Mark() {
  return <svg className="studio-mark" width="24" height="22" viewBox="0 0 26 23" fill="currentColor" aria-hidden="true">
    <path d="M.3 3h5.3l7.1 12.2 7.2-12.2h5.4L14.5 21h-3.6Z"/>
    <path d="M8.4 3h8.7l-4.4 7.4Z" fill="var(--ink)"/>
  </svg>
}
