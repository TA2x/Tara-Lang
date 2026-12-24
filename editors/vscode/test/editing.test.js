const { test } = require('node:test');
const assert = require('node:assert/strict');
const { contextAt, format } = require('../src/editing');

test('completion follows function, loop and branch scopes', () => {
  const source = 'make n=3\nfunc int sum(a, b: int) {\nfor(make i=0;i<n;i=i+1){\nmake x=1\n';
  assert.deepEqual([...contextAt(source).keys()], ['n','sum','a','b','i','x']);
  assert.deepEqual([...contextAt(source+'}').keys()], ['n','sum','a','b']);
  assert.deepEqual([...contextAt(source+'}}').keys()], ['n','sum']);
  assert.equal(contextAt('func len(x){return x} le').get('len'), 'Function');
  assert.deepEqual([...contextAt('make x=1 if(true){make y=1}else{').keys()], ['x']);
});

test('quotes, comments, and multiline contents never introduce completions', () => {
  assert.equal(contextAt('make x=1 # make bad'), undefined);
  assert.equal(contextAt('show("a\\"\\n\nmake bad'), undefined);
  assert.deepEqual([...contextAt('make x = "hello\nmake bad\n}" # make bad\n').keys()], ['x']);
});

test('formatting preserves comments, newlines and strings and is idempotent', () => {
  const before = 'func int f(x:int){\r\nif(x!=0){\r\nreturn -x*2 # }\r\n}\r\nreturn 0\r\n}\r\n';
  const after = 'func int f(x: int) {\r\n  if (x != 0) {\r\n    return -x * 2  # }\r\n  }\r\n  return 0\r\n}\r\n';
  assert.equal(format(before, '  '), after);
  assert.equal(format(after, '  '), after);
  assert.equal(format('if(true){\nshow(" a  # {} ")\n}', '\t'), 'if (true) {\n\tshow(" a  # {} ")\n}');
  const multiline = 'show("a\n    #   { \n}\n  end")\nshow(3)';
  assert.equal(format(multiline,'  '), multiline);
  assert.equal(format('make a=-1- -2\nfor(;;){}','  '), 'make a = -1 - -2\nfor (;;) {}');
});

test('typed signatures, constants and compound assignments survive formatting', () => {
  const prefix = "const max:int32=100\nmake health=max\npublic func damage(amount:int32):void{\n";
  assert.deepEqual([...contextAt(prefix)], [
    ['max', 'Constant'], ['health', 'Variable'], ['damage', 'Function'], ['amount', 'Variable'],
  ]);
  const body = "health-=amount\nhealth+=-1\nshow('#','\\'', '🦀')\n}";
  const expected = "const max: int32 = 100\nmake health = max\npublic func damage(amount: int32): void {\n" +
    "  health -= amount\n  health += -1\n  show('#', '\\'', '🦀')\n}";
  assert.equal(format(prefix + body, '  '), expected);
  assert.equal(format(expected, '  '), expected);
  assert.equal(contextAt("show('"), undefined);
  assert.ok(contextAt("show('a\nmake x=1").has('x'));
});

test('formatting keeps compact array types without changing comparisons or strings', () => {
  const before = 'func f(a:Array < int8 >):Array<int8>{\nmake n:Array<byte>=array(1)\nreturn a\n}';
  const after = 'func f(a: Array<int8>): Array<int8> {\n  make n: Array<byte> = array(1)\n  return a\n}';
  assert.equal(format(before, '  '), after);
  assert.equal(format(after, '  '), after);
  assert.equal(format('show(Array<x,y>=z,"Array< byte >")','  '), 'show(Array < x, y >= z, "Array< byte >")');
});

test('member completion respects receivers and nested scopes', () => {
  const code = 'enum S{A,B} struct P {x:int func reset(){self.x=0}} make p=P(1) ';
  assert.equal(contextAt(code).get('P'), 'Struct');
  assert.equal(contextAt(code).get('S'), 'Enum');
  assert.deepEqual([...contextAt(code + 'S.', 'S')], [['A','EnumMember'], ['B','EnumMember']]);
  for (const init of ['make v=p', 'make v:P=f()', 'func f(v:P) {']) {
    assert.deepEqual([...contextAt(code + init + ' v.', 'v')], [['x','Field'], ['reset','Method']]);
  }
  assert.equal(contextAt(code + 'if(true){ make p=0 p.', 'p').size, 0);
  assert.equal(contextAt(code + ' # p.', 'p'), undefined);
  assert.equal(contextAt('struct P { x:int func f(){self.', 'self').get('x'), 'Field');
});

test('member and match formatting is idempotent', () => {
  const source = 'match(p . state()){\nS.A=>{self . x+=1}\n_=>{}\n}';
  const expected = 'match (p.state()) {\n  S.A => { self.x += 1 }\n  _ => {}\n}';
  assert.equal(format(source, '  '), expected);
  assert.equal(format(expected, '  '), expected);
});

test('class completion respects privacy, init parameters and weak types', () => {
  const start = 'class Meter { private n:int public unit:String init(n:int){';
  assert.equal(contextAt(start).get('n'), 'Variable');
  assert.equal(contextAt(start+'self.', 'self').get('n'), 'Field');
  const body = start + 'self.n=n unit="s"} func tick(){n+=1} public func get(){';
  assert.equal(contextAt(body+'self.', 'self').get('tick'), 'Method');
  const code = body + 'return n}} make m=Meter(0) ';
  assert.equal(contextAt(code).get('Meter'), 'Class');
  assert.deepEqual([...contextAt(code+'m.', 'm')], [['unit','Field'],['get','Method']]);
  assert.equal(format('make w:Weak < Meter >=weak(m)', '  '), 'make w: Weak<Meter> = weak(m)');
});

test('derived classes suggest public base methods and trait defaults', () => {
  const code = 'trait Named {func name():String func hello():void{}} ' +
    'abstract class Player { private n:int init(){n=0} abstract func run():void virtual func points():int{return n}} ' +
    'class Captain:Player, Named {override func run(){';
  const inside = contextAt(code + 'self.', 'self');
  assert.equal(inside.get('hello'), 'Method');
  assert.equal(inside.get('points'), 'Method');
  assert.ok(!inside.has('n'));
  const done = code + '} public func name():String{return "A"}} make c=Captain() ';
  assert.equal(contextAt(done).get('Named'), 'Interface');
  const members = contextAt(done+'c.', 'c');
  for (const m of ['name', 'run', 'hello', 'points']) assert.equal(members.get(m), 'Method');
  assert.ok(!members.has('n'));
  assert.equal(format('class A:B,C{\ninit(){super(1)}\n}', '  '), 'class A: B, C {\n  init() { super(1) }\n}');
});

test('generic parameters and public constraint members stay inside their function', () => {
  const defs = 'trait Named{func name():String} class Base{func hide(){} public func showName(){}} ';
  const prefix = defs + 'func f<T:Base+Named,U>(x:T,y:U){';
  assert.equal(contextAt(prefix).get('T'), 'TypeParameter');
  assert.equal(contextAt(prefix).get('U'), 'TypeParameter');
  assert.deepEqual([...contextAt(prefix+'x.', 'x').keys()], ['showName','name']);
  assert.ok(!contextAt(prefix+'}').has('T'));
  assert.ok(contextAt('func twice<T:').has('Number'));
});

test('format type constraints, nested arguments and comparisons', () => {
  const source = 'func f<T:A+B,U>(x:Array<T>,y:U):U{\nreturn pick<Array<T>, U>(x,y)\n}';
  const output = 'func f<T: A + B, U>(x: Array<T>, y: U): U {\n  return pick<Array<T>, U>(x, y)\n}';
  assert.equal(format(source,'  '),output);
  assert.equal(format(output,'  '),output);
  assert.equal(format('show(a<b,a<int32(3),f<int>(1))','  '), 'show(a < b, a < int32(3), f<int>(1))');
});

test('payloads are local to one arm and propagation stays attached', () => {
  const start = 'enum Event { Add(int), End } match Event.Add(2) { Event.Add(n) => {';
  assert.equal(contextAt(start).get('n'), 'Variable');
  assert.equal(contextAt(start + '} Event.End => {').has('n'), false);
  assert.equal(contextAt('match item { Some(_) => {').has('_'), false);
  assert.equal(contextAt('match item { Err(reason) => {').get('reason'), 'Variable');
  const source = 'make a:Result < Array<byte>, Failure >=load()\nmake b:Option<int>=Some(read() ?+1)';
  const output = 'make a: Result<Array<byte>, Failure> = load()\nmake b: Option<int> = Some(read()? + 1)';
  assert.equal(format(source,'  '), output);
  assert.equal(format(output,'  '), output);
});

test('module aliases and public API completion stay separate from class members', () => {
  const { imports, exported } = require('../src/modules');
  const header = imports('# intro\nimport utils.ops as ops\nfrom model import Player as Hero, State\nmake x=1');
  assert.equal(header.modules.get('ops'), 'utils.ops');
  assert.deepEqual([...header.names.keys()], ['ops', 'Hero', 'State']);
  const api = exported('public class Player { public func read(){} }\n# public func comment\nfunc hidden(){} public const max=3\npublic func twice<T>(x:T):T{return x}');
  assert.deepEqual([...api], [['Player','Class'],['max','Constant'],['twice','Function']]);
  assert.equal(format('from a.b import One as First,Two\nshow(ops.id<mod.One>(x))','  '),
    'from a.b import One as First, Two\nshow(ops.id<mod.One>(x))');
});

test('try and catch bind independent names and format like ordinary blocks', () => {
  const prefix = 'try read() as value {';
  const failure = prefix + ' show(value) } catch reason {';
  assert.equal(contextAt(prefix).get('value'), 'Variable');
  assert.equal(contextAt(failure).get('reason'), 'Variable');
  assert.ok(!contextAt(failure).has('value'));
  assert.ok(!contextAt(failure + '}').has('reason'));
  assert.ok(!contextAt('try save() catch {').has('catch'));
  const before = 'func read():int throws{\nthrow -1\n}\ntry read() as n{\nshow(n)\n}catch problem{\nshow(problem)\n}';
  const after = 'func read(): int throws {\n  throw -1\n}\ntry read() as n {\n  show(n)\n} catch problem {\n  show(problem)\n}';
  assert.equal(format(before, '  '), after);
  assert.equal(format(after, '  '), after);
});

test('native exports are functions and parameters stay local', () => {
  const { exported } = require('../src/modules');
  const source = 'public native "math" func sqrt(value:float):float throws\nnative "math" func hidden():void\n';
  assert.deepEqual([...exported(source)], [['sqrt', 'Function']]);
  const names = contextAt(source + 'make answer=1\n');
  assert.equal(names.get('sqrt'), 'Function');
  assert.equal(names.get('answer'), 'Variable');
  assert.ok(!names.has('value'));
  assert.equal(format(source, '  '), source.replaceAll(':', ': '));
});

test('standard completions respect aliases and local files', async () => {
  const { members, standard } = require('../src/modules');
  const path = require('node:path');
  const file = path.resolve(__dirname, '../../../examples/native/demo.tara');
  assert.equal(Object.keys(standard).length, 13);
  assert.equal((await members(file, 'NativeMath')).get('Sqrt'), 'Function');
  assert.equal((await members(file, 'std.Math')).get('Pi'), 'Constant');
  assert.equal((await members(file, 'Strings')).get('Length'), 'Function');
  assert.equal((await members(file, 'Collections')).get('Sum'), 'Function');
  assert.equal((await members(file, 'Iter')).get('Take'), 'Function');
  for (const module of ['JSON', 'Dict', 'TCP', 'UDP', 'HTTP', 'SQLite']) {
    const source = require('node:fs').readFileSync(path.resolve(__dirname, '../../../stdlib', module + '.tara'), 'utf8');
    const exports = require('../src/modules').exported(source);
    assert.deepEqual(await members(file, 'std.' + module), exports);
  }
});

test('for-in and arrow parameters stay in their blocks', () => {
  const source = 'for item in Iter.Range(0, 10) {\nmake add = (x, y) => {';
  assert.equal(contextAt(source).get('item'), 'Variable');
  assert.equal(contextAt(source).get('x'), 'Variable');
  assert.equal(contextAt(source + '}').has('y'), false);
  assert.equal(contextAt(source + '}}').has('item'), false);
  assert.equal(format('make double=x=>x*2','  '), 'make double = x => x * 2');
});

test('standard completions match PascalCase public declarations', async () => {
  const { members, standard, exported } = require('../src/modules');
  const { readFile } = require('node:fs/promises');
  const path = require('node:path');
  for (const [name, words] of Object.entries(standard)) {
    for (const word of [name, ...words.split(' ')]) assert.match(word, /^[A-Z][A-Za-z]*$/);
    if (name === 'Collections') continue; // Compiler built-ins.
    const file = path.resolve(__dirname, '../../../stdlib', name + '.tara');
    const declarations = exported(await readFile(file, 'utf8'));
    assert.deepEqual(await members(file, 'std.' + name), declarations);
  }
});
