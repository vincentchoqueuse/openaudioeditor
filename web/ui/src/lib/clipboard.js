// clipboard.js — the system clipboard as the page uses it (as OASynth): text written (the async API, else a selected
// text area and the copy command, which more browsers allow on a click) and read (the async API; null when refused
// or empty).
export async function writeText(text) {
  try { await navigator.clipboard.writeText(text); return true; } catch { /* refused: the older way */ }
  const ta = Object.assign(document.createElement('textarea'), { value: text });
  ta.style.cssText = 'position:fixed;left:-9999px;top:0';
  document.body.appendChild(ta);
  ta.select();
  let ok = false;
  try { ok = document.execCommand('copy'); } catch { ok = false; }
  ta.remove();
  return ok;
}
export async function readText() {
  try { return (await navigator.clipboard.readText()) || null; } catch { return null; }
}
