// theme.svelte.js — the page's theme, picked from a list (the sidebar's theme menu, or cycled by the command):
// "auto" follows the system, "light" and "dark" force it; then four instrument panels of science-fiction films,
// which share their decoration (thin square lines, corner brackets, a grid, a glow: `data-hud` in app.css) and
// differ by their colours: HUD (cyan), Nostromo (amber, Alien's terminals), Phosphor (green, an old monitor) and
// Mono (black and white). The data-theme attribute app.css reads; each theme's spectrogram map (colormap.js
// themeMap). The choice stays in this browser and applies from the first screen; `rev` moves with it, for the
// canvases to draw again in the new colours.
const KEY = 'oaeditor.theme';

// id, name, the two colours of its swatch (background, accent), and whether it is an instrument panel
export const THEMES = [
  { id: 'auto', label: 'As the system', swatch: ['#f7f7f5', '#0e1013'], hud: false },
  { id: 'light', label: 'Light', swatch: ['#f7f7f5', '#2f86c9'], hud: false },
  { id: 'dark', label: 'Dark', swatch: ['#0e1013', '#62b4ea'], hud: false },
  { id: 'hud', label: 'HUD · cyan', swatch: ['#03070a', '#38e8ff'], hud: true },
  { id: 'amber', label: 'Nostromo · amber', swatch: ['#0a0602', '#ffb02e'], hud: true },
  { id: 'green', label: 'Phosphor · green', swatch: ['#010603', '#39ff7a'], hud: true },
  { id: 'mono', label: 'Mono · black and white', swatch: ['#000000', '#ffffff'], hud: true },
];
const byId = (id) => THEMES.find((t) => t.id === id) ?? THEMES[0];

function apply(mode) {
  if (typeof document === 'undefined') return;
  const root = document.documentElement;
  if (mode === 'auto') delete root.dataset.theme;
  else root.dataset.theme = mode;
  if (byId(mode).hud) root.dataset.hud = '';
  else delete root.dataset.hud;
}

class Theme {
  mode = $state((() => { try { return byId(localStorage.getItem(KEY)).id; } catch { return 'auto'; } })());
  rev = $state(0);
  constructor() { apply(this.mode); }
  get current() { return byId(this.mode); }
  set = (id) => {
    this.mode = byId(id).id;
    apply(this.mode);
    this.rev++;
    try { localStorage.setItem(KEY, this.mode); } catch { /* storage unavailable */ }
  };
  next = () => this.set(THEMES[(THEMES.findIndex((t) => t.id === this.mode) + 1) % THEMES.length].id);
}

export const theme = new Theme();
