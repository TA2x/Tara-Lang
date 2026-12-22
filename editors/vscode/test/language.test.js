const { test } = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const tm = require('vscode-textmate');
const onig = require('vscode-oniguruma');

test('TextMate recognizes Tara types, functions, comments, and multiline strings', async () => {
  const wasm = fs.readFileSync(require.resolve('vscode-oniguruma/release/onig.wasm'));
  await onig.loadWASM(wasm);
  const registry = new tm.Registry({
    onigLib: Promise.resolve(onig),
    loadGrammar: async () => require('../syntaxes/tara.tmLanguage.json'),
  });
  const grammar = await registry.loadGrammar('source.tara');
  let state = tm.INITIAL;
  function lex(line) {
    const result = grammar.tokenizeLine(line, state);
    state = result.ruleStack;
    return result.tokens.map(t => [line.slice(t.startIndex, t.endIndex), t.scopes.at(-1)]);
  }
  const tasks = Object.fromEntries(lex('make j = spawn work(5) yield() sleep(2) show(await j)'));
  for (const word of ['spawn', 'await']) assert.equal(tasks[word], 'keyword.control.tara');
  for (const word of ['sleep', 'yield']) assert.equal(tasks[word], 'support.function.builtin.tara');
  const native = Object.fromEntries(lex('public native "math" func sqrt(n: float): float throws'));
  assert.equal(native.native, 'storage.type.tara');
  assert.equal(native.sqrt, 'entity.name.function.tara');
  const errors = Object.fromEntries(lex('throws throw try catch'));
  for (const word of ['throws', 'throw', 'try', 'catch']) assert.equal(errors[word], 'keyword.control.tara');
  const variants = Object.fromEntries(lex('make r:Result<int> = Ok(Some(1)?) Err("error") None'));
  assert.equal(variants.Result, 'support.type.primitive.tara');
  assert.equal(variants.None, 'constant.language.tara');
  for (const c of ['Some', 'Ok', 'Err']) assert.equal(variants[c], 'support.function.builtin.tara');
  assert.equal(variants['?'], 'keyword.operator.tara');
  const names = Object.fromEntries(lex('func int square(n: int) { # note'));
  assert.equal(names.square, 'entity.name.function.tara');
  assert.equal(names.n, 'variable.parameter.tara');
  assert.equal(names.int, 'support.type.primitive.tara');
  const params = Object.fromEntries(lex('func add(first, # left'));
  assert.equal(params.first, 'variable.parameter.tara');
  assert.equal(params['# left'], 'comment.line.number-sign.tara');
  assert.equal(Object.fromEntries(lex('second: int) {')).second, 'variable.parameter.tara');
  const refs = Object.fromEntries(lex('return add(first, second) != 0 and true'));
  assert.equal(refs.first, 'variable.other.readwrite.tara');
  assert.equal(refs.add, 'entity.name.function.call.tara');
  assert.equal(refs.and, 'keyword.operator.logical.tara');
  assert.equal(refs['!='], 'keyword.operator.tara');
  assert.equal(refs.true, 'constant.language.tara');
  assert.equal(names['# note'], 'comment.line.number-sign.tara');
  const tokens = Object.fromEntries(lex('make v = view_mut(a, 0, 2)'));
  assert.equal(tokens.view_mut, 'support.function.builtin.tara');
  assert.equal(tokens.v, 'variable.other.definition.tara');
  assert.equal(tokens['2'], 'constant.numeric.tara');
  assert.equal(Object.fromEntries(lex('show("a\\"#b'))['\\"'], 'constant.character.escape.tara');
  assert.equal(lex('make # still text")')[0][1], 'string.quoted.double.tara');
  for (const name of ['when', 'otherwise', 'during']) {
    assert.equal(lex(name)[0][1], 'variable.other.readwrite.tara');
  }
  const typed = Object.fromEntries(lex('public func damage(amount: int32): void { health -= 1 }'));
  assert.equal(typed.public, 'storage.type.tara');
  assert.equal(typed.damage, 'entity.name.function.tara');
  assert.equal(typed.amount, 'variable.parameter.tara');
  assert.equal(typed['-='], 'keyword.operator.tara');
  for (const type of require('../src/editing').types) {
    assert.equal(lex(type)[0][1], 'support.type.primitive.tara', type);
  }
  const literal = Object.fromEntries(lex("const mark: char = '#' # note"));
  assert.equal(literal.mark, 'variable.other.definition.tara');
  assert.equal(literal['#'], 'string.quoted.single.tara');
  assert.equal(literal['# note'], 'comment.line.number-sign.tara');
  const packed = Object.fromEntries(lex('func f(a: Array<uint8>): Array<char> {'));
  for (const word of ['Array', 'uint8', 'char']) {
    assert.equal(packed[word], 'support.type.primitive.tara');
  }
  const record = Object.fromEntries(lex('struct Player {'));
  assert.equal(record.Player, 'entity.name.type.tara');
  const arm = Object.fromEntries(lex('match status { Status.Active => { self.damage(1) } }'));
  assert.equal(arm.match, 'keyword.control.tara');
  assert.equal(arm['=>'], 'keyword.operator.tara');
  assert.equal(arm.self, 'variable.language.tara');
  assert.equal(arm.damage, 'entity.name.function.call.tara');
  const instance = Object.fromEntries(lex('class Meter { private n: int init() { n=0 } }'));
  assert.equal(instance.Meter, 'entity.name.type.tara');
  assert.equal(instance.private, 'storage.type.tara');
  const observer = Object.fromEntries(lex('make w: Weak<Meter> = weak(m)'));
  assert.equal(observer.Weak, 'support.type.primitive.tara');
  assert.equal(observer.weak, 'support.function.builtin.tara');
  const trait = Object.fromEntries(lex('trait Named { func name(): String }'));
  assert.equal(trait.Named, 'entity.name.type.tara');
  for (const word of ['trait','virtual','abstract','override','super']) {
    assert.equal(lex(word)[0][1], 'storage.type.tara');
  }
  const generic = Object.fromEntries(lex('func twice<T: Number>(x: T): T {'));
  assert.equal(generic.twice, 'entity.name.function.tara');
  assert.equal(generic.Number, 'entity.name.type.tara');
  assert.equal(generic.x, 'variable.parameter.tara');
  assert.equal(Object.fromEntries(lex('show(twice<int32>(1))')).twice, 'entity.name.function.call.tara');
  registry.dispose();
});

test('indentation ignores braces inside comments and strings', () => {
  const config = require('../language-configuration.json');
  const increase = new RegExp(config.indentationRules.increaseIndentPattern);
  assert.ok(increase.test('if (text == "a") { # ok'));
  assert.ok(!increase.test('show("a{") # {'));
  assert.ok(!increase.test('make x = "{'));
  assert.ok(new RegExp(config.indentationRules.decreaseIndentPattern).test('   } else {'));
});
