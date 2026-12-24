// Executed by the VS Code extension host in an isolated test workspace.
const assert = require('node:assert/strict');
const fs = require('node:fs/promises');
const path = require('node:path');
const vscode = require('vscode');

const sleep = ms => new Promise(resolve => setTimeout(resolve, ms));

async function waitFor(predicate, label) {
  for (let i = 0; i < 150; i++) {
    if (predicate()) return;
    await sleep(100);
  }
  throw new Error('Timed out waiting for ' + label);
}

async function run() {
  const { commands, languages, workspace, window, tasks } = vscode;
  const folder = workspace.workspaceFolders[0].uri.fsPath;
  assert.equal(folder, process.env.TARA_TEST_FOLDER);
  const file = path.join(folder, 'score & report.tara');
  const output = file.slice(0,-5) + '.tbc';
  const original = 'make scores=array(1,2)\nshow(scores)\n';
  await fs.writeFile(file, original);
  const doc = await workspace.openTextDocument(file);
  const editor = await window.showTextDocument(doc);
  assert.equal(doc.languageId, 'tara');
  const extension = vscode.extensions.getExtension('TA2x.tara-language');
  assert.ok(extension);
  await extension.activate();
  const diagnostics = () => languages.getDiagnostics(doc.uri).filter(d => d.source === 'Tara');
  const position = new vscode.Position(1, 7);
  const items = await commands.executeCommand('vscode.executeCompletionItemProvider', doc.uri, position);
  assert.ok(items.items.some(i => i.label === 'scores'));
  for (const label of ['spawn', 'await', 'yield', 'sleep', 'view_mut', 'int32', 'float32', 'char', 'Text', 'public', 'const', 'struct', 'match', 'enum', 'class', 'init', 'private', 'weak', 'alive', 'upgrade', 'trait', 'abstract', 'override', 'virtual', 'super']) {
    assert.ok(items.items.some(i => i.label === label), label);
  }
  const hovers = await commands.executeCommand('vscode.executeHoverProvider', doc.uri, new vscode.Position(0,14));
  assert.ok(hovers.length);
  const edits = await commands.executeCommand('vscode.executeFormatDocumentProvider', doc.uri,
    { tabSize: 4, insertSpaces: true });
  assert.ok(await editor.edit(changes => {
    for (const e of edits) changes.replace(e.range, e.newText);
  }));
  assert.ok(doc.getText().includes('make scores = array(1, 2)'));
  const replace = source => editor.edit(edit => edit.replace(
    new vscode.Range(doc.positionAt(0), doc.positionAt(doc.getText().length)), source));
  await replace('func work():int{sleep(1) return 3}\nmake job=spawn work()\nshow(await job)\nshow(await job)');
  await waitFor(() => diagnostics().some(d => d.code === 'E4102' && d.range.start.line === 3), 'task consumed twice');
  const taskHelp = await commands.executeCommand('vscode.executeHoverProvider', doc.uri, new vscode.Position(1, 11));
  assert.ok(taskHelp.length);
  await replace('make a=array(1)\nmake b=a\nshow(a)');
  await waitFor(() => diagnostics().some(d => d.code === 'E4102' && d.range.start.line === 2), 'live ownership check');
  assert.equal(diagnostics()[0].range.start.line, 2);
  assert.equal(await fs.readFile(file, 'utf8'), original);
  await replace('show("🎉", missing)');
  await waitFor(() => diagnostics().some(d => d.code === 'E2001'), 'unicode check');
  assert.equal(diagnostics()[0].range.start.character, 11);
  await replace('make health: uint8 = 300');
  await waitFor(() => diagnostics().some(d => d.code === 'E4006'), 'checked width');
  await replace('make pixels: ');
  const arrayItems = await commands.executeCommand('vscode.executeCompletionItemProvider', doc.uri,
    doc.positionAt(doc.getText().length));
  assert.ok(arrayItems.items.some(i => i.label === 'Array'));
  await replace('make pixels: Array<uint8> = array(1)\npush(pixels, false)');
  await waitFor(() => diagnostics().some(d => d.code === 'E4100'), 'packed array element check');
  await replace('enum Status { Active, Out }\nmatch Status.Active { Status.Active => {} }');
  await waitFor(() => diagnostics().some(d => d.code === 'E4204'), 'missing enum case');
  const player = 'struct Player { health:int32 public func damage(amount:int32):void { health-=amount } }\n' +
    'make p = Player(100)\np.';
  await replace(player);
  const members = await commands.executeCommand('vscode.executeCompletionItemProvider', doc.uri,
    doc.positionAt(doc.getText().length));
  for (const label of ['health', 'damage']) assert.ok(members.items.some(i => i.label === label), label);
  await replace('class A { n:int init(){} }');
  await waitFor(() => diagnostics().some(d => d.code === 'E4302'), 'uninitialized class field');
  const meter = 'class Meter { private n:int init(n:int){self.n=n} public func read():int{return n} }\nmake m=Meter(7)\n';
  await replace(meter + 'show(m.n)');
  await waitFor(() => diagnostics().some(d => d.code === 'E4301'), 'private member');
  await replace(meter + 'm.');
  const visible = await commands.executeCommand('vscode.executeCompletionItemProvider', doc.uri,
    doc.positionAt(doc.getText().length));
  assert.ok(visible.items.some(i => i.label === 'read'));
  assert.ok(!visible.items.some(i => i.label === 'n' && i.kind === vscode.CompletionItemKind.Field));
  const shape = 'trait Named {func name():String}\nabstract class Shape {abstract func area():int}\n';
  await replace(shape + 'class Square:Shape{}');
  await waitFor(() => diagnostics().some(d => d.code === 'E4402'), 'missing abstract method');
  const square = 'class Square:Shape, Named {override func area():int{return 9} public func name():String{return "square"}}\n';
  await replace('func twice<T:Number>(x:T):T{return x+x}\nshow(twice(true))');
  await waitFor(() => diagnostics().some(d => d.code === 'E4502'), 'generic constraint check');
  await replace(shape + 'func label<T:Named>(item:T):String {return item.');
  const bounded = await commands.executeCommand('vscode.executeCompletionItemProvider', doc.uri,
    doc.positionAt(doc.getText().length));
  assert.ok(bounded.items.some(i => i.label === 'name' && i.kind === vscode.CompletionItemKind.Method));
  await replace('make x=Some(1)?');
  await waitFor(() => diagnostics().some(d => d.code === 'E4602'), 'invalid propagation');
  await replace('import Strings as s\nshow(s.');
  const services = await commands.executeCommand('vscode.executeCompletionItemProvider', doc.uri,
    doc.positionAt(doc.getText().length));
  assert.ok(services.items.some(i => i.label === 'Upper' && i.kind === vscode.CompletionItemKind.Function));
  await replace('import IO\nIO.');
  const io = await commands.executeCommand('vscode.executeCompletionItemProvider', doc.uri,
    doc.positionAt(doc.getText().length));
  for (const name of ['Input', 'ReadLine', 'Write']) assert.ok(io.items.some(i => i.label === name));
  const exec = require('node:util').promisify(require('node:child_process').execFile);
  const library = path.join(folder, 'libs', 'points');
  await fs.mkdir(library, { recursive: true });
  await fs.writeFile(path.join(library, 'lib.tara'), 'public const total=7\nfunc secret(){}');
  await exec(process.env.TARA_BIN, ['install', './libs/points'], { cwd: folder });
  for (const file of ['tara.toml', 'tara.lock']) {
    await assert.rejects(fs.access(path.join(folder, file)), { code: 'ENOENT' });
  }
  const complete = async source => {
    await replace(source);
    const result = await commands.executeCommand('vscode.executeCompletionItemProvider', doc.uri,
      doc.positionAt(doc.getText().length));
    return result.items.map(item => item.label);
  };
  assert.ok((await complete('import ')).includes('points'));
  assert.ok((await complete("import HTTP\nHTTP.")).includes("PostJSON"));
  assert.ok((await complete("import SQLite as db\ndb.")).includes("QueryWith"));
  assert.ok((await complete("import Iter as it\nit.")).includes("Take"));
  const installed = await complete('import points as p\np.');
  assert.ok(installed.includes('total') && !installed.includes('secret'));
  await exec(process.env.TARA_BIN, ['uninstall', 'points'], { cwd: folder });
  assert.ok(!(await complete('import ')).includes('points'));
  const moduleFile = path.join(folder, 'players.tara');
  await fs.writeFile(moduleFile, 'func hidden(){} public func bonus(n:int):int{return n+1} public native "scores" func score(n:int):int');
  await replace('import players as team\nshow(team.');
  const exports = await commands.executeCommand('vscode.executeCompletionItemProvider', doc.uri,
    doc.positionAt(doc.getText().length));
  assert.ok(exports.items.some(i => i.label === 'bonus'));
  assert.ok(!exports.items.some(i => i.label === 'hidden'));
  assert.ok(exports.items.some(i => i.label === 'score'));
  await replace('native "scores" func score(n):int');
  await waitFor(() => diagnostics().some(d => d.code === 'E4800'), 'native signature check');
  const nativeHelp = await commands.executeCommand('vscode.executeHoverProvider', doc.uri, new vscode.Position(0, 2));
  assert.ok(nativeHelp.some(h => h.contents.some(c => c.value.includes('--trust'))));
  await replace('import players as team\nteam.hidden()');
  await waitFor(() => diagnostics().some(d => d.code === 'E4703'), 'private module declaration');
  await replace('func read():int throws { throw 1 }');
  await waitFor(() => diagnostics().some(d => d.code === 'E4001' && d.message.includes('error value')), 'checked error type');
  const readable = 'func read():int throws {return 2}\ntry read() as answer {show(answer)} catch reason {show(reason)}\n';
  await replace(readable);
  const errorHelp = await commands.executeCommand('vscode.executeHoverProvider', doc.uri, new vscode.Position(0, 18));
  assert.ok(errorHelp.length);
  const typed = 'from players import bonus\nshow(bonus(1))\n' + readable + 'func plus(n:Result<int>):Result<int>{return Ok(n?+1)}\nmatch plus(Ok(1)){Ok(v)=>{show(v)} Err(_)=>{}}\n' + shape + square + 'func twice<T:Number>(x:T):T{return x+x}\nshow(twice<int32>(9))\n' + 'make item:Shape=Square()\nshow(item.area())\n' + meter + 'make w: Weak<Meter> = weak(m)\nshow(alive(w), m.read())\n' + player + 'damage(25)\nenum Status { Active, Out }\n' +
    'match Status.Active { Status.Active => { show(p.health) } Status.Out => {} }\n' +
    'public func showHealth(value: int32): void { show(value) }\n' +
    'make health: int32 = 100\nhealth -= 25\nshowHealth(health)\nmake bytes: Array<byte> = array(0, 255)\nshow(bytes)\n';
  await replace(typed);
  await commands.executeCommand('tara.check');
  assert.deepEqual(diagnostics(), []);
  console.log('Tara language, completions, hover, formatting, and diagnostics passed');
  const exits = new Map();
  const listener = tasks.onDidEndTaskProcess(event => {
    const { type, command } = event.execution.task.definition;
    if (type === 'tara') exits.set(command, event.exitCode);
  });
  try {
    for (const action of ['build','run','runTvm','inspect','runRestricted','profile','ir','libs','test','native']) {
      if (action === 'native') await replace('show(6 * 7)\n');
      await commands.executeCommand('tara.' + action);
      await waitFor(() => exits.has(action), action);
      assert.equal(exits.get(action), 0);
      console.log('Tara task passed', action);
    }
    await replace('import File\ntry File.Write("restricted.txt","unexpected") catch err { show(err) }\n');
    exits.delete('runRestricted');
    await commands.executeCommand('tara.runRestricted');
    await waitFor(() => exits.has('runRestricted'), 'restricted output');
    assert.equal(exits.get('runRestricted'), 1);
    await assert.rejects(fs.access(path.join(folder, 'restricted.txt')), { code: 'ENOENT' });
  } finally {
    listener.dispose();
  }
  const executable = file.slice(0,-5) + (process.platform === 'win32' ? '.exe' : '');
  await fs.access(executable);
  await replace(typed);
  await doc.save();
  assert.equal(await fs.readFile(file, 'utf8'), typed);
  assert.equal((await fs.readFile(output)).subarray(0, 4).toString(), 'TBC\0');
}

module.exports = { run };
