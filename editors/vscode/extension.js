'use strict';
// Kl for VS Code: the language client (`klc lsp`), the target picker, the
// build/run commands and tasks, and debugging through lldb-dap.
// Plain CommonJS on the vscode API and Node's built-ins; no build step.

const vscode = require('vscode');
const util = require('./src/util');
const { KlLanguageClient } = require('./src/language');
const { KlTaskProvider, KlTestLenses, runAction } = require('./src/tasks');
const { KlDebug } = require('./src/debug');

let client = null;

// What each target is, seen from the machine the extension runs on.
function targetInfo(target) {
  switch (target) {
    case util.AUTO: return `${util.hostName()} (${util.hostTarget()}); Build: the board's Linux`;
    case 'x86_64-linux': return util.onMac() ? 'a Linux PC (checking only on this Mac)' : 'this PC (Linux)';
    case 'arm64-macos': return util.onMac() ? 'this Mac' : 'a Mac (checking only on this PC)';
    case 'klausscpu-linux': return "the board's Linux";
    case 'klausscpu-none': return 'bare metal (emulator or board)';
    default: return target;
  }
}

function activate(context) {
  const out = vscode.window.createOutputChannel('Kl');
  context.subscriptions.push(out);

  client = new KlLanguageClient(context, out);
  client.register();
  client.start();

  // Errors from the debug builds (cleared when the file changes).
  const buildDiagnostics = vscode.languages.createDiagnosticCollection('kl-build');
  context.subscriptions.push(buildDiagnostics, vscode.workspace.onDidChangeTextDocument((e) => {
    if (e.document.languageId === 'kl' && e.contentChanges.length) buildDiagnostics.delete(e.document.uri);
  }));

  // The target: a status bar item and a picker.
  const status = vscode.window.createStatusBarItem(vscode.StatusBarAlignment.Left, 50);
  status.command = 'kl.selectTarget';
  context.subscriptions.push(status);
  const updateStatus = () => {
    const target = vscode.workspace.getConfiguration('kl').get('target') || util.AUTO;
    status.text = '$(circuit-board) ' + (target === util.AUTO ? `auto (${util.hostTarget()})` : target);
    status.tooltip = `Kl target: ${targetInfo(target)} (click to change)`;
    const editor = vscode.window.activeTextEditor;
    if (editor && editor.document.languageId === 'kl') status.show(); else status.hide();
  };
  updateStatus();

  const debug = new KlDebug(context, out, buildDiagnostics);
  debug.register();

  context.subscriptions.push(
    vscode.window.onDidChangeActiveTextEditor(updateStatus),
    vscode.workspace.onDidChangeConfiguration((e) => {
      if (e.affectsConfiguration('kl.target')) {
        updateStatus();
        client.targetChanged();
      } else if (e.affectsConfiguration('kl.lint')) {
        client.targetChanged();
      }
      if (e.affectsConfiguration('kl.klcPath') || e.affectsConfiguration('kl.watchdogSeconds')) client.restart();
    }),
    vscode.commands.registerCommand('kl.selectTarget', async () => {
      const current = vscode.workspace.getConfiguration('kl').get('target') || util.AUTO;
      const pick = await vscode.window.showQuickPick([util.AUTO].concat(util.TARGETS).map((t) => ({
        label: t, description: targetInfo(t) + (t === current ? ' (current)' : ''),
      })), { placeHolder: 'Kl target for checking, building, running and debugging' });
      if (!pick || pick.label === current) return;
      const scope = vscode.workspace.workspaceFolders && vscode.workspace.workspaceFolders.length
        ? vscode.ConfigurationTarget.Workspace : vscode.ConfigurationTarget.Global;
      await vscode.workspace.getConfiguration('kl').update('target', pick.label, scope);
      // onDidChangeConfiguration tells the server
    }),
    vscode.commands.registerCommand('kl.restartServer', () => {
      out.appendLine('[client] restart requested');
      return client.restart();
    }),
    vscode.commands.registerCommand('kl.build', () => runAction('build', out)),
    vscode.commands.registerCommand('kl.run', () => runAction('run', out)),
    vscode.commands.registerCommand('kl.runChecked', () => runAction('runChecked', out)),
    vscode.commands.registerCommand('kl.runOnBoard', () => runAction('runOnBoard', out)),
    // Milestone P: `klc test` on the file, or one test (its code lens).
    vscode.commands.registerCommand('kl.runTests', () => runAction('test', out)),
    vscode.commands.registerCommand('kl.runTest', (uri, name) => runAction('test', out, uri && name ? { uri, filter: name, exact: true } : undefined)),
    vscode.languages.registerCodeLensProvider({ language: 'kl' }, new KlTestLenses()),
    vscode.commands.registerCommand('kl.debug', () => debug.debugActive()),
    vscode.tasks.registerTaskProvider('kl', new KlTaskProvider()));
}

function deactivate() {
  const c = client;
  client = null;
  return c ? c.stop() : undefined;
}

module.exports = { activate, deactivate };
