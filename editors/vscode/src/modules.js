'use strict';

const { scan, types } = require('./editing');
const fs = require('node:fs/promises');
const path = require('node:path');

const identifier = /^[A-Za-z_][A-Za-z_0-9]*$/;
const kinds = new Map(Object.entries({
  func: 'Function', const: 'Constant', struct: 'Struct', class: 'Class', enum: 'Enum', trait: 'Interface',
}));

const standard = {
  JSON: 'Parse Stringify AsString AsInt AsFloat AsBool IsNull At Count FromString FromInt FromFloat FromBool NewArray Add Null',
  Dict: 'New Get Set Has Remove Keys',
  TCP: 'Listen Connect Accept Address ReadLine Write Close WriteLine',
  UDP: 'Bind Address Send Receive Close ReceiveFrom',
  HTTP: 'Response Get Post PostJSON Listen Address Close Request Accept Route Respond RespondJSON',
  SQLite: 'Open Close ExecuteWith QueryWith Execute Query',
  Math: 'Sqrt Pow Abs Floor Ceil Round Min Max Clamp Pi E',
  Strings: 'Trim Upper Lower Length ByteCount Contains StartsWith EndsWith ParseInt FromInt',
  IO: 'Write ReadLine Input',
  File: 'Exists Read Write Append',
  Collections: 'Range Sum Contains Reverse Sort',
  Testing: 'Expect Equal Fail',
  Iter: 'Range From Map Filter Take Fold Count Sum Collect',
};

function standardMembers(name) {
  if (!Object.hasOwn(standard, name)) return new Map();
  return new Map(standard[name].split(' ').map(word =>
    [word, ['Pi', 'E'].includes(word) ? 'Constant' : ['Response', 'Request'].includes(word) ? 'Struct' : 'Function']));
}

function exported(source) {
  const result = new Map();
  let depth = 0, inString = false, visibility = false, kind;
  for (const line of source.split(/\r?\n/)) {
    const scanned = scan(line, inString);
    inString = scanned.inString;
    for (const token of scanned.tokens) {
      if (token === '}') depth--;
      if (!depth) {
        if (visibility && (token === 'abstract' || token === 'native' || token.startsWith('"'))) continue;
        if (kind === 'Function' && types.has(token)) continue;
        if (kind && identifier.test(token)) result.set(token, kind);
        kind = visibility ? kinds.get(token) : undefined;
        visibility = token === 'public';
      }
      if (token === '{') depth++;
    }
  }
  return result;
}

// Read only the import header. Keep aliases independent from lexical names.
function imports(prefix) {
  const modules = new Map();
  const names = new Map();
  for (const line of prefix.split(/\r?\n/)) {
    const { tokens } = scan(line, false);
    if (!tokens.length) continue;
    if (!['from', 'import'].includes(tokens[0])) break;
    let at = 1;
    const word = () => tokens[at] && identifier.test(tokens[at]) ? tokens[at++] : undefined;
    let module = word();
    if (!module) continue;
    while (tokens[at] === '.') {
      at++;
      module += '.' + (word() || '');
    }
    function alias(value) {
      if (tokens[at] !== 'as') return value;
      at++;
      return word();
    }
    if (tokens[0] === 'import') {
      const local = alias(module);
      if (local) {
        modules.set(local, module);
        names.set(local.split('.')[0], 'Module');
      }
    } else if (tokens[at++] === 'import') {
      for (;;) {
        const name = word();
        if (!name) break;
        const local = alias(name);
        if (local) names.set(local, 'Reference');
        if (tokens[at++] !== ',') break;
      }
    }
  }
  return { modules, names };
}

async function members(file, module) {
  if (module.startsWith('std.') && Object.hasOwn(standard, module.slice(4))) {
    return standardMembers(module.slice(4));
  }
  const parts = module.split('.');
  if (parts.some(p => !identifier.test(p))) return new Map();
  try {
    const root = await fs.realpath(path.dirname(file));
    const target = await fs.realpath(path.join(root, ...parts) + '.tara');
    const relative = path.relative(root, target);
    if (relative.startsWith('..') || path.isAbsolute(relative)) return new Map();
    const stat = await fs.stat(target);
    if (!stat.isFile() || stat.size > 2 * 1024 * 1024) return new Map();
    return exported(await fs.readFile(target, 'utf8'));
  } catch (error) {
    if (error.code === 'ENOENT') return standardMembers(module);
    // Missing and incomplete imports are reported by the compiler.
    return new Map();
  }
}

module.exports = { exported, imports, members, standard };
