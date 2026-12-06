<!-- CodeEditor.svelte — a code editor (CodeMirror 6, MIT), as OASynth's: line numbers, the line of the cursor
     highlighted, colors, matching brackets, folding, search (Cmd/Ctrl+F), undo. `lang`: json (the project; a syntax
     error underlined where it is) or js (a formula; a syntax error underlined from the parse, and `error` — { line,
     message }, from running it — marked on its line). Errors show their message on hover and a mark in the gutter.
     Colors from the app's theme. Cmd/Ctrl+Enter (and +S) calls onrun. `value` is two-way: a new value from outside replaces
     the text (keeping the cursor where it can); `onchange` is called with each text typed. -->
<script>
  import { onMount } from 'svelte';
  import { EditorView, basicSetup } from 'codemirror';
  import { keymap } from '@codemirror/view';
  import { linter, lintGutter, setDiagnostics } from '@codemirror/lint';
  import { HighlightStyle, syntaxHighlighting, syntaxTree } from '@codemirror/language';
  import { tags } from '@lezer/highlight';

  let { value = $bindable(''), onrun, onchange, lang = 'json', error = null } = $props();
  let host, view;
  let outside = false; // the text replaced from outside: not a change typed

  // a formula's problems: the first syntax error of the parse, else the error of its last run (on its line)
  function jsLint(v) {
    const out = [];
    syntaxTree(v.state).cursor().iterate((n) => {
      if (out.length || !n.type.isError) return !out.length;
      const from = Math.min(n.from, v.state.doc.length);
      out.push({ from, to: Math.min(Math.max(n.to, from + 1), v.state.doc.length), severity: 'error', message: 'Syntax error here' });
      return false;
    });
    if (!out.length && error?.line && error.line <= v.state.doc.lines) {
      const l = v.state.doc.line(error.line);
      out.push({ from: l.from, to: l.to, severity: 'error', message: error.message });
    }
    return out;
  }

  const colors = HighlightStyle.define([
    { tag: tags.propertyName, color: 'var(--accent)' },
    { tag: tags.string, color: 'var(--code-string, #2f9e6a)' },
    { tag: tags.number, color: 'var(--code-number, #c2780c)' },
    { tag: [tags.bool, tags.null, tags.keyword], color: 'var(--code-keyword, #9d4edd)' },
    { tag: [tags.function(tags.variableName), tags.function(tags.definition(tags.variableName))], color: 'var(--accent)' },
    { tag: [tags.lineComment, tags.blockComment], color: 'var(--muted)', fontStyle: 'italic' },
    { tag: tags.punctuation, color: 'var(--muted)' },
  ]);

  const theme = EditorView.theme({
    '&': { height: '100%', fontSize: '12.5px', backgroundColor: 'var(--faint)', color: 'var(--text)', borderRadius: '8px' },
    '&.cm-focused': { outline: '2px solid var(--accent)', outlineOffset: '-1px' },
    '.cm-scroller': { fontFamily: 'ui-monospace, SFMono-Regular, Menlo, monospace', lineHeight: '1.55' },
    '.cm-content': { caretColor: 'var(--text)', padding: '8px 0' },
    '.cm-cursor': { borderLeftColor: 'var(--text)' },
    '.cm-gutters': { backgroundColor: 'var(--surface)', color: 'var(--muted)', border: 'none', borderRight: '1px solid var(--line)', borderRadius: '8px 0 0 8px' },
    '.cm-activeLine': { backgroundColor: 'var(--accent-soft)' },
    '.cm-activeLineGutter': { backgroundColor: 'var(--accent-soft)', color: 'var(--text)' },
    '&.cm-focused .cm-selectionBackground, .cm-selectionBackground, ::selection': { backgroundColor: 'color-mix(in srgb, var(--accent) 30%, transparent)' },
    '.cm-matchingBracket': { backgroundColor: 'color-mix(in srgb, var(--accent) 28%, transparent)', outline: 'none' },
    '.cm-foldPlaceholder': { backgroundColor: 'var(--surface)', border: '1px solid var(--line)', color: 'var(--muted)' },
    '.cm-tooltip': { backgroundColor: 'var(--surface)', border: '1px solid var(--line)', color: 'var(--text)' },
    '.cm-panels': { backgroundColor: 'var(--surface)', color: 'var(--text)' },
    '.cm-panels input, .cm-panels button': { font: 'inherit' },
  });

  onMount(() => {
    let gone = false;
    // the language loaded with the editor: the JSON editor does not carry JavaScript's parser, nor the reverse
    (lang === 'js' ? import('@codemirror/lang-javascript') : import('@codemirror/lang-json')).then((L) => {
      if (gone) return;
      mount(lang === 'js' ? [L.javascript(), linter(jsLint, { delay: 200 }), EditorView.lineWrapping] : [L.json(), linter(L.jsonParseLinter(), { delay: 250 })]);
    });
    return () => { gone = true; view?.destroy(); };
  });

  function mount(language) {
    view = new EditorView({
      parent: host,
      doc: value,
      extensions: [
        basicSetup,
        ...language,
        lintGutter(),
        syntaxHighlighting(colors),
        theme,
        keymap.of([{ key: 'Mod-Enter', run: () => { onrun?.(); return true; } }, { key: 'Mod-s', run: () => { onrun?.(); return true; }, preventDefault: true }]),
        EditorView.updateListener.of((u) => {
          if (!u.docChanged) return;
          value = u.state.doc.toString();
          if (!outside) onchange?.(value);
        }),
      ],
    });
    host.editorView = view; // for the browser tests (scripts) and the console
  }

  // a new error from running the formula: marked at once
  $effect(() => {
    void error;
    if (view && lang === 'js') view.dispatch(setDiagnostics(view.state, jsLint(view)));
  });

  // a value set from outside (the project changed): replace the text, keep the cursor inside it
  $effect(() => {
    const v = value;
    if (!view || v === view.state.doc.toString()) return;
    const head = Math.min(view.state.selection.main.head, v.length);
    outside = true;
    view.dispatch({ changes: { from: 0, to: view.state.doc.length, insert: v }, selection: { anchor: head } });
    outside = false;
  });
</script>

<div class="code" bind:this={host}></div>

<style>
  .code { height: 100%; min-height: 200px; overflow: hidden; border: 1px solid var(--line); border-radius: 8px; }
  .code :global(.cm-editor) { height: 100%; }
</style>
