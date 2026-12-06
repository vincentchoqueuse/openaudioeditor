// colormap.js — 256-entry RGBA lookup tables for the spectrogram levels (0..255 from analysis.wasm). At first a view
// is drawn in the interface's colours ('theme': one hue, its lightness rising — azure for the light and dark themes,
// ice, amber, phosphor and grey for the instrument panels); magma and viridis (perceptually uniform, from
// matplotlib's anchor colors, interpolated) and grey are the other choices. Never a rainbow.
const ANCHORS = {
  magma: ['#000004', '#1c1044', '#4f127b', '#812581', '#b5367a', '#e55064', '#fb8761', '#fec287', '#fcfdbf'],
  viridis: ['#440154', '#472d7b', '#3b528b', '#2c728e', '#21918c', '#28ae80', '#5ec962', '#addc30', '#fde725'],
  grey: ['#000000', '#ffffff'],
  azure: ['#04070b', '#081320', '#0c2238', '#113553', '#184b73', '#226596', '#3382bb', '#4b9fdb', '#7dc0f0', '#bfe1fa', '#f3faff'],
  amber: ['#020100', '#1a0d02', '#3d1f04', '#663405', '#8f4c06', '#b86808', '#e08a12', '#ffb02e', '#ffd27a', '#fff3d6'],
  phosphor: ['#000300', '#021a07', '#043511', '#06521b', '#087226', '#0b9632', '#13bb40', '#3fe065', '#a6ffb6', '#effff2'],
  ice: ['#010406', '#03131a', '#052a35', '#08445a', '#0b6380', '#1087a6', '#24adc9', '#5bd3e8', '#b4f2fb', '#f4feff'],
};

// the map drawn: 'theme' is the map of the page's theme (data-theme; none: as the system, azure as light and dark)
const THEME_MAP = { hud: 'ice', amber: 'amber', green: 'phosphor', mono: 'grey' };
export const themeMap = (theme) => THEME_MAP[theme] ?? 'azure';
export const shownMap = (name) => (name === 'theme' ? themeMap(typeof document !== 'undefined' ? document.documentElement.dataset.theme : undefined) : name);

const cache = {};
export function lut(name) {
  if (cache[name]) return cache[name];
  const stops = (ANCHORS[name] ?? ANCHORS.magma).map((h) => [1, 3, 5].map((i) => parseInt(h.slice(i, i + 2), 16)));
  const out = new Uint32Array(256);
  const view = new Uint8Array(out.buffer);
  for (let i = 0; i < 256; i++) {
    const x = (i / 255) * (stops.length - 1), k = Math.min(stops.length - 2, Math.floor(x)), f = x - k;
    for (let c = 0; c < 3; c++) view[i * 4 + c] = Math.round(stops[k][c] * (1 - f) + stops[k + 1][c] * f);
    view[i * 4 + 3] = 255;
  }
  return (cache[name] = out);
}
// the maps offered, the default first (the others stay readable: a remembered view may name one)
export const COLORMAPS = [{ id: 'theme', label: 'Theme: the interface\'s colours' }, { id: 'magma', label: 'Magma' }, { id: 'viridis', label: 'Viridis' }, { id: 'grey', label: 'Grey' }];
// a map as a CSS gradient, left (quiet) to right (loud): its swatch
// the anchors of a colormap, dark to bright (a colour bar)
export const ANCHOR_LIST = (name) => ANCHORS[name] ?? ANCHORS.magma;
export const gradient = (name) => `linear-gradient(90deg, ${(ANCHORS[name] ?? ANCHORS.magma).join(', ')})`;
