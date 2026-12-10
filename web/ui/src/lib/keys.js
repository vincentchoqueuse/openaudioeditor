// keys.js — which keyboard events belong to a control rather than to the app's shortcuts: typing in a text field
// or a menu keeps every key; a slider or a checkbox only keeps the keys that operate it (arrows, Home / End, Space
// on a checkbox); a focused button keeps Space and Enter (its own click). Also the list of shortcuts shown by `?`.
const TEXT_TYPES = new Set(['text', 'search', 'number', 'email', 'url', 'password', 'tel']);

export function keyIsForControl(e) {
  const t = e.target, tag = t?.tagName;
  if (tag === 'TEXTAREA' || tag === 'SELECT' || t?.isContentEditable) return true;
  if (tag === 'INPUT') {
    if (TEXT_TYPES.has(t.type)) return true;
    if (t.type === 'range') return /^(Arrow|Home|End|Page)/.test(e.code);
    return e.code === 'Space';
  }
  if (tag === 'BUTTON') return e.code === 'Space' || e.code === 'Enter';
  return false;
}

export const isMac = typeof navigator !== 'undefined' && /Mac|iPhone|iPad/.test(navigator.platform);
export const MOD = isMac ? '⌘' : 'Ctrl+';

export const SHORTCUTS = [
  ['Space', 'Play / stop (the selection, else from the cursor)'],
  [`${MOD}O`, 'Open files'],
  ['R', 'Start / stop recording (inserted at the cursor)'],
  [`${MOD}X  ${MOD}C  ${MOD}V`, 'Cut, copy, paste (replaces the selection)'],
  ['Delete', 'Delete the marker picked, else the selection'],
  ['T', 'Trim: keep only the selection'],
  [`${MOD}Z  ⇧${MOD}Z`, 'Undo, redo'],
  [`${MOD}A`, 'Select all'],
  ['A  /', 'Add an effect: type a few letters of its name, Enter (on the selection, else the whole sound)'],
  ['G  N  L  E  D', 'Add a Gain, Normalize, Loudness, Equalizer, Denoise to the stack'],
  ['.', 'The last effect again, with the settings it was left at'],
  ['+  −  0', 'Zoom in, out, whole file'],
  [`${MOD} + wheel`, 'Zoom in time (on the spectrum: in frequency)'],
  ['Alt + wheel', 'Zoom in Y: the amplitude of the waveform, the frequencies of a time-frequency view, the levels of the spectrum'],
  ['←  →', 'The cursor a step back or on (finer as you zoom in); with Alt or Ctrl: to the next marker'],
  ['⇧ + ←  →  Home  End', 'Select from the cursor, as in a text'],
  ['Home  End', 'Cursor to the start, the end'],
  ['Page Up  Page Down', 'The view one screen back or on'],
  ['O  P  V  K', 'The panel on the right: Source, Effects, View, Markers'],
  ['M', 'A marker at the cursor (the selection: an interval)'],
  ['B (held)', 'Before: the sound with no effect, heard and drawn'],
  ['C', 'Loop: the selection, else the whole sound'],
  ['S', 'Spectral lasso: draw a shape on a time-frequency view, then attenuate or isolate it'],
  ['Alt-click a power button', 'That effect alone (Escape ends it)'],
  [`${MOD}K`, 'Command palette: any effect, view, file or action, by typing; a value after the name sets it (gain -3, low cut 80, go 1:23, select 10 20)'],
  [`${MOD}E`, 'Export WAV'],
  ['?', 'This sheet'],
  ['Esc', 'Close the dialog, clear the selection'],
];
