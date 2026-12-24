'use strict';

// Keep offsets in JavaScript's UTF-16 units, like VS Code. Incomplete input
// is normal while editing. The compiler remains responsible for validation.
const containers = new Set(['Array', 'Weak', 'Option', 'Result']);
const builtins = {
  yield: ['yield()', 'Give the next ready task a turn.'],
  sleep: ['sleep(milliseconds: int)', 'Pause only the current task for 0 to 60000 milliseconds.'],
  Some: ['Some(value) → Option<T>', 'Wrap a value that is present. Use None for a missing value.'],
  Ok: ['Ok(value) → Result<T, E>', 'Return a successful result. Use Ok() for Result<void>.'],
  Err: ['Err(error) → Result<T, E>', 'Report a failure. Result<T> uses String errors.'],
  weak: ['weak(object) → Weak<T>', 'Observe an object without extending its lifetime.'],
  alive: ['alive(reference) → bool', 'Check whether the target of a weak reference still exists.'],
  upgrade: ['upgrade(reference) → T', 'Get a strong reference. Check alive first to avoid an expired reference error.'],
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
const types = new Set('int int8 int16 int32 int64 int128 uint8 uint16 uint32 uint64 uint128 byte float float32 float64 bool char String Json Text void'.split(' '));
const keywords = [...'import from as make const public native private abstract virtual override trait super func class init struct enum match self if else for in while return throws throw try catch spawn await and or true false nil None'.split(' '), ...types];
const identifier = /^[A-Za-z_][A-Za-z_0-9]*$/;
const token = /[a-zA-Z_][a-zA-Z_0-9]*|\d+(?:\.\d+)?|&&|\|\||=>|[-+*/%]=|[=!<>]=?|\S/y;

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
function contextAt(prefix, receiver) {
  // A declaration owns its member table. Local variables point to that
  // table only for explicit types, constructors and simple copies.
  const declarations = new Map();
  const bindings = new WeakMap();
  const enums = new Map();
  const publicMembers = new WeakMap();
  const traits = new WeakSet();
  function bind(scope, name, fields) {
    if (!bindings.has(scope)) bindings.set(scope, new Map());
    bindings.get(scope).set(name, fields);
  }
  function lookup(name) {
    const scope = scopes.findLast(s => s.has(name));
    return bindings.get(scope)?.get(name);
  }
  let beforeLast;
  const groups = [];
  let arrowParams = [];
  let pattern;
  let typeDepth = 0;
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
      if (t === '(') groups.push([]);
      else if (t === ')') arrowParams = groups.pop() ?? [];
      else if (t === '=>' && last !== ')') arrowParams = identifier.test(last) ? [last] : [];
      else if (groups.length && (last === '(' || last === ',') && identifier.test(t)) groups.at(-1).push(t);
      const visible = publicMembers.get(scope);
      if (t === '<' && containers.has(last)) typeDepth++;
      if ((t === '>' || t === '>=') && typeDepth) typeDepth--;
      if (t === ')') pattern = beforeLast === '(' && identifier.test(last) && last !== '_' ? last : undefined;
      if (t === 'func' || t === 'for' || (visible && t === 'init' && !header)) {
        const exported = traits.has(scope) || ['public', 'virtual', 'override', 'abstract'].includes(last);
        const native = t === 'func' && beforeLast === 'native' && last.startsWith('"');
        header = { kind: t, names: new Map(), depth, public: exported, native };
      } else if (header?.kind === 'func' && depth === header.depth && t === '<' && scope.has(last)) {
        header.generics = true;
      } else if (header?.generics && t === '>') {
        header.generics = false;
      } else if (header?.generics && identifier.test(t)) {
        if (last === '<' || last === ',') {
          header.names.set(t, 'TypeParameter');
          header.members = new Map();
          bind(header.names, t, header.members);
        } else if (last === ':' || last === '+') {
          const bound = declarations.get(t);
          for (const name of publicMembers.get(bound) ?? []) {
            header.members?.set(name, bound.get(name));
          }
        }
      } else if (t === '{') {
        const inner = header?.names ?? new Map();
        if (['struct', 'class', 'trait'].includes(header?.kind)) {
          inner.set('self', 'Variable');
          bind(inner, 'self', inner);
        }
        if (last === '=>') {
          for (const name of arrowParams) if (name !== '_' && !['true', 'false', 'None'].includes(name)) inner.set(name, 'Variable');
          if (pattern) inner.set(pattern, 'Variable');
        }
        if (['as', 'catch'].includes(beforeLast) && identifier.test(last) && last !== '_') {
          inner.set(last, 'Variable');
        }
        scopes.push(inner);
        header = undefined;
      } else if (t === '}') {
        if (scopes.length > 1) scopes.pop();
        header = undefined;
      } else if (t === '(') {
        depth++;
      } else if (t === ')') {
        depth = Math.max(0, depth - 1);
        if (header?.native && header.depth === depth) header = undefined;
      } else if (t === ':' && !header && scopes.length === 2 && scope.has('self')) {
        scope.set(last, 'Field');
        if (beforeLast === 'public') visible?.add(last);
      } else if (identifier.test(t) && !types.has(t)) {
        if (['class', 'trait', 'struct', 'enum'].includes(last)) {
          const kind = { class: 'Class', trait: 'Interface', struct: 'Struct', enum: 'Enum' }[last];
          scope.set(t, kind);
          header = { kind: last, names: new Map(), depth };
          (kind === 'Enum' ? enums : declarations).set(t, header.names);
          if (kind === 'Class' || kind === 'Interface') publicMembers.set(header.names, new Set());
          if (kind === 'Interface') traits.add(header.names);
        } else if (header?.kind === 'class' && (last === ':' || last === ',')) {
          // Only public members cross the inheritance boundary.
          const parent = declarations.get(t);
          for (const name of publicMembers.get(parent) ?? []) {
            header.names.set(name, parent.get(name));
            publicMembers.get(header.names).add(name);
          }
        } else if (scopes.length === 2 && depth === 0 && scope === enums.get(receiver)) {
          scope.set(t, 'EnumMember');
        } else if (last === ':' || last === '=') {
          const target = header?.names.has(beforeLast) ? header.names : scope;
          if (target.has(beforeLast)) {
            const fields = declarations.get(t) ?? bindings.get(target)?.get(t) ?? lookup(t);
            if (fields) bind(target, beforeLast, fields);
          }
        } else if (last === 'for' && header?.kind === 'for') {
          header.names.set(t, 'Variable');
        } else if (last === 'make' || last === 'const') {
          (header?.names ?? scope).set(t, last === 'const' ? 'Constant' : 'Variable');
        } else if (header?.kind === 'func' || header?.kind === 'init') {
          if (depth === header.depth && (last === 'func' || types.has(last))) {
            if (header.public) visible?.add(t);
            scope.set(t, scope.has('self') && scopes.length === 2 ? 'Method' : 'Function');
          } else if (!typeDepth && depth === header.depth + 1 && (last === '(' || last === ',')) {
            header.names.set(t, 'Variable');
          }
        }
      }
      if (t !== ')' && t !== '=>') pattern = undefined;
      beforeLast = last;
      last = t;
    }
  }
  if (comment || inString || inChar) return undefined;
  if (receiver) {
    if (enums.has(receiver)) return enums.get(receiver);
    const fields = lookup(receiver);
    const members = new Map(fields);
    const visible = publicMembers.get(fields);
    if (visible && !scopes.includes(fields)) {
      for (const name of members.keys()) if (!visible.has(name)) members.delete(name);
    }
    members.delete('self');
    return members;
  }
  const names = new Map();
  for (const scope of scopes) for (const [name, kind] of scope) names.set(name, kind);
  if (header) for (const entry of header.names) names.set(...entry);
  if (header?.generics && last === ':') {
    for (const name of ['Number', 'Integer']) if (!names.has(name)) names.set(name, 'TypeParameter');
  }
  return names;
}

const binary = /^(?:[-+*/%=!<>]=|[=<>+*/%]|&&|\|\|)$/;
// Compact only type lists followed by a parameter or argument list.
// Keep comparisons such as x < y and x < int32(4) spaced normally.
function callAngles(tokens) {
  const angles = new Set();
  for (let i = 1; i < tokens.length; i++) {
    if (tokens[i] !== '<' || !identifier.test(tokens[i - 1])) continue;
    let depth = 1;
    for (let j = i + 1; j < tokens.length; j++) {
      const t = tokens[j];
      if (t === '<' && containers.has(tokens[j - 1]) && depth < 4) depth++;
      else if (t === '>') {
        if (--depth) continue;
        if (tokens[j + 1] === '(') {
          for (let k = i; k <= j; k++) if (['<', '>'].includes(tokens[k])) angles.add(k);
        }
        i = j;
        break;
      } else if (!identifier.test(t) && ![':', '+', ',', '.'].includes(t)) break;
    }
  }
  return angles;
}

function spaced(tokens) {
  const angles = callAngles(tokens);
  let result = '';
  let previous;
  let unary = false;
  for (let i = 0; i < tokens.length; i++) {
    let t = tokens[i];
    // Only compact angle brackets in annotations. The scanner reads
    // the final two characters of Array<byte>= as a single operator.
    if (previous === ':' && containers.has(t) && tokens[i + 1] === '<') {
      let depth = 0;
      for (let j = i + 1; j < tokens.length; j++) {
        const part = tokens[j];
        if (part === '<') depth++;
        else if (part === '>' || part === '>=') {
          if (--depth) continue;
          t = tokens.slice(i, j).join('').replaceAll(',', ', ') + '>';
          if (part === '>=') t += ' =';
          i = j;
          break;
        } else if (part !== ',' && !identifier.test(part)) break;
      }
    }
    const prefixMinus = t === '-' && (!previous || binary.test(previous) ||
      ['(', '{', '}', ',', ';', 'match', 'return', 'throw', '!', '-', 'and', 'or'].includes(previous));
    const tight = angles.has(i) || angles.has(i - 1) || !previous || ['(', '!', '.'].includes(previous) || t === '.' || unary ||
      [')', ',', ';', ':', '?'].includes(t) || (previous === '{' && t === '}') ||
      (t === '(' && identifier.test(previous) && !['if', 'match', 'while', 'for', 'in', 'return', 'and', 'or'].includes(previous));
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
