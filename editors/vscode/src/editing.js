'use strict';

// Keep offsets in JavaScript's UTF-16 units, like VS Code. Incomplete input
// is normal while editing. The compiler remains responsible for validation.
const builtins = {
  show: ['show(values...)', 'Print values side by side and finish the line.'],
  array: ['array(values...) → Array<T>', 'Use an annotation such as Array<uint8> or infer the element type from the first value. Empty arrays default to Array<int64>.'],
  text: ['text(value: String) → Text', 'Copy an immutable string into growable UTF-8 storage.'],
  move: ['move(owner)', 'Transfer the buffer. Reassign the source before reading it again.'],
  clone: ['clone(collection)', 'Copy the owner or the selected range into independent storage.'],
  view: ['view(owner, start, end)', 'Borrow a shared range. The end is excluded. Omit both bounds for the whole buffer. Text bounds count UTF-8 bytes.'],
  view_mut: ['view_mut(array, start, end) → MutSlice', 'Borrow an array exclusively until the last use of the slice. Omit both bounds for the whole array.'],
  len: ['len(collection) → int', 'Count array elements or UTF-8 bytes in an owner or view.'],
  get: ['get(array: Array<T>, index: int) → T', 'Read one element at a zero-based array or slice index.'],
  set: ['set(array: Array<T>, index: int, value: T) → nil', 'Replace one element in an array or mutable slice.'],
  push: ['push(owner, value) → nil', 'Append a matching element to an array or an immutable string to owned text.'],
};
const types = new Set('int int8 int16 int32 int64 int128 uint8 uint16 uint32 uint64 uint128 byte float float32 float64 bool char String Text void'.split(' '));
const keywords = [...'make const public func if else for while return and or true false nil'.split(' '), ...types];
const identifier = /^[A-Za-z_][A-Za-z_0-9]*$/;
const token = /[a-zA-Z_][a-zA-Z_0-9]*|\d+(?:\.\d+)?|&&|\|\||[-+*/%]=|[=!<>]=?|\S/y;

function scan(line, inString, visit) {
  const tokens = [];
  let i = 0;
  while (i < line.length) {
    const start = i;
    if (inString || line[i] === '"') {
      if (!inString) i++;
      inString = true;
      while (i < line.length) {
        const c = line[i++];
        if (c === '\\' && i < line.length) i++;
        if (c === '"') { inString = false; break; }
      }
      visit?.('"', start, i);
      tokens.push(line[start] === '"' ? line.slice(start, i) : '"');
    } else if (line[i] === "'") {
      // A character literal cannot continue on the next line.
      i++;
      let closed = false;
      while (i < line.length) {
        const c = line[i++];
        if (c === '\\' && i < line.length) i++;
        if (c === "'") { closed = true; break; }
      }
      visit?.('"', start, i);
      tokens.push(line.slice(start, i));
      if (!closed) return { tokens, inString, inChar: true, comment: '' };
    } else if (line[i] === '#') {
      visit?.('#', start, line.length);
      return { tokens, inString, comment: line.slice(i) };
    } else if (/\s/.test(line[i])) {
      i++;
    } else {
      token.lastIndex = i;
      tokens.push(token.exec(line)[0]);
      i = token.lastIndex;
      visit?.(tokens.at(-1), start, i);
    }
  }
  return { tokens, inString, comment: '' };
}

// Follow declarations up to the cursor. A for header and its body share
// the lifetime of the counter. A function introduces its own parameters.
function contextAt(prefix) {
  const scopes = [new Map()];
  let inString = false;
  let inChar;
  let comment = '';
  let last;
  let header;
  let depth = 0;
  for (const line of prefix.split(/\r?\n/)) {
    const result = scan(line, inString);
    ({ inString, inChar, comment } = result);
    for (const t of result.tokens) {
      const scope = scopes.at(-1);
      if (t === 'func' || t === 'for') {
        header = { kind: t, names: new Map(), depth };
      } else if (t === '{') {
        scopes.push(header?.names ?? new Map());
        header = undefined;
      } else if (t === '}') {
        if (scopes.length > 1) scopes.pop();
        header = undefined;
      } else if (t === '(') {
        depth++;
      } else if (t === ')') {
        depth = Math.max(0, depth - 1);
      } else if (identifier.test(t) && !types.has(t)) {
        if (last === 'make' || last === 'const') {
          (header?.names ?? scope).set(t, last === 'const' ? 'Constant' : 'Variable');
        } else if (header?.kind === 'func') {
          if (depth === header.depth && (last === 'func' || types.has(last))) {
            scope.set(t, 'Function');
          } else if (depth === header.depth + 1 && (last === '(' || last === ',')) {
            header.names.set(t, 'Variable');
          }
        }
      }
      last = t;
    }
  }
  if (comment || inString || inChar) return undefined;
  const names = new Map();
  for (const scope of scopes) for (const [name, kind] of scope) names.set(name, kind);
  if (header) for (const entry of header.names) names.set(...entry);
  return names;
}

const binary = /^(?:[-+*/%=!<>]=|[=<>+*/%]|&&|\|\|)$/;
function spaced(tokens) {
  let result = '';
  let previous;
  let unary = false;
  for (let i = 0; i < tokens.length; i++) {
    let t = tokens[i];
    // Only compact angle brackets in annotations. The scanner reads
    // the final two characters of Array<byte>= as a single operator.
    if (previous === ':' && t === 'Array' && tokens[i + 1] === '<' &&
        types.has(tokens[i + 2]) && ['>', '>='].includes(tokens[i + 3])) {
      t = 'Array<' + tokens[i + 2] + '>';
      i += 3;
      if (tokens[i] === '>=') t += ' =';
    }
    const prefixMinus = t === '-' && (!previous || binary.test(previous) ||
      ['(', ',', ';', 'return', '!', '-', 'and', 'or'].includes(previous));
    const tight = !previous || ['(', '!'].includes(previous) || unary ||
      [')', ',', ';', ':'].includes(t) || (previous === '{' && t === '}') ||
      (t === '(' && identifier.test(previous) && !['if', 'while', 'for', 'return', 'and', 'or'].includes(previous));
    if (!tight) result += ' ';
    result += t;
    unary = prefixMinus;
    previous = t;
  }
  return result;
}

function format(source, indent) {
  let level = 0;
  let inString = false;
  return source.split(/(\r?\n)/).map((line, index) => {
    if (index % 2) return line;
    const startsInside = inString;
    const parsed = scan(line, inString);
    const { tokens, comment } = parsed;
    inString = parsed.inString;
    const closing = tokens[0] === '}' || tokens[0] === ')';
    const padding = Math.max(0, level - Number(closing));
    for (const t of tokens) {
      if (t === '{' || t === '(') level++;
      if (t === '}' || t === ')') level = Math.max(0, level - 1);
    }
    // Whitespace on continuation lines belongs to the string literal.
    if (startsInside || inString) return line;
    if (!tokens.length && !comment) return '';
    return indent.repeat(padding) + spaced(tokens) + (tokens.length && comment ? '  ' : '') + comment;
  }).join('');
}

module.exports = { builtins, contextAt, format, keywords, scan, types };
