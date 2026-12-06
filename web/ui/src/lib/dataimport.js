// dataimport.js — signals that are not sound files: a table of numbers (CSV, TSV, TXT: comma, semicolon, tab or
// spaces; a decimal comma with semicolons; a header row or not; lines starting with # or % skipped) or a NumPy
// array (.npy: float or integer, 1-D, or 2-D with the channels as its short dimension). What is found is described
// for the import dialog (DataImport.svelte): the columns, a time column if one is (named so, or rising evenly), the
// sampling rate it gives, a unit read in a header ("Voltage (V)", "accel [g]").

const MAX_ROWS = 24e6;

/** @typedef {{ name: string, unit: string, values: Float64Array, time: boolean }} Column */
/** @typedef {{ kind: 'table' | 'npy', columns: Column[], rows: number, timeCol: number, rate: number | null, preview: string[][], note: string }} Parsed */

// a unit in a column's name: "Voltage (V)" → V, "accel [m/s²]" → m/s², "t_ms" → ms (for a time)
function unitOf(name) {
  const m = /[([]\s*([^)\]]+?)\s*[)\]]\s*$/.exec(name);
  return m ? m[1] : '';
}
const TIME_NAME = /^(t|time|temps|times|timestamp|sec|secs|seconds?|s|ms|x)\b/i;

// a column that is a time: named so, or rising by an even step (within 1 ‰): its rate, in Hz
function timeRate(col, name) {
  const v = col.values, n = v.length;
  if (n < 3) return null;
  const steps = [];
  for (let i = 1; i < Math.min(n, 20000); i++) steps.push(v[i] - v[i - 1]);
  if (!steps.every((d) => d > 0)) return null;
  const sorted = [...steps].sort((a, b) => a - b), med = sorted[sorted.length >> 1];
  const even = sorted[0] > med * 0.999 && sorted[sorted.length - 1] < med * 1.001;
  if (!even && !TIME_NAME.test(name)) return null;
  // the whole span over the steps: the mean step, steadier than the median of rounded values
  let dt = (v[n - 1] - v[0]) / (n - 1);
  const u = (unitOf(name) || (/(^|_)ms\b/i.test(name) ? 'ms' : '')).toLowerCase();
  if (u === 'ms') dt /= 1000;
  else if (u === 'µs' || u === 'us') dt /= 1e6;
  else if (u === 'min') dt *= 60;
  return { rate: 1 / dt, even };
}

/** @returns {Parsed} */
export function parseTable(text) {
  const lines = text.split(/\r\n|\n|\r/).filter((l) => l.trim() && !/^\s*[#%]/.test(l));
  if (!lines.length) throw new Error('No numbers in this file');
  // the delimiter: the one that cuts the first lines into the same number of fields, more than one if it can
  const head = lines.slice(0, 50);
  let delim = null, best = 0;
  for (const d of ['\t', ';', ',', ' ']) {
    const counts = head.map((l) => (d === ' ' ? l.trim().split(/\s+/) : l.split(d)).length);
    if (counts.every((c) => c === counts[0]) && counts[0] > best) { best = counts[0]; delim = d; }
  }
  delim ??= ',';
  const split = (l) => (delim === ' ' ? l.trim().split(/\s+/) : l.split(delim)).map((x) => x.trim().replace(/^"(.*)"$/, '$1'));
  const decimalComma = delim !== ',' && head.some((l) => /\d,\d/.test(l));
  const num = (x) => (x === '' ? NaN : Number(decimalComma ? x.replace(',', '.') : x));
  const first = split(lines[0]);
  const header = first.some((x) => x !== '' && Number.isNaN(num(x)));
  const names = header ? first : first.map((_, i) => `Column ${i + 1}`);
  const body = header ? lines.slice(1) : lines;
  if (body.length > MAX_ROWS) throw new Error(`${body.length} rows: up to ${MAX_ROWS} are read`);
  const nc = names.length, cols = Array.from({ length: nc }, () => new Float64Array(body.length));
  let bad = 0;
  body.forEach((l, r) => {
    const f = split(l);
    for (let c = 0; c < nc; c++) {
      const v = num(f[c] ?? '');
      if (Number.isFinite(v)) cols[c][r] = v; else { cols[c][r] = r ? cols[c][r - 1] : 0; bad++; }
    }
  });
  if (bad > body.length * nc * 0.2) throw new Error('Mostly not numbers: is it a table of values?');
  const columns = names.map((name, i) => ({ name, unit: unitOf(name), values: cols[i], time: false }));
  const preview = [names, ...body.slice(0, 5).map(split)];
  const note = [`${body.length} rows, ${nc} column${nc > 1 ? 's' : ''}`, `delimiter ${({ '\t': 'tab', ';': 'semicolon', ',': 'comma', ' ': 'spaces' })[delim]}`,
    decimalComma ? 'decimal comma' : '', header ? 'a header row' : 'no header', bad ? `${bad} blank or unreadable values (the one before kept)` : ''].filter(Boolean).join(' · ');
  return withTime({ kind: 'table', columns, rows: body.length, timeCol: -1, rate: null, preview, note });
}

function withTime(p) {
  for (let i = 0; i < p.columns.length; i++) {
    const tr = timeRate(p.columns[i], p.columns[i].name);
    if (tr && (tr.even || TIME_NAME.test(p.columns[i].name)) && (i === 0 || TIME_NAME.test(p.columns[i].name))) {
      p.columns[i].time = true;
      p.timeCol = i;
      p.rate = tr.rate;
      if (!tr.even) p.note += ' · the time steps are uneven: the mean step gives the rate';
      break;
    }
  }
  return p;
}

// ---- NumPy ----

const DTYPES = { f4: Float32Array, f8: Float64Array, i1: Int8Array, u1: Uint8Array, i2: Int16Array, u2: Uint16Array, i4: Int32Array, u4: Uint32Array, i8: BigInt64Array };

/** @returns {Parsed} */
export function parseNpy(buf) {
  const b = new Uint8Array(buf);
  if (b[0] !== 0x93 || String.fromCharCode(...b.slice(1, 6)) !== 'NUMPY') throw new Error('Not a NumPy file (.npy)');
  const major = b[6], dv = new DataView(buf);
  const hlen = major === 1 ? dv.getUint16(8, true) : dv.getUint32(8, true), hstart = major === 1 ? 10 : 12;
  const header = new TextDecoder().decode(b.slice(hstart, hstart + hlen));
  const descr = /'descr'\s*:\s*'([<>|=])(\w\d)'/.exec(header), fortran = /'fortran_order'\s*:\s*True/.test(header);
  const shape = (/'shape'\s*:\s*\(([^)]*)\)/.exec(header)?.[1] ?? '').split(',').map((x) => x.trim()).filter(Boolean).map(Number);
  if (!descr || !DTYPES[descr[2]]) throw new Error(`NumPy type ${descr?.[2] ?? '?'} not read: float or integer arrays only`);
  if (descr[1] === '>') throw new Error('Big-endian arrays are not read: save it with x.astype("<f8")');
  if (shape.length < 1 || shape.length > 2) throw new Error(`An array of shape (${shape.join(', ')}): 1-D or 2-D only`);
  const T = DTYPES[descr[2]], off = hstart + hlen, count = shape.reduce((a, x) => a * x, 1);
  const raw = new T(buf.slice(off, off + count * T.BYTES_PER_ELEMENT));
  const [r, c] = shape.length === 1 ? [shape[0], 1] : shape;
  // the channels are the short dimension: (n, 2) or (2, n)
  const chanFirst = shape.length === 2 && r < c && r <= 16;
  const nch = shape.length === 1 ? 1 : chanFirst ? r : c, n = shape.length === 1 ? r : chanFirst ? c : r;
  if (nch > 16) throw new Error(`${nch} channels: up to 16 are read`);
  const at = (i, j) => Number(fortran ? raw[i + j * r] : raw[i * c + j]); // element (row i, column j)
  const columns = Array.from({ length: nch }, (_, k) => {
    const v = new Float64Array(n);
    for (let t = 0; t < n; t++) v[t] = chanFirst ? at(k, t) : shape.length === 1 ? Number(raw[t]) : at(t, k);
    return { name: nch === 1 ? 'Values' : `Channel ${k + 1}`, unit: '', values: v, time: false };
  });
  const preview = [columns.map((x) => x.name), ...Array.from({ length: Math.min(5, n) }, (_, t) => columns.map((x) => `${+x.values[t].toPrecision(6)}`))];
  return { kind: 'npy', columns, rows: n, timeCol: -1, rate: null, preview, note: `NumPy ${descr[2]} array of shape (${shape.join(', ')}): ${n} samples × ${nch} channel${nch > 1 ? 's' : ''}` };
}

export const isData = (file) => /\.(csv|tsv|txt|dat|npy)$/i.test(file.name) || /^text\/(csv|plain|tab-separated-values)/.test(file.type);

export async function parseData(file) {
  if (/\.npy$/i.test(file.name)) return parseNpy(await file.arrayBuffer());
  return parseTable(await file.text());
}

// the channels to open: the columns kept, as Float32Array, divided by `scale` (1: as they are)
export function channelsOf(p, keep, scale = 1) {
  return keep.map((i) => Float32Array.from(p.columns[i].values, (v) => v / scale));
}
export function peakOf(p, keep) {
  let m = 0;
  for (const i of keep) for (const v of p.columns[i].values) m = Math.max(m, Math.abs(v));
  return m;
}
