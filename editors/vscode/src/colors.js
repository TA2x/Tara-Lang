'use strict';

const { builtins, keywords, scan, types } = require('./editing');

const words = new Set(keywords);

function role(word, previous, beforePrevious, line, end) {
  if (word === '#') return 'Comments';
  if (word === '"') return 'Strings';
  if (previous === '<' && (['Array', 'Weak', 'Option', 'Result'].includes(beforePrevious) ||
      /^\s*[:,>]/.test(line.slice(end))) && /^[A-Za-z_]/.test(word)) return 'Types';
  if (['Option', 'Result', 'Array', 'Weak'].includes(word) && /^\s*</.test(line.slice(end))) return 'Types';
  if (types.has(word) || (['struct', 'class', 'trait', 'enum', 'throws', ':'].includes(previous) && /^[A-Za-z_]/.test(word))) return 'Types';
  if (/^(?:true|false|nil|None)$/.test(word) || /^\d/.test(word)) return 'Literals';
  if ((words.has(word) && (word !== 'native' || /^\s*"/.test(line.slice(end)))) || ['!', '&&', '||'].includes(word)) return 'Keywords';
  if (/^[?=!<>+*/%-]/.test(word)) return 'Operators';
  // Leave punctuation and bracket-pair colors to the current theme.
  if (!/^[a-zA-Z_]/.test(word)) return;
  if (previous === 'func' || (beforePrevious === 'func' && types.has(previous))) return 'Functions';
  if (word === 'show') return 'Built-ins';
  if (previous !== 'make' && previous !== 'const' && /^\s*(?:<[\w\s,:+<>]+>\s*)?\(/.test(line.slice(end))) {
    return previous !== '.' && Object.hasOwn(builtins, word) ? 'Built-ins' : 'Functions';
  }
  return 'Names';
}

function colorLine(line, inString, emit) {
  let previous, beforePrevious;
  return scan(line, inString, (word, start, end) => {
    const name = role(word, previous, beforePrevious, line, end);
    beforePrevious = previous;
    previous = word;
    if (!name) return;
    if (name === 'Strings') {
      const base = start;
      for (const match of line.slice(start, end).matchAll(/\\./g)) {
        if (!/^\\[nrt"'\\]$/.test(match[0])) continue;
        const offset = base + match.index;
        if (start < offset) emit(name, start, offset);
        emit('Escapes', offset, offset + 2);
        start = offset + 2;
      }
    }
    if (start < end) emit(name, start, end);
  }).inString;
}

// Only send visible tokens to VS Code. Cache the multiline-string state at
// each line boundary so scrolling doesn't re-tokenize the entire prefix.
function colorVisible(document, visibleRanges, states, emit) {
  for (const range of visibleRanges) {
    // A deletion can reach us before VS Code updates the viewport.
    if (range.start.line >= document.lineCount) continue;
    const last = Math.min(range.end.line, document.lineCount - 1);
    for (let i = states.length - 1; i < range.start.line; i++) {
      states.push(scan(document.lineAt(i).text, states[i]).inString);
    }
    for (let i = range.start.line; i <= last; i++) {
      states[i + 1] = colorLine(document.lineAt(i).text, states[i],
        (name, start, end) => emit(name, i, start, end));
    }
  }
}

function registerColors(context) {
  const { window, workspace, Range, ColorThemeKind, DecorationRangeBehavior } = require('vscode');
  const caches = new WeakMap();
  const decorated = new WeakSet();
  const styles = new Map();

  function paint(editor) {
    const doc = editor.document;
    if (doc.languageId !== 'tara' || !workspace.getConfiguration('tara', doc.uri).get('syntaxColors', true)) {
      if (decorated.delete(editor)) {
        for (const style of styles.values()) editor.setDecorations(style, []);
      }
      return;
    }
    if (!caches.has(doc)) caches.set(doc, [false]);
    const ranges = new Map();
    colorVisible(doc, editor.visibleRanges, caches.get(doc), (name, line, start, end) => {
      if (!ranges.has(name)) ranges.set(name, []);
      ranges.get(name).push(new Range(line, start, line, end));
    });
    for (const [name, style] of styles) editor.setDecorations(style, ranges.get(name) || []);
    decorated.add(editor);
  }

  function repaintDocument(doc) {
    for (const editor of window.visibleTextEditors) if (editor.document === doc) paint(editor);
  }
  const refresh = () => window.visibleTextEditors.forEach(paint);
  function clearStyles() {
    for (const style of styles.values()) style.dispose();
    styles.clear();
  }
  function applyPalette() {
    clearStyles();
    const kind = window.activeColorTheme.kind;
    const light = kind === ColorThemeKind.Light || kind === ColorThemeKind.HighContrastLight;
    const palette = light ? require('../themes/light.json') : require('../themes/dark.json');
    for (const { name, settings } of palette.tokenColors) {
      if (name === 'Logical operators') continue;
      styles.set(name, window.createTextEditorDecorationType({
        color: settings.foreground,
        rangeBehavior: DecorationRangeBehavior.ClosedClosed,
      }));
    }
    refresh();
  }

  context.subscriptions.push(
    { dispose: clearStyles },
    window.onDidChangeActiveColorTheme(applyPalette),
    window.onDidChangeVisibleTextEditors(refresh),
    window.onDidChangeTextEditorVisibleRanges(e => paint(e.textEditor)),
    // Switching language mode reopens the document in the same editor.
    workspace.onDidOpenTextDocument(repaintDocument),
    workspace.onDidCloseTextDocument(doc => caches.delete(doc)),
    workspace.onDidChangeConfiguration(e => { if (e.affectsConfiguration('tara.syntaxColors')) refresh(); }),
    workspace.onDidChangeTextDocument(({ document, contentChanges }) => {
      const states = caches.get(document);
      if (!states || !contentChanges.length) return;
      for (const change of contentChanges) states.length = Math.min(states.length, change.range.start.line + 1);
      repaintDocument(document);
    }),
  );
  applyPalette();
}

module.exports = { colorLine, colorVisible, registerColors };
