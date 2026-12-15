// reps.js — the representations View can show, stacked under the waveform: any of the time-frequency
// methods (each with its own settings), the Fourier spectrum and the cepstrum of the whole sound (or of the
// selection, or of interval markers: their scope). A
// representation is a plain object kept in the session's list (and remembered): { id, kind, ...its settings }.
// The instantaneous view ('inst') demodulates one component: its amplitude and its frequency against time.
// The empirical modes ('modes': one lane per mode) and the Hilbert-Huang spectrum (method 8) share the settings of the
// decomposition (EMD_DEFAULTS).
import { METHODS, FAMILIES, LENGTHS, WINDOW_NAMES, EMD_FAMILY, EMD_KINDS, ORDERS, PITCH_LOW, PITCH_HIGH, PITCH_DEFAULT, nearestNote, isHht, isPitch, isChords, isSpreadKernel, ms, waveletName } from './methods.js';
import { SCALES } from './freqscale.js';
import { fmtFreq } from './timefmt.js';

// emd: 0 EMD, 1 EEMD, 2 CEEMDAN; sift: 0 Rilling's criterion, 1 fixed (siftK siftings), 2 S-number (siftK)
export const EMD_DEFAULTS = Object.freeze({ emd: 0, sift: 1, siftK: 10, trials: 20, noise: 0.2, maxModes: 0 });
export const EMD_BUDGET = 2500;
export const TF_DEFAULTS = Object.freeze({ win: 2048, scale: 1, floorDb: -100, topDb: -10, window: 0, cmap: 'theme', method: 0,
  omega0: 6, wavelet: 0, wparams: {}, sigma: 1, smooth: 256, budget: 350, chan: -1, subM: 32, order: 'mdl', sines: 4, pitchMin: PITCH_DEFAULT.min, pitchMax: PITCH_DEFAULT.max, pitchFrame: 2048, notesFloor: -20, notesStiff: true, a4: 0,
  notes: true, ...EMD_DEFAULTS });
// demod: 0 the analytic signal (Hilbert), 1 the Teager-Kaiser operator (DESA-1); the band kept, lo–hi Hz (hi 0:
// the whole sound); scale: the frequency axis, 0 linear, 1 log
export const INST_DEFAULTS = Object.freeze({ demod: 0, lo: 0, hi: 0, scale: 0, chan: -1 });
export const DEMODS = [{ id: 0, label: 'Hilbert', title: 'The analytic signal (Gabor 1946): its modulus and its phase\'s slope. Global, robust to noise' },
  { id: 1, label: 'Teager-Kaiser', title: 'The energy operator and its separation algorithm DESA-1 (Maragos, Kaiser & Quatieri 1993): five samples at a time, follows fast modulations, squares the noise' }];
export const MODES_DEFAULTS = Object.freeze({ ...EMD_DEFAULTS, budget: EMD_BUDGET, chan: -1 });
// lines: the high-resolution analysis drawn over the spectrum ('off', 'rootmusic' or 'esprit'), with its model;
// scale: its frequency axis, 0 linear (from 0 Hz: harmonics evenly apart), 1 log
export const SPECTRUM_DEFAULTS = Object.freeze({ n: 8192, window: 0, overlap: 0.5, density: false, scale: 1, scope: 'whole', ranges: [], chan: -1, lines: 'off', subM: 64, order: 'mdl', sines: 8 });
// the cepstrum: frames as the spectrum's (its Welch average), shown up to qmax ms of quefrency
export const CEPSTRUM_DEFAULTS = Object.freeze({ n: 4096, window: 0, overlap: 0.5, scope: 'whole', ranges: [], chan: -1, qmax: 25 });
export const QMAXES = [{ id: 10, label: '10 ms' }, { id: 25, label: '25 ms' }, { id: 50, label: '50 ms' }, { id: 100, label: '100 ms' }];
export const OVERLAPS = [{ id: 0, label: '0 %' }, { id: 0.25, label: '25 %' }, { id: 0.5, label: '50 %' }, { id: 0.75, label: '75 %' }, { id: 0.875, label: '87.5 %' }];
export const LINE_METHODS = [{ id: 'off', label: 'Off' }, { id: 'rootmusic', label: 'root-MUSIC', title: 'The roots of the MUSIC polynomial (Barabell 1983)' },
  { id: 'esprit', label: 'ESPRIT', title: 'Total-least-squares ESPRIT (Roy & Kailath 1989): with each line\'s damping' }];
export const SPECTRUM_WINDOWS = [{ id: 0, label: 'Hann' }, { id: 1, label: 'Hamming' }, { id: 2, label: 'BH', title: 'Blackman-Harris' }, { id: 3, label: 'Rect' }];
export const FRAMES = [1024, 2048, 4096, 8192, 16384, 32768];
// what is analysed of a stereo sound: the mean of its channels, one of them, or the side (half their difference:
// what is not in the centre). The engine's codes: -1, 0, 1, -2.
export const CHANNELS = [{ id: -1, label: 'Mix', title: 'The mean of the channels' }, { id: 0, label: 'Left' }, { id: 1, label: 'Right' },
  { id: -2, label: 'Side', title: 'Half the difference of left and right: what is not in the centre' }];
const chanName = (r, nch) => (nch > 1 && (r.chan ?? -1) !== -1 ? CHANNELS.find((c) => c.id === r.chan)?.label.toLowerCase() : '');

let seq = 0;
const uid = () => `r${Date.now().toString(36)}${(seq++).toString(36)}`;

// type: a time-frequency method's code (0–11), 'modes' or 'spectrum'
export function newRep(type) {
  if (type === 'spectrum') return { id: uid(), kind: 'spectrum', ...SPECTRUM_DEFAULTS };
  if (type === 'cepstrum') return { id: uid(), kind: 'cepstrum', ...CEPSTRUM_DEFAULTS };
  if (type === 'modes') return { id: uid(), kind: 'modes', ...MODES_DEFAULTS };
  if (type === 'inst') return { id: uid(), kind: 'inst', ...INST_DEFAULTS };
  return { id: uid(), kind: 'tf', ...tfDefaults(type) };
}

// a method's own defaults: the Hilbert-Huang spectrum's budget and floor; a lag window of 512 for the Cohen kernels
// that spread with the lag (their cost grows as L²)
const tfDefaults = (method) => ({ ...TF_DEFAULTS, method, ...(isHht(method) ? { budget: EMD_BUDGET, floorDb: -80 } : {}), ...(isSpreadKernel(method) ? { win: 512 } : {}) });

// "m 32 · MDL" or "m 32 · 4 sines"
export const subSummary = (r) => `m ${r.subM ?? 32} · ${r.order === 'set' ? `${r.sines} sines` : ORDERS.find((o) => o.id === (r.order ?? 'mdl'))?.label}`;

// the settings a representation comes back to (Reset)
export const defaultsOf = (r) =>
  r.kind === 'tf' ? tfDefaults(r.method) : r.kind === 'spectrum' ? { ...SPECTRUM_DEFAULTS } : r.kind === 'cepstrum' ? { ...CEPSTRUM_DEFAULTS } : r.kind === 'modes' ? { ...MODES_DEFAULTS } : r.kind === 'inst' ? { ...INST_DEFAULTS } : {};

// one line of a decomposition's settings: "CEEMDAN · 20 trials · 10 siftings"
export function emdSummary(r) {
  const kind = EMD_KINDS.find((k) => k.id === r.emd)?.label ?? 'EMD';
  const sift = r.sift === 0 ? 'criterion' : r.sift === 2 ? `S = ${r.siftK}` : `${r.siftK} siftings`;
  return [kind, r.emd ? `${r.trials} trials` : '', sift].filter(Boolean).join(' · ');
}

export const defaultReps = () => [newRep(0), newRep('spectrum')];
// a remembered list as this version reads it (rev: the version that wrote it, 1 when it said none): the
// Levenberg-Marquardt reassignment, no longer offered, as the classical one; magma, the default map of before
// (kept with every view, so not known from a choice), as the theme's; the kinds since removed dropped
export const VIEWS_REV = 2;
export function readReps(list, rev = 1) {
  if (!Array.isArray(list)) return null;
  return list.map((r) => (r?.kind === 'tf' && r.method === 2 ? { ...r, method: 1 } : r))
    .map((r) => (rev < 2 && r?.kind === 'tf' && r.cmap === 'magma' ? { ...r, cmap: 'theme' } : r))
    .filter(knownRep);
}
// the kinds still offered (a remembered list may hold one since removed: the levels; the subspace methods as
// time-frequency views, now the spectrum's lines)
export const knownRep = (r) => r && ((r.kind === 'tf' && r.method in METHODS) || ['modes', 'inst', 'spectrum', 'cepstrum'].includes(r.kind));

export function repName(r) {
  if (r.kind === 'spectrum') return 'Spectrum';
  if (r.kind === 'cepstrum') return 'Cepstrum';
  if (r.kind === 'modes') return 'Empirical modes';
  if (r.kind === 'inst') return 'Instantaneous';
  return METHODS[r.method]?.label ?? 'Time-frequency';
}

export const repIcon = (r) => (r.kind === 'spectrum' || r.kind === 'cepstrum' ? 'eq' : r.kind === 'modes' || r.kind === 'inst' || isHht(r.method) ? 'modes' : 'analyse');

// one line of what a folded card is set to
export function repSummary(r, rate, nch = 1) {
  if (r.kind === 'inst') return [DEMODS.find((d) => d.id === (r.demod ?? 0))?.label, r.hi > 0 ? `${fmtFreq(r.lo)} – ${fmtFreq(r.hi)}` : 'whole band', chanName(r, nch)].filter(Boolean).join(' · ');
  if (r.kind === 'cepstrum') return [`${r.n} points`, SPECTRUM_WINDOWS.find((w) => w.id === r.window)?.label, `up to ${r.qmax ?? 25} ms`, chanName(r, nch)].filter(Boolean).join(' · ');
  if (r.kind === 'spectrum') return [`${r.n} points · ${(rate / r.n).toFixed(1)} Hz`, SPECTRUM_WINDOWS.find((w) => w.id === r.window)?.label, `${Math.round((r.overlap ?? 0.5) * 1000) / 10} %`,
    (r.lines ?? 'off') !== 'off' ? `${LINE_METHODS.find((l) => l.id === r.lines)?.label} ${subSummary(r)}` : '', chanName(r, nch)].filter(Boolean).join(' · ');
  if (r.kind === 'modes' || isHht(r.method)) return [emdSummary(r), r.kind === 'tf' ? SCALES.find((x) => x.id === r.scale)?.label?.toLowerCase() : '', chanName(r, nch)].filter(Boolean).join(' · ');
  if (isChords(r.method)) return [`floor ${r.notesFloor ?? -20} dB`, r.notesStiff === false ? 'harmonic' : 'stiff strings', r.a4 ? `A4 ${r.a4} Hz` : '', chanName(r, nch)].filter(Boolean).join(' · ');
  if (isPitch(r.method)) {
    return [`${nearestNote(PITCH_LOW, r.pitchMin ?? PITCH_DEFAULT.min).name}–${nearestNote(PITCH_HIGH, r.pitchMax ?? PITCH_DEFAULT.max).name}`, `frame ${r.pitchFrame ?? 2048}`, r.a4 ? `A4 ${r.a4} Hz` : '', chanName(r, nch)].filter(Boolean).join(' · ');
  }
  const win = r.method === 4 || r.method === 5 ? waveletName(r) : r.method === 13 ? `${WINDOW_NAMES[r.window]} · σ ${r.sigma ?? 1}` : WINDOW_NAMES[r.window];
  return [`${r.win} · ${ms(r.win, rate)}`, win, SCALES.find((x) => x.id === r.scale)?.label?.toLowerCase(), chanName(r, nch)].filter(Boolean).join(' · ');
}

// every kind of view that can be added, in the order they are offered (the palette's "Add a view"): the
// time-frequency methods by family (the modes' lanes with the Hilbert-Huang spectrum), then the rest.
// { type (what newRep takes), label, family, help (one line), icon }
export const VIEW_KINDS = [
  ...FAMILIES.flatMap(([family, ms]) => [
    ...(family === EMD_FAMILY ? [{ type: 'modes', label: 'Intrinsic mode functions', family, icon: 'modes',
      help: 'The sound taken apart into its empirical modes (EMD, EEMD, CEEMDAN): one lane per mode, each with its mean frequency and share of the energy' }] : []),
    ...ms.map((m) => ({ type: m.id, label: m.label, family, help: m.help, icon: isHht(m.id) ? 'modes' : 'analyse' })),
  ]),
  { type: 'inst', label: 'Instantaneous amplitude and frequency', family: 'One component', icon: 'modes',
    help: 'One component demodulated, the whole sound or a band: its envelope and its frequency along time (Hilbert, Teager-Kaiser)' },
  { type: 'spectrum', label: 'Spectrum', family: 'Fourier', icon: 'eq',
    help: 'The Welch-averaged spectrum of the whole sound, the selection or intervals: its peaks in Hz and notes, optionally its lines (MUSIC, ESPRIT)' },
  { type: 'cepstrum', label: 'Cepstrum', family: 'Fourier', icon: 'eq',
    help: 'IFFT(ln|X|) of the same spectrum: a period reads as a peak, named with its F0 and note' },
];

export { LENGTHS };

// what a spectrum analyses (its scope): the whole sound (whole, at first); the selection (selection: the whole
// sound while there is none); or the interval markers chosen by name (ranges: one curve each; none of them on this
// sound: the whole). A scope no longer offered (a remembered 'sel', when the selection was the default) is the whole.
export const SCOPES = [{ id: 'whole', label: 'All', title: 'The whole sound' }, { id: 'selection', label: 'Selection', title: 'The selection (the whole sound while there is none)' },
  { id: 'ranges', label: 'Ranges', title: 'Interval markers, one curve each in its colour: to compare them' }];
export const scopeOf = (o) => (SCOPES.some((x) => x.id === o?.scope) ? o.scope : 'whole');
export function spectrumScopes(f, o) {
  if (!f) return [];
  const whole = { key: 'whole', name: 'the whole sound', a: 0, b: f.length, color: null }, scope = scopeOf(o);
  if (scope === 'ranges') {
    const out = (f.markers ?? []).filter((m) => m.kind === 'range' && (o.ranges ?? []).includes(m.name))
      .map((m) => ({ key: m.id, name: m.name, a: Math.max(0, Math.round(m.at * f.rate)), b: Math.min(f.length, Math.round(m.to * f.rate)), color: m.color }))
      .filter((x) => x.b > x.a);
    if (out.length) return out;
  }
  return [scope === 'selection' && f.sel ? { key: 'sel', name: 'the selection', a: f.sel.a, b: f.sel.b, color: null } : whole];
}
