const { test } = require('node:test');
const assert = require('node:assert/strict');
const path = require('node:path');
const fs = require('node:fs');
const os = require('node:os');
const { check, resolveCompiler, parseError } = require('../src/compiler');

const root = path.resolve(__dirname, '../../..');
const binary = process.env.TARA_BIN || path.join(root, 'target/release', process.platform === 'win32' ? 'Tara.exe' : 'Tara');

test('Windows path, unicode columns and a verifier context line', () => {
  const file = 'C:\\Project files\\buffer.tara';
  const error = file + ': E4102 context\r\n' + file +
    ':1:11: E4102 [OwnershipError line 1, col 11] use after move\r\nshow("🎉", x)\r\n          ^';
  assert.deepEqual(parseError(error, 'show("🎉", x)', file),
    { line:0, start:11, end:12, code:'E4102', message:'use after move' });
});

test('compiler only uses explicit paths or absolute PATH entries', async () => {
  assert.equal(await resolveCompiler(process.execPath), process.execPath);
  const byName = await resolveCompiler(path.basename(process.execPath), undefined, path.dirname(process.execPath));
  assert.equal(byName, process.execPath);
  await assert.rejects(resolveCompiler('./Tara'), /absolute path/);
  await assert.rejects(resolveCompiler('Tara', undefined, '.'), /not found/);
});

test('Tara compiler checks snapshots without executing user code', { skip: !fs.existsSync(binary) && !process.env.TARA_BIN }, async () => {
  const controller = new AbortController();
  const run = source => check(binary, source, controller.signal);
  const before = new Set(fs.readdirSync(os.tmpdir()).filter(n => n.startsWith('tara-vscode-')));
  assert.equal(await run('show(1/0)'), undefined);
  const duplicate = await run('make value=0\r\nmake value=2');
  assert.equal(duplicate.code, 'E2002');
  assert.equal(duplicate.line, 1);
  assert.equal(duplicate.previous.line, 0);
  const unicode = await run('show("🎉", missing)');
  assert.equal(unicode.start, 11);
  assert.equal(unicode.end, 18);
  for (const [source, code] of [
    ['show(', 'E1001'], ['if(1){}', 'E4001'],
    ['make a=array() push(a,true)', 'E4100'],
    ['make a=array() make b=a show(a)', 'E4102'],
    ['make a=array() make b=view(a) push(a,1) show(b)', 'E4102'],
  ]) {
    const issue = await run(source);
    assert.equal(issue.code, code, source);
    assert.ok(issue.end <= source.length);
  }
  controller.abort();
  await assert.rejects(run('show(1)'), { name:'AbortError' });
  assert.deepEqual(new Set(fs.readdirSync(os.tmpdir()).filter(n => n.startsWith('tara-vscode-'))), before);
});

test('unsaved projects use the real entry directory and link dependency errors', { skip: !fs.existsSync(binary) }, async t => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'tara-project-'));
  t.after(() => fs.rmSync(dir, {recursive:true, force:true}));
  const entry = path.join(dir, 'unsaved.tara');
  const lib = path.join(dir, 'values.tara');
  const run = () => check(binary, '# example\nimport values\nshow(values.getValue())', new AbortController().signal, entry);
  fs.writeFileSync(lib, 'public func getValue():int{return 3}');
  assert.equal(await run(), undefined);
  fs.writeFileSync(lib, 'public func getValue():int{\nreturn missing\n}');
  const issue = await run();
  assert.equal(issue.code, 'E2001');
  assert.equal(issue.line, 1);
  assert.equal(issue.dependency.line, 1);
  assert.equal(issue.dependency.start, 7);
  assert.equal(fs.realpathSync(issue.dependency.file), fs.realpathSync(lib));
  assert.equal(fs.existsSync(entry), false);
});
