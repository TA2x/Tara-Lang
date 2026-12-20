const { test } = require('node:test');
const assert = require('node:assert/strict');
const { colorLine, colorVisible } = require('../src/colors');

function colors(line) {
  const tokens = [];
  colorLine(line, false, (name, start, end) => tokens.push([line.slice(start, end), name]));
  return tokens;
}

test('Tara foregrounds cover declarations, calls and literals without recoloring brackets', () => {
  assert.deepEqual(colors('func int add(x: int) { return x + 2 }'), [
    ['func', 'Keywords'], ['int', 'Types'], ['add', 'Functions'], ['x', 'Names'],
    ['int', 'Types'], ['return', 'Keywords'], ['x', 'Names'], ['+', 'Operators'], ['2', 'Literals'],
  ]);
  assert.deepEqual(colors('make a = add(len(list)) # show(42)'), [
    ['make', 'Keywords'], ['a', 'Names'], ['=', 'Operators'], ['add', 'Functions'], ['len', 'Built-ins'],
    ['list', 'Names'], ['# show(42)', 'Comments'],
  ]);
  assert.deepEqual(colors('true && !false or nil'), [
    ['true', 'Literals'], ['&&', 'Keywords'], ['!', 'Keywords'], ['false', 'Literals'],
    ['or', 'Keywords'], ['nil', 'Literals'],
  ]);
});

test('UTF-16 offsets include escaped characters and stop at the closing quote', () => {
  assert.deepEqual(colors('show("🎉\\n#\\t", 1.25)'), [
    ['show', 'Built-ins'], ['"🎉', 'Strings'], ['\\n', 'Escapes'],
    ['#', 'Strings'], ['\\t', 'Escapes'], ['"', 'Strings'], ['1.25', 'Literals'],
  ]);
  assert.deepEqual(colors('show("unfinished\\'), [['show', 'Built-ins'], ['"unfinished\\', 'Strings']]);
});

test('folds, scrolling and edits keep multiline state without recoloring hidden text', () => {
  const lines = ['show("a', 'make', '# comment', 'b")', 'show(1)'];
  const reads = [];
  const document = {
    get lineCount() { return lines.length; },
    lineAt(i) { reads.push(i); return { text: lines[i] }; },
  };
  const states = [false];
  const range = (start, end) => ({ start: { line: start }, end: { line: end } });
  function render(...ranges) {
    const result = [];
    colorVisible(document, ranges, states, (kind, line, start, end) =>
      result.push([lines[line].slice(start, end), kind]));
    return result;
  }
  assert.deepEqual(render(range(2, 2), range(4, 4)), [
    ['# comment', 'Strings'], ['show', 'Built-ins'], ['1', 'Literals'],
  ]);
  reads.length = 0;
  assert.deepEqual(render(range(3, 3)), [['b"', 'Strings']]);
  assert.deepEqual(reads, [3]);
  lines[0] = 'show(1)';
  lines.length = 3;
  states.length = 1;
  assert.deepEqual(render(range(2, 8), range(10, 11)), [['# comment', 'Comments']]);
});

test('public signatures, numeric widths and single-quoted characters get semantic colors', () => {
  assert.deepEqual(colors("public func damage(amount: int32): void { health -= amount }"), [
    ['public', 'Keywords'], ['func', 'Keywords'], ['damage', 'Functions'], ['amount', 'Names'],
    ['int32', 'Types'], ['void', 'Types'], ['health', 'Names'], ['-=', 'Operators'], ['amount', 'Names'],
  ]);
  assert.deepEqual(colors("const mark: char = '#' # note"), [
    ['const', 'Keywords'], ['mark', 'Names'], ['char', 'Types'], ['=', 'Operators'],
    ["'#'", 'Strings'], ['# note', 'Comments'],
  ]);
});

test('Array is a type in annotations and can still be used as a variable', () => {
  assert.deepEqual(colors('make Array: Array<byte> = array()').filter(([word]) => word === 'Array'),
    [['Array', 'Names'], ['Array', 'Types']]);
});

test('record names, methods and pattern arrows retain theme roles', () => {
  const roles = Object.fromEntries(colors('struct Player { state: Status func f() { match self.state { Status.Up => { self.push() } } } }'));
  assert.equal(roles.Player, 'Types');
  assert.equal(roles.push, 'Functions');
  assert.equal(roles['=>'], 'Operators');
  assert.equal(roles.match, 'Keywords');
  assert.equal(roles.self, 'Keywords');
  assert.deepEqual(colors('enum Status'), [['enum','Keywords'],['Status','Types']]);
});

test('generic declarations and calls use function and type colors', () => {
  const palette = Object.fromEntries(colors('func id<T: Number>(x: T): T {return id<int>(1)}'));
  assert.equal(palette.id,'Functions');
  assert.equal(palette.T,'Types');
  assert.equal(palette.Number,'Types');
});

test('payload syntax follows the current token palette', () => {
  const tokens = Object.fromEntries(colors('make a: Option<int> = Some(read()?) None Ok(2) Err("bad")'));
  assert.equal(tokens.Option, 'Types');
  assert.equal(tokens.None, 'Literals');
  assert.equal(tokens['?'], 'Operators');
  for (const name of ['Ok', 'Err', 'Some']) assert.equal(tokens[name], 'Built-ins');
});

test('checked errors use the existing foreground colors', () => {
  const roles = Object.fromEntries(colors('throws Problem { throw Problem.Bad } try read() as n {} catch reason {}'));
  for (const word of ['try', 'as', 'catch', 'throws', 'throw']) assert.equal(roles[word], 'Keywords');
  assert.equal(roles.reason, 'Names');
  assert.equal(colors('throws Problem')[1][1], 'Types');
});

test('native declarations still allow a function named native', () => {
  const roles = Object.fromEntries(colors('public native "math" func sqrt(n: float): float throws'));
  assert.equal(roles.native, 'Keywords');
  assert.equal(roles.sqrt, 'Functions');
  assert.equal(colors('native(3)')[0][1], 'Functions');
});
