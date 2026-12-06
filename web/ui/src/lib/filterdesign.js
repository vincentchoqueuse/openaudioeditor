// filterdesign.js — what the Filter effect's panel draws and exports from a design (the engine's w_filter_design:
// second-order sections or taps, zeros and poles, the template): its responses at any frequency (magnitude,
// unwrapped phase, group delay), its impulse response, and its coefficients as a C header, JSON or CSV. The magnitude
// is the one heard (zero-phase: an IIR's squared); the phase and the delay are the design's, one pass.

// H(e^{jω}) of the sections, or of the taps (ω in rad / sample): [re, im]
function sosAt(sos, w) {
  let re = 1, im = 0;
  const c1 = Math.cos(w), s1 = -Math.sin(w), c2 = Math.cos(2 * w), s2 = -Math.sin(2 * w);
  for (const [b0, b1, b2, a0, a1, a2] of sos) {
    const br = b0 + b1 * c1 + b2 * c2, bi = b1 * s1 + b2 * s2;
    const ar = a0 + a1 * c1 + a2 * c2, ai = a1 * s1 + a2 * s2;
    const d = ar * ar + ai * ai, hr = (br * ar + bi * ai) / d, hi = (bi * ar - br * ai) / d;
    [re, im] = [re * hr - im * hi, re * hi + im * hr];
  }
  return [re, im];
}

function tapsAt(h, w) {
  let re = 0, im = 0;
  for (let n = 0; n < h.length; n++) {
    re += h[n] * Math.cos(w * n);
    im -= h[n] * Math.sin(w * n);
  }
  return [re, im];
}

const at = (d, w) => (d.kind === 'fir' ? tapsAt(d.taps, w) : sosAt(d.sos, w));

// the responses at these frequencies (Hz): gain in dB, phase in radians (unwrapped), group delay in samples
export function responses(d, freqs) {
  const out = { db: [], phase: [], delay: [] };
  const zp = d.zeroPhase, iir = d.kind === 'iir';
  let prev = 0, turn = 0;
  for (const f of freqs) {
    const w = (2 * Math.PI * f) / d.rate;
    const [re, im] = at(d, w);
    const mag = Math.hypot(re, im);
    out.db.push(20 * Math.log10(Math.max(zp && iir ? mag * mag : mag, 1e-12)));
    // group delay: −dφ/dω by a central difference on the phase
    const dw = 1e-5;
    const [r1, i1] = at(d, w - dw), [r2, i2] = at(d, w + dw);
    const dphi = Math.atan2(i2 * r1 - r2 * i1, r2 * r1 + i2 * i1);
    out.delay.push(-dphi / (2 * dw));
    const ph = Math.atan2(im, re);
    if (out.phase.length) {
      while (ph + turn - prev > Math.PI) turn -= 2 * Math.PI;
      while (ph + turn - prev < -Math.PI) turn += 2 * Math.PI;
    }
    prev = ph + turn;
    out.phase.push(prev);
  }
  return out;
}

// the first n samples of the impulse response (causal, as designed)
export function impulse(d, n) {
  if (d.kind === 'fir') return Float64Array.from({ length: n }, (_, i) => d.taps[i] ?? 0);
  const x = new Float64Array(n);
  x[0] = 1;
  for (const [b0, b1, b2, a0, a1, a2] of d.sos) {
    let z0 = 0, z1 = 0;
    for (let i = 0; i < n; i++) {
      const v = x[i], y = (b0 / a0) * v + z0;
      z0 = (b1 / a0) * v - (a1 / a0) * y + z1;
      z1 = (b2 / a0) * v - (a2 / a0) * y;
      x[i] = y;
    }
  }
  return x;
}

// how long the impulse response takes to fall under −60 dB of its peak (at least 32 samples, at most 1 / 4 s)
export function impulseLength(d) {
  if (d.kind === 'fir') return d.taps.length;
  const max = Math.min(Math.round(d.rate / 4), 1 << 15), h = impulse(d, max);
  const peak = h.reduce((m, v) => Math.max(m, Math.abs(v)), 0);
  let last = 0;
  for (let i = 0; i < max; i++) if (Math.abs(h[i]) > peak * 1e-3) last = i;
  return Math.max(32, last + 1);
}

// ---- exports ----

const KINDS = ['low-pass', 'high-pass', 'band-pass', 'band-stop'];
const num = (v) => (Number.isInteger(v) ? v.toFixed(1) : String(v)); // shortest round-trip form
const ident = (s) => s.toLowerCase().replace(/[^a-z0-9]+/g, '_').replace(/^_|_$/g, '') || 'filter';

// one line saying what the filter is: "Elliptic low-pass, order 6, 48000 Hz, zero-phase"
export function title(d, values, methods) {
  const method = methods[values.method] ?? 'Filter';
  const band = KINDS[values.response] ?? '';
  const order = d.kind === 'fir' ? `${d.taps.length} taps` : `order ${d.order}`;
  return `${method} ${band}, ${order}, ${d.rate} Hz${d.zeroPhase ? ', zero-phase' : ''}`;
}

// the template and settings, as comment lines
function about(d, values) {
  const edges = values.response >= 2 ? `${values.f1} – ${values.f2} Hz` : `${values.f1} Hz`;
  return [
    `edges ${edges}, transition ${values.width} Hz, ripple ${values.ripple} dB, attenuation ${values.atten} dB`,
    ...d.pass.map(([a, b]) => `passband ${a.toFixed(1)} – ${b.toFixed(1)} Hz`),
    ...d.stop.map(([a, b]) => `stopband ${a.toFixed(1)} – ${b.toFixed(1)} Hz`),
  ];
}

// a C header: the coefficients in double and float, and a direct-form II transposed reference implementation
export function cHeader(d, values, methods, name = 'filter') {
  const id = ident(name), ID = id.toUpperCase();
  const lines = [
    `/* ${id}.h — ${title(d, values, methods)}.`,
    ...about(d, values).map((l) => ` * ${l}`),
    ' * Designed with OpenAudioEditor. */',
    `#ifndef ${ID}_H`,
    `#define ${ID}_H`,
    '',
    `#define ${ID}_SAMPLE_RATE ${d.rate}`,
  ];
  if (d.kind === 'iir') {
    const rows = (t) => d.sos.map((s) => `    {${s.map((v) => (t === 'f' ? `${num(v)}f` : num(v))).join(', ')}}`).join(',\n');
    lines.push(
      `#define ${ID}_SECTIONS ${d.sos.length}`,
      '',
      '/* second-order sections, one per row: b0, b1, b2, a0, a1, a2 (a0 = 1); cascade them in order */',
      `static const double ${id}_sos[${ID}_SECTIONS][6] = {\n${rows('d')}\n};`,
      `static const float ${id}_sos_f[${ID}_SECTIONS][6] = {\n${rows('f')}\n};`,
      '',
      '/* the state of each section (zero it before the first sample) */',
      `typedef struct { float z[${ID}_SECTIONS][2]; } ${id}_state;`,
      '',
      '/* one sample through every section, transposed direct form II */',
      `static inline float ${id}_process(${id}_state *st, float x) {`,
      `    for (int i = 0; i < ${ID}_SECTIONS; i++) {`,
      `        const float *c = ${id}_sos_f[i];`,
      '        float y = c[0] * x + st->z[i][0];',
      '        st->z[i][0] = c[1] * x - c[4] * y + st->z[i][1];',
      '        st->z[i][1] = c[2] * x - c[5] * y;',
      '        x = y;',
      '    }',
      '    return x;',
      '}',
    );
  } else {
    const list = (t) => d.taps.map((v) => (t === 'f' ? `${num(v)}f` : num(v))).join(',\n    ');
    lines.push(
      `#define ${ID}_TAPS ${d.taps.length}`,
      `#define ${ID}_DELAY ${(d.taps.length - 1) / 2} /* samples: linear phase */`,
      '',
      `static const double ${id}_taps[${ID}_TAPS] = {\n    ${list('d')}\n};`,
      `static const float ${id}_taps_f[${ID}_TAPS] = {\n    ${list('f')}\n};`,
      '',
      '/* a circular delay line (zero it before the first sample) */',
      `typedef struct { float x[${ID}_TAPS]; int pos; } ${id}_state;`,
      '',
      `static inline float ${id}_process(${id}_state *st, float x) {`,
      `    st->x[st->pos] = x;`,
      '    float y = 0.0f;',
      `    int k = st->pos;`,
      `    for (int i = 0; i < ${ID}_TAPS; i++) {`,
      `        y += ${id}_taps_f[i] * st->x[k];`,
      `        k = k == 0 ? ${ID}_TAPS - 1 : k - 1;`,
      '    }',
      `    st->pos = st->pos + 1 == ${ID}_TAPS ? 0 : st->pos + 1;`,
      '    return y;',
      '}',
    );
  }
  if (d.zeroPhase) lines.push('', '/* OpenAudioEditor ran it zero-phase (forward then backward); this header runs it causally. */');
  lines.push('', `#endif /* ${ID}_H */`, '');
  return lines.join('\n');
}

// JSON: the settings, the template and the coefficients, zeros and poles
export function json(d, values, methods) {
  const doc = {
    title: title(d, values, methods),
    sampleRate: d.rate,
    settings: values,
    kind: d.kind,
    order: d.order,
    zeroPhase: d.zeroPhase,
    passbands: d.pass,
    stopbands: d.stop,
    ...(d.kind === 'iir' ? { sos: d.sos } : { taps: d.taps }),
    zeros: d.zeros,
    poles: d.poles,
    gain: d.gain,
  };
  return JSON.stringify(doc, null, 2) + '\n';
}

// CSV: one section per row (IIR) or one tap per row (FIR)
export function csv(d) {
  if (d.kind === 'iir') return ['b0,b1,b2,a0,a1,a2', ...d.sos.map((s) => s.map(num).join(','))].join('\n') + '\n';
  return ['n,h', ...d.taps.map((v, i) => `${i},${num(v)}`)].join('\n') + '\n';
}
