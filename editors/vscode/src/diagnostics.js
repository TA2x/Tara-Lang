'use strict';

const vscode = require('vscode');
const { resolveCompiler, check } = require('./compiler');

const { workspace, window, languages } = vscode;
const settings = doc => workspace.getConfiguration('tara', doc.uri);
const compilerFor = doc => resolveCompiler(
  settings(doc).get('compilerPath', 'Tara'),
  workspace.getWorkspaceFolder(doc.uri)?.uri.fsPath,
);

function range({ line, start, end }) {
  return new vscode.Range(line, start, line, end);
}

function diagnostic(doc, issue) {
  const item = new vscode.Diagnostic(range(issue), issue.message, vscode.DiagnosticSeverity.Error);
  item.source = 'Tara';
  item.code = issue.code;
  if (issue.previous) {
    item.relatedInformation = [new vscode.DiagnosticRelatedInformation(
      new vscode.Location(doc.uri, range(issue.previous)), 'Previous declaration',
    )];
  }
  if (issue.dependency) {
    item.relatedInformation = [new vscode.DiagnosticRelatedInformation(
      new vscode.Location(vscode.Uri.file(issue.dependency.file), range(issue.dependency)), 'Error in imported module',
    )];
  }
  return item;
}

function registerDiagnostics(context) {
  const collection = languages.createDiagnosticCollection('tara');
  const jobs = new Map();
  let latestWarning;

  function cancel(doc) {
    const job = jobs.get(doc);
    if (!job) return;
    clearTimeout(job.timer);
    job.controller.abort();
    jobs.delete(doc);
  }

  function forget(doc) {
    cancel(doc);
    collection.delete(doc.uri);
  }

  function schedule(doc, event) {
    if (doc.languageId !== 'tara' || !['file', 'untitled'].includes(doc.uri.scheme)) return;
    if (!workspace.isTrusted) return;
    cancel(doc);
    const manual = event === 'manual';
    const mode = settings(doc).get('checkOn', 'change');
    if (!manual && (mode === 'off' || (mode === 'save' && event === 'change'))) {
      collection.delete(doc.uri);
      return;
    }

    const version = doc.version;
    const controller = new AbortController();
    const job = { controller };
    jobs.set(doc, job);
    const current = () => jobs.get(doc) === job && !doc.isClosed && doc.version === version;
    async function run() {
      try {
        const compiler = await compilerFor(doc);
        if (!current()) return;
        const issue = await check(compiler, doc.getText(), controller.signal,
          doc.uri.scheme === 'file' ? doc.uri.fsPath : undefined);
        if (!current()) return;
        latestWarning = undefined;
        collection.set(doc.uri, issue ? [diagnostic(doc, issue)] : []);
        if (manual) {
          if (issue) await vscode.commands.executeCommand('workbench.actions.view.problems');
          else window.setStatusBarMessage('Tara check passed', 3500);
        }
      } catch (error) {
        if (!current()) return;
        collection.delete(doc.uri);
        if (manual || latestWarning !== error.message) {
          latestWarning = error.message;
          void window.showWarningMessage('Tara check failed. ' + error.message, 'Select Compiler', 'Settings')
            .then(choice => {
              if (choice === 'Select Compiler') return vscode.commands.executeCommand('tara.selectCompiler');
              if (choice === 'Settings') return vscode.commands.executeCommand('workbench.action.openSettings', 'tara.compilerPath');
            });
        }
      } finally {
        if (jobs.get(doc) === job) jobs.delete(doc);
      }
    }
    if (event === 'change') job.timer = setTimeout(run, 350);
    else return run();
  }

  const refresh = () => {
    latestWarning = undefined;
    for (const doc of workspace.textDocuments) schedule(doc, 'open');
  };
  const packages = workspace.createFileSystemWatcher('**/tara.{toml,lock}');
  context.subscriptions.push(
    packages, packages.onDidCreate(refresh), packages.onDidChange(refresh), packages.onDidDelete(refresh),
    collection,
    workspace.onDidOpenTextDocument(doc => schedule(doc, 'open')),
    workspace.onDidChangeTextDocument(e => {
      if (e.contentChanges.length) schedule(e.document, 'change');
    }),
    workspace.onDidSaveTextDocument(doc => {
      schedule(doc, 'save');
      if (doc.languageId !== 'tara') return;
      for (const other of workspace.textDocuments) {
        if (other !== doc && other.languageId === 'tara' && /^\s*(?:import|from)\s/m.test(other.getText())) {
          schedule(other, 'save');
        }
      }
    }),
    workspace.onDidCloseTextDocument(forget),
    workspace.onDidGrantWorkspaceTrust(refresh),
    workspace.onDidChangeConfiguration(e => { if (e.affectsConfiguration('tara')) refresh(); }),
    vscode.commands.registerCommand('tara.check', () => {
      const doc = window.activeTextEditor?.document;
      if (doc && workspace.isTrusted) return schedule(doc, 'manual');
    }),
    { dispose() { for (const doc of jobs.keys()) cancel(doc); } },
  );
  refresh();
}

module.exports = { registerDiagnostics, compilerFor };
