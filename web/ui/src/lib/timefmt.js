// timefmt.js — how times and sounds read on the page: m:ss.mmm (h:mm:ss.mmm past an hour) or a frame count, typed
// back; the step of the ruler's ticks for a given zoom (1, 2, 5 × 10^k seconds, at least `minPx` apart); a sample
// rate, the channels, a frequency and its note; a frequency typed.
export function fmtTime(frames, rate, unit = 'time') {
  if (unit === 'samples') return String(Math.round(frames));
  const t = Math.max(0, frames / rate);
  const h = Math.floor(t / 3600), m = Math.floor((t % 3600) / 60), s = t % 60;
  const ss = s.toFixed(3).padStart(6, '0');
  return h ? `${h}:${String(m).padStart(2, '0')}:${ss}` : `${m}:${ss}`;
}

// a length in whole seconds, for lists: 0:04
export const fmtSeconds = (frames, rate) => fmtTime(Math.round(frames / rate) * rate, rate).replace(/\.\d+$/, '');

// a sample rate: 44.1 kHz (short: 44.1k); below 1 kHz in Hz (250 Hz), above 1 MHz in MHz
export const fmtRate = (rate, short = false) =>
  rate < 1000 ? `${+rate.toPrecision(4)}${short ? '' : ' '}Hz` : rate >= 1e6 ? `${+(rate / 1e6).toPrecision(4)}${short ? 'M' : ' MHz'}` : `${+(rate / 1000).toFixed(2)}${short ? 'k' : ' kHz'}`;
// a tempo, in beats per minute
export const fmtBpm = (bpm) => `${bpm.toFixed(1)} BPM`;
export const fmtChannels = (n) => (n === 1 ? 'mono' : n === 2 ? 'stereo' : `${n} ch`);
// what a sound is: 44.1 kHz · stereo
export const fmtFormat = (rate, channels, short = false) => `${fmtRate(rate, short)} · ${fmtChannels(channels)}`;
// a frequency: 440.0 Hz, 3.31 kHz (`digits` after the point in kHz)
export const fmtFreq = (f, digits = 2) => (f >= 1000 ? `${(f / 1000).toFixed(digits)} kHz` : `${f.toFixed(f >= 100 ? 0 : 1)} Hz`);

// a frequency typed, in Hz: 1500, 1.5k, 1,5 kHz, 2e3 Hz, 0.2 MHz; NaN when it is not one (the inverse of fmtFreq)
export function parseFreq(text) {
  const m = /^\s*(\d*[.,]?\d+(?:e[+-]?\d+)?)\s*(k|m)?\s*(?:hz)?\s*$/i.exec(String(text ?? ''));
  if (!m) return NaN;
  const scale = { k: 1e3, m: 1e6 }[m[2]?.toLowerCase()] ?? 1;
  return parseFloat(m[1].replace(',', '.')) * scale;
}

// a sample rate typed (the same reading as a frequency: 44.1k, 48 kHz, 8000)
export const parseRate = parseFreq;

export function tickStep(secondsPerPx, minPx = 80) {
  const want = secondsPerPx * minPx;
  const p = 10 ** Math.floor(Math.log10(want));
  for (const k of [1, 2, 5, 10]) if (k * p >= want) return k * p;
  return 10 * p;
}

export function fmtTick(t, step) {
  if (t < 0) return `−${fmtTick(-t, step)}`; // before the sound: the part of the file the crop leaves out
  const m = Math.floor(t / 60), s = t - m * 60;
  // as many decimals as the step needs (down to tenths of a millisecond and below, deep in a zoom)
  const dec = step >= 1 ? 0 : Math.min(6, Math.ceil(-Math.log10(step) - 1e-9));
  const ss = s.toFixed(dec).padStart(dec ? 3 + dec : 2, '0');
  return m ? `${m}:${ss}` : `${s.toFixed(dec)}s`;
}

export function noteName(f) {
  if (!(f > 0)) return '';
  const n = 69 + 12 * Math.log2(f / 440), r = Math.round(n);
  const names = ['C', 'C♯', 'D', 'D♯', 'E', 'F', 'F♯', 'G', 'G♯', 'A', 'A♯', 'B'];
  const cents = Math.round((n - r) * 100);
  return `${names[((r % 12) + 12) % 12]}${Math.floor(r / 12) - 1}${cents ? ` ${cents > 0 ? '+' : '−'}${Math.abs(cents)} ct` : ''}`;
}

// a time typed in a field: frames in the `samples` unit, else [h:]m:ss.mmm or seconds; null when unreadable
export function parseTime(text, rate, unit = 'time') {
  const t = String(text).trim().replace(',', '.');
  if (unit === 'samples') return /^\d+$/.test(t) ? +t : null;
  if (!/^(\d+:){0,2}\d+(\.\d*)?$/.test(t)) return null;
  const secs = t.split(':').reduce((acc, part) => acc * 60 + +part, 0);
  return Number.isFinite(secs) ? Math.round(secs * rate) : null;
}
