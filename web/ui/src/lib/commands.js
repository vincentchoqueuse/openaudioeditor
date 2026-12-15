// commands.js — every action of the page, once: its label (and a shorter one for the Menu, under a heading), icon,
// key, what it does and whether it can be done now. The Menu of the top bar and the command palette list them; the
// selection bar and App's keys call the same session functions. Call it inside a reactive context ($derived) so the
// labels and the disabled states follow the session.
import { MOD } from './keys.js';
import { theme } from './theme.svelte.js';

export function commands(s, open) {
  const f = s.file, noSel = !f?.sel, noFile = !f;
  return {
    open: { label: 'Open files… (audio, a video’s sound, data)', icon: 'open', kbd: `${MOD}O`, run: open },
    record: { label: s.recording ? 'Stop recording' : s.recordLabel, icon: 'record', kbd: 'R', run: s.toggleRecord },
    settings: { label: 'Settings (recording, times)', icon: 'settings', run: () => (s.settingsOpen = true) },
    play: { label: s.playing ? 'Stop' : f?.sel ? 'Play the selection' : 'Play', icon: 'play', kbd: 'Space', run: s.togglePlay, disabled: noFile },
    loop: { label: s.loop ? 'Loop off' : 'Loop the selection', icon: 'loop', kbd: 'C', run: s.toggleLoop, on: s.loop },
    before: { label: s.monitor === -2 ? 'Back to the processed sound' : 'Before the effects (hold B)', icon: 'compare', kbd: 'B',
      run: () => s.setMonitor(s.monitor === -2 ? -1 : -2), disabled: !f?.ops?.length, on: s.monitor === -2 },

    wav24: { label: 'Export WAV 24-bit', menu: 'WAV 24-bit', icon: 'download', kbd: `${MOD}E`, run: () => s.exportWav(24), disabled: noFile },
    wav16: { label: 'Export WAV 16-bit', menu: 'WAV 16-bit', icon: 'download', run: () => s.exportWav(16), disabled: noFile },
    wav32: { label: 'Export WAV 32-bit float', menu: 'WAV 32-bit float', icon: 'download', run: () => s.exportWav(32), disabled: noFile },
    opus128: { label: 'Export Opus 128 kb/s', menu: 'Opus 128 kb/s (.opus)', icon: 'download', run: () => s.exportOpus(128000), disabled: noFile },
    opus64: { label: 'Export Opus 64 kb/s, voice', menu: 'Opus 64 kb/s, voice', icon: 'download', run: () => s.exportOpus(64000), disabled: noFile },
    project: { label: 'Export the project (JSON): code, effects, markers, views', menu: 'Project (.json)', icon: 'download', run: s.exportProject, disabled: noFile },
    recipe: { label: 'Export the recipe (JSON)', menu: 'Recipe (JSON)', icon: 'download', run: s.exportRecipe, disabled: noFile },
    showRecipe: { label: 'Show the recipe…', icon: 'recipe', run: () => (s.recipeOpen = true), disabled: noFile },

    undo: { label: 'Undo', icon: 'undo', kbd: `${MOD}Z`, run: s.undo, disabled: !f?.canUndo },
    redo: { label: 'Redo', icon: 'redo', kbd: `⇧${MOD}Z`, run: s.redo, disabled: !f?.canRedo },
    revert: { label: 'Revert to opened', icon: 'undo', run: s.revert, disabled: noFile || f.edits === f.saved },
    close: { label: 'Close file', icon: 'close', run: () => s.close(), disabled: noFile },

    cut: { label: 'Cut', icon: 'cut', kbd: `${MOD}X`, run: () => s.edit('cut'), disabled: noSel },
    copy: { label: 'Copy', icon: 'copy', kbd: `${MOD}C`, run: () => s.edit('copy'), disabled: noSel },
    paste: { label: 'Paste', icon: 'paste', kbd: `${MOD}V`, run: () => s.edit('paste'), disabled: !f?.clipboard },
    delete: { label: 'Delete the selection', icon: 'delete', kbd: '⌫', run: () => s.edit('delete'), disabled: noSel },
    trim: { label: 'Trim: keep only the selection', icon: 'trim', kbd: 'T', run: () => s.edit('trim'), disabled: noSel },
    crop: { label: 'Crop to the selection', icon: 'selrange', run: s.addCrop, disabled: noSel || s.file?.gen != null },
    uncrop: { label: 'Crop: the whole file again', icon: 'wholefile', run: s.uncrop, disabled: noFile },
    selectAll: { label: 'Select all', icon: 'fit', kbd: `${MOD}A`, run: s.selectAll, disabled: noFile },
    zoomSel: { label: 'Zoom to the selection', icon: 'zoomin', run: s.zoomSel, disabled: noSel },
    fit: { label: 'Zoom to the whole sound', icon: 'fit', kbd: '0', run: s.fit, disabled: noFile },

    source: { label: 'Source: the file and its crop, or its code', icon: 'open', kbd: 'O', run: () => (s.stage = 'source') },
    process: { label: 'Effects on the sound', icon: 'stack', kbd: 'P', run: () => (s.stage = 'process') },
    view: { label: 'View: the representations, add or set one', icon: 'analyse', kbd: 'V', run: () => (s.stage = 'view') },
    imageWave: { label: 'Image of the waveform (PNG)', menu: 'Image of the waveform (.png)', icon: 'download', run: () => s.exportImage('wave'), disabled: noFile },
    imageView: { label: 'Image of the view shown (PNG): with its axes and colour bar', menu: 'Image of the view shown (.png)', icon: 'download', run: () => s.exportImage('view'), disabled: noFile || !s.activeRep },
    copyWave: { label: 'Copy the image of the waveform', menu: 'Copy the waveform', icon: 'copy', run: () => s.copyImage('wave'), disabled: noFile },
    copyView: { label: 'Copy the image of the view shown', menu: 'Copy the view shown', icon: 'copy', run: () => s.copyImage('view'), disabled: noFile || !s.activeRep },
    markerT: { label: 'Marker at the cursor, or the selection as an interval', icon: 'marker', kbd: 'M', run: () => s.addMarker('time'), disabled: noFile },
    midi: { label: 'Export the notes as MIDI (.mid): one voice, read by pYIN', menu: 'Notes (.mid)', icon: 'download', run: () => s.exportMidi(), disabled: noFile },
    midiChords: { label: 'Export the chords as MIDI (.mid): several notes at once (a piano, a guitar)', menu: 'Chords (.mid)', icon: 'download', run: () => s.exportMidi(true), disabled: noFile },
    beats: { label: 'Detect the tempo and the beats', icon: 'mtime', run: s.detectBeats, disabled: noFile },
    exportMarkers: { label: 'Export the markers (JSON)', menu: 'Markers (.json)', icon: 'download', run: s.exportMarkers, disabled: !s.file?.markers?.length },
    markers: { label: 'Markers (the panel on the right)', icon: 'marker', kbd: 'K', run: () => (s.stage = 'markers') },
    newFormula: { label: 'New sound from code', menu: 'New sound from code', kbd: '', icon: 'code', run: () => s.openFormula(null, true) },
    editFormula: { label: 'Edit the code of this sound', icon: 'code', run: () => s.openFormula(), disabled: s.file?.gen == null },
    code: { label: s.main === 'code' ? 'Back to the editor' : 'The project as JSON', icon: 'recipe', run: () => (s.main = s.main === 'code' ? 'editor' : 'code') },
    unit: { label: s.unit === 'time' ? 'Times in samples' : 'Times in minutes:seconds', icon: 'settings', run: () => (s.unit = s.unit === 'time' ? 'samples' : 'time') },
    lasso: { label: s.lasso ? 'Spectral lasso off' : 'Spectral lasso: draw a shape on the spectrogram', icon: 'lasso', kbd: 'S',
      run: () => { s.lasso = !s.lasso; if (!s.lasso) s.shape = null; }, disabled: noFile },
    again: { label: s.lastEffect ? `Again: ${s.lastEffect.text}` : 'The last effect again', icon: 'redo', kbd: '.', run: s.repeatEffect, disabled: noFile || !s.lastEffect },
    learn: { label: 'Learn the noise from the selection', icon: 'denoise', run: s.learnNoise, disabled: noSel },
    palette: { label: 'Command palette', icon: 'search', kbd: `${MOD}K`, run: () => s.openPalette() },
    shortcuts: { label: 'Keyboard shortcuts', menu: 'Shortcuts', icon: 'help', kbd: '?', run: () => (s.shortcutsOpen = true) },
    theme: { label: `Theme: ${theme.current.label} (next)`, icon: 'settings', run: theme.next },
  };
}
