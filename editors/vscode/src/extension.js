'use strict';

const vscode = require('vscode');
const { imports, members, standard } = require('./modules');
const { builtins, contextAt, format, keywords, types } = require('./editing');

const keywordHelp = {
  spawn: ['make job = spawn Total(scores)', 'Queue a function call. An owned array or Text moves into the task.'],
  await: ['make total = await job', 'Wait for this task and consume its handle once. Use try await for checked errors.'],
  native: ['public native "math" func sqrt(value: float): float throws', 'Declare a function supplied by a native package. Review with Tara libs, then approve once with Tara trust. Use --trust for a single run. Native code runs with your operating system permissions.'],
  throws: ['func read(): int throws', 'Returns an int on success or a String on failure. Add an error type after throws to choose another type.'],
  throw: ['throw "Invalid input"', 'Stop this function and return the error to the caller.'],
  try: ['make value = try read()', 'Use the success value and pass failures to the caller. To handle a failure here, type trycatch.'],
  catch: ['try read() as value { show(value) } catch message { show(message) }', 'Run this block only if the call fails. The error name is local to this block.'],
};

function help(signature, explanation) {
  return new vscode.MarkdownString().appendCodeblock(signature, 'tara').appendText(explanation);
}

// Query at completion time so a replacement lock or repaired cache is picked
// up without reopening the editor. Only the compiler interprets the lock.
async function packages(document, name, token) {
  if (!vscode.workspace.isTrusted || document.uri.scheme !== 'file') return new Map();
  const controller = new AbortController();
  const cancel = token.onCancellationRequested(() => controller.abort());
  try {
    const compiler = await require('./diagnostics').compilerFor(document);
    if (token.isCancellationRequested || !vscode.workspace.isTrusted) return new Map();
    return await require('./compiler').packageSymbols(compiler, document.uri.fsPath, name, controller.signal);
  } catch {
    // Diagnostics report missing or stale project metadata.
    return new Map();
  } finally {
    cancel.dispose();
  }
}

function activate(context) {
  require('./diagnostics').registerDiagnostics(context);
  require('./commands').registerCommands(context);
  require('./colors').registerColors(context);
  const kinds = vscode.CompletionItemKind;
  context.subscriptions.push(
    vscode.languages.registerCompletionItemProvider('tara', {
      async provideCompletionItems(document, position, token) {
        const prefix = document.lineAt(position.line).text.slice(0, position.character);
        if (/^\s*(?:import|from)\s+(?:std\.)?\w*$/.test(prefix)) {
          const names = Object.keys(standard);
          if (!prefix.includes('std.')) names.push(...(await packages(document, undefined, token)).keys());
          return names.map(name => new vscode.CompletionItem(name, kinds.Module));
        }
        const receiver = /\b([A-Za-z_][A-Za-z_0-9]*)\s*\.\s*\w*$/.exec(prefix)?.[1];
        const text = document.getText().slice(0, document.offsetAt(position));
        let names = contextAt(text, receiver);
        if (!names) return [];
        const header = imports(text);
        const qualifier = /([\w.]+)\s*\.\s*\w*$/.exec(prefix)?.[1];
        const selective = /^\s*from\s+([\w.]+)\s+import\s+[\w ,]*$/.exec(prefix)?.[1];
        const module = selective || header.modules.get(qualifier);
        if (module && vscode.workspace.isTrusted && document.uri.scheme === 'file') {
          names = await members(document.uri.fsPath, module);
          if (!names.size && !module.includes('.')) names = await packages(document, module, token);
        } else if (!receiver) {
          for (const [name, kind] of header.names) names.set(name, kind);
        }
        const items = [];
        for (const [label, kind] of names) {
          items.push(new vscode.CompletionItem(label, kinds[kind]));
        }
        if (receiver || selective) return items;
        if (/:\s*[A-Za-z_0-9]*$/.test(prefix)) {
          const array = new vscode.CompletionItem('Array', kinds.Class);
          array.detail = 'Packed array of a numeric type, bool or char';
          array.insertText = new vscode.SnippetString('Array<${1:uint8}>$0');
          items.push(array);
          const weak = new vscode.CompletionItem('Weak', kinds.Class);
          weak.detail = 'Non-owning reference to a class instance';
          weak.insertText = new vscode.SnippetString('Weak<${1:Player}>$0');
          items.push(weak);
          for (const name of ['Option', 'Result']) {
            const item = new vscode.CompletionItem(name, kinds.Class);
            item.detail = name === 'Option' ? 'A value or None' : 'Success or an error (String by default)';
            item.insertText = new vscode.SnippetString(name + '<${1:int}>$0');
            items.push(item);
          }
        }
        for (const word of keywords) {
          if (names.has(word)) continue;
          items.push(new vscode.CompletionItem(word, types.has(word) ? kinds.TypeParameter : kinds.Keyword));
        }
        for (const [name, [signature, explanation]] of Object.entries(builtins)) {
          if (names.has(name)) continue;
          const item = new vscode.CompletionItem(name, kinds.Function);
          item.detail = signature;
          item.documentation = explanation;
          if (!/^\s*\(/.test(document.lineAt(position.line).text.slice(position.character))) {
            item.insertText = new vscode.SnippetString(name + '($0)');
          }
          items.push(item);
        }
        return items;
      },
    }, '.'),
    vscode.languages.registerHoverProvider('tara', {
      provideHover(document, position) {
        const range = document.getWordRangeAtPosition(position);
        if (!range) return;
        const name = document.getText(range);
        const entries = Object.hasOwn(keywordHelp, name) ? keywordHelp : builtins;
        if (!Object.hasOwn(entries, name)) return;
        const names = contextAt(document.getText().slice(0, document.offsetAt(range.start)));
        if (names && !names.has(name)) return new vscode.Hover(help(...entries[name]), range);
      },
    }),
    vscode.languages.registerDocumentFormattingEditProvider('tara', {
      provideDocumentFormattingEdits(document, options) {
        const source = document.getText();
        const formatted = format(source, options.insertSpaces ? ' '.repeat(options.tabSize) : '\t');
        if (formatted === source) return [];
        const range = new vscode.Range(document.positionAt(0), document.positionAt(source.length));
        return [vscode.TextEdit.replace(range, formatted)];
      },
    }),
  );
}

module.exports = { activate };
