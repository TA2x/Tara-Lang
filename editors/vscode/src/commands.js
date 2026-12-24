'use strict';

const path = require('node:path');
const vscode = require('vscode');
const { compilerFor } = require('./diagnostics');

const actions = {
  test: ['Run Test File', ['test']],
  libs: ['Review Native Libraries', ['libs']],
  trust: ['Trust Reviewed Libraries for File', ['trust']],
  untrust: ['Revoke Library Trust for File', ['untrust']],
  run: ['Run File', []],
  build: ['Build Bytecode', ['build']],
  runTvm: ['Run File on TVM', ['run']],
  inspect: ['Inspect Program', ['inspect']],
  runRestricted: ['Run with Restricted Access', ['run'], ['--allow', 'none']],
  profile: ['Profile File', ['profile']],
  native: ['Build Native Executable', ['native']],
  ir: ['Show Intermediate Representation', ['ir']],
};

async function runTask(command, label, args, flags = []) {
  const doc = vscode.window.activeTextEditor?.document;
  if (!vscode.workspace.isTrusted || doc?.languageId !== 'tara') return;
  if (doc.uri.scheme !== 'file' || !doc.uri.fsPath.endsWith('.tara')) {
    return vscode.window.showInformationMessage('Save this document as a .tara file first.');
  }
  try {
    const compiler = await compilerFor(doc);
    if (doc.isDirty && !await doc.save()) return;
    if (doc.isClosed || doc.isDirty || !vscode.workspace.isTrusted) return;
    const file = doc.uri.fsPath;
    if (command === 'trust') {
      const yes = 'Trust Reviewed Libraries';
      const result = await vscode.window.showWarningMessage(
        'Load native code for ' + file + '?',
        { modal: true, detail: 'These libraries run with your operating system permissions. Review the library paths, hashes and code first using Tara: Review Native Libraries. Approval lasts until the builds change or you revoke it.' },
        yes);
      if (result !== yes || doc.isDirty || doc.isClosed || !vscode.workspace.isTrusted) return;
    }
    const scope = vscode.workspace.getWorkspaceFolder(doc.uri) || vscode.TaskScope.Workspace;
    // Separate arguments keep spaces and shell punctuation in filenames intact.
    const task = new vscode.Task(
      { type: 'tara', command, file }, scope, label, 'Tara',
      new vscode.ProcessExecution(compiler, [...args, file, ...flags], { cwd: path.dirname(file) }),
    );
    task.presentationOptions = {
      reveal: vscode.TaskRevealKind.Always,
      panel: vscode.TaskPanelKind.Dedicated,
      clear: true,
    };
    if (command === 'test') task.group = vscode.TaskGroup.Test;
    if (command === 'build' || command === 'native') task.group = vscode.TaskGroup.Build;
    return await vscode.tasks.executeTask(task);
  } catch (error) {
    void vscode.window.showErrorMessage('Tara could not start. ' + error.message);
  }
}

async function selectCompiler() {
  if (!vscode.workspace.isTrusted) return;
  const files = await vscode.window.showOpenDialog({
    title: 'Select the Tara compiler for this editor',
    openLabel: 'Use Tara compiler',
    canSelectMany: false,
    canSelectFolders: false,
    canSelectFiles: true,
    filters: process.platform === 'win32' ? { 'Tara executable': ['exe'] } : undefined,
  });
  if (!files?.length) return;
  const resource = vscode.window.activeTextEditor?.document.uri;
  const config = vscode.workspace.getConfiguration('tara', resource);
  const current = config.inspect('compilerPath');
  const target = vscode.ConfigurationTarget;
  // Keep existing workspace overrides local. Otherwise use the user profile.
  const scope = current.workspaceFolderValue !== undefined ? target.WorkspaceFolder :
    current.workspaceValue !== undefined ? target.Workspace : target.Global;
  await config.update('compilerPath', files[0].fsPath, scope);
}

function registerCommands(context) {
  context.subscriptions.push(vscode.commands.registerCommand('tara.selectCompiler', selectCompiler));
  for (const [command, [label, args, flags]] of Object.entries(actions)) {
    context.subscriptions.push(vscode.commands.registerCommand('tara.' + command,
      () => runTask(command, label, args, flags)));
  }
  context.subscriptions.push(vscode.tasks.onDidEndTaskProcess(event => {
    const def = event.execution.task.definition;
    if (def.type === 'tara' && def.command === 'build' && event.exitCode === 0) {
      vscode.window.setStatusBarMessage('Tara built ' + def.file.slice(0, -5) + '.tbc', 5000);
    }
  }));
}

module.exports = { registerCommands };
