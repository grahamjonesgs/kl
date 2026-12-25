'use strict';
// Build and run as VS Code tasks (terminal panel, $kl problem matcher), and
// the `kl` task type for tasks.json.

const vscode = require('vscode');
const path = require('path');
const util = require('./util');

const ACTIONS = {
  build: 'Build',
  run: 'Run',
  runChecked: 'Run (checked)',
  runOnBoard: 'Run on board',
  test: 'Run tests',
};

// The bash script for "Run on board": build for the board's Linux, copy it
// over, run it there with a terminal. o: {klc, file, out, key, host, remote,
// args, checked, extra (kl.buildArgs)}.
function boardRunScript(o) {
  const q = (words) => words.map(util.shQuote).join(' ');
  const sshOpts = (o.key ? ['-i', o.key] : []).concat(['-o', 'BatchMode=yes']);
  const remoteCmd = 'chmod +x ' + util.shQuote(o.remote) + ' && exec ' + q([o.remote].concat(o.args || []));
  return [
    'set -e',
    q(['mkdir', '-p', path.dirname(o.out)]),
    q([o.klc, 'build', o.file, '--target', 'klausscpu-linux', '-o', o.out].concat(o.checked ? ['--checked'] : [], o.extra || [])),
    q(['echo', `kl: copying to ${o.host}:${o.remote}`]),
    q(['scp', '-q'].concat(sshOpts, [o.out, o.host + ':' + o.remote])),
    q(['exec', 'ssh', '-t'].concat(sshOpts, [o.host, remoteCmd])),
  ].join('\n');
}

// Make OUTDIR, build with klc (argv BUILD), then run argv RUN if given. NOTE
// is printed first.
function buildThenScript(outDir, build, run, note) {
  const q = (words) => words.map(util.shQuote).join(' ');
  const lines = ['set -e'].concat(note ? [q(['echo', note])] : [], [q(['mkdir', '-p', outDir])]);
  if (run) lines.push(q(build), q(['exec'].concat(run)));
  else lines.push(q(['exec'].concat(build)));
  return lines.join('\n');
}

// What a `kl` task runs: {name, cmd, args, cwd, matchers}. def: {action,
// file, target?, args?, checked?}; file already absolute.
function taskSpec(def) {
  const file = def.file;
  const cfg = vscode.workspace.getConfiguration('kl', vscode.Uri.file(file));
  const klc = util.klcPath(cfg.get('klcPath'));
  const action = def.action;
  const wanted = def.target || cfg.get('target');
  let target = action === 'build' ? util.buildTarget(wanted) : util.runTarget(util.resolveTarget(wanted));
  if (action === 'runOnBoard') target = 'klausscpu-linux';
  const checked = action === 'runChecked' || !!def.checked;
  const args = Array.isArray(def.args) ? def.args.map(String) : cfg.get('runArgs', []);
  // C files and libraries (`kl.buildArgs`), relative to the file's folder.
  const extra = cfg.get('buildArgs', []).map(String);
  const dir = path.dirname(file);
  const base = path.basename(file);
  const out = util.buildOutput(file, target);
  const checkedArg = checked ? ['--checked'] : [];
  const name = `${ACTIONS[action] || action} ${base}` + (action === 'runOnBoard' ? '' : ` (${target})`);
  const outDir = path.dirname(out);
  const spec = { name, cwd: dir, matchers: ['$kl'], cmd: 'bash' };
  const build = [klc, 'build', file, '--target', target, '-o', out].concat(checkedArg, extra);

  if (action === 'build') {
    // Nobody chose the board: say so, before a Mac or PC without its toolchain fails.
    // (A task's own `auto` was chosen, and the status bar can't change it.)
    const note = !def.target && (!wanted || wanted === util.AUTO)
      ? `kl: Build makes a program for the board's Linux (${target}), as klc build does; for ${util.hostName()}, set the target to ${util.hostTarget()} (click it in the status bar)`
      : undefined;
    return Object.assign(spec, { args: ['-c', buildThenScript(outDir, build, undefined, note)] });
  }
  if (action === 'test') return Object.assign(spec, testSpec(def, cfg, klc, file, target, checkedArg, extra, args), { matchers: ['$kl', '$kl-test'] });
  if (target === util.hostTarget()) {
    if (args.length === 0) return Object.assign(spec, { cmd: klc, args: ['run', file].concat(checkedArg, extra) });
    return Object.assign(spec, { args: ['-c', buildThenScript(outDir, build, [out].concat(args))] });
  }
  if (target === 'klausscpu-none') {
    const emu = util.toolPath(cfg.get('klaussccPath'), klc, 'klausscc/target/release/klausscc', 'klausscc').path;
    const max = cfg.get('emulatorMaxInstructions', 0);
    const run = [emu, '-i', out, '--emulate'].concat(max > 0 ? ['--max-instructions', String(max)] : []);
    return Object.assign(spec, { args: ['-c', buildThenScript(outDir, build, run)] });
  }
  // klausscpu-linux: on the board
  const script = boardRunScript({
    klc, file, out, checked, args, extra,
    key: util.expandHome(cfg.get('board.sshKey') || ''),
    host: cfg.get('board.host'),
    remote: util.remotePath(cfg.get('board.remoteDir'), out),
  });
  return Object.assign(spec, { args: ['-c', script] });
}

// "Run tests" (milestone P): `klc test` on the file, for this machine or the
// emulator. klc runs tests only where it can: the board's Linux target
// runs them on this machine (the board's own klc runs `klc test` there).
function testSpec(def, cfg, klc, file, target, checkedArg, extra, args) {
  const filter = def.filter ? ['--filter', String(def.filter)].concat(def.exact ? ['--exact'] : []) : [];
  const which = def.filter ? ` ${def.filter}` : '';
  const q = (words) => words.map(util.shQuote).join(' ');
  if (target === 'klausscpu-none') {
    const emu = util.toolPath(cfg.get('klaussccPath'), klc, 'klausscc/target/release/klausscc', 'klausscc').path;
    const cmd = [klc, 'test', file, '--target', 'klausscpu-none'].concat(checkedArg, extra, filter);
    return { name: `Run tests${which} ${path.basename(file)} (klausscpu-none)`, cmd: 'bash', args: ['-c', 'export KLC_KLAUSSCC=' + util.shQuote(emu) + '\nexec ' + q(cmd)] };
  }
  const cmd = [klc, 'test', file].concat(checkedArg, extra, filter, args.length ? ['--'].concat(args) : []);
  if (target === 'klausscpu-linux') {
    const note = `kl: tests run on ${util.hostName()} (${util.hostTarget()}); on the board, run its klc: klc test FILE.kl`;
    return { name: `Run tests${which} ${path.basename(file)} (${util.hostTarget()})`, cmd: 'bash', args: ['-c', q(['echo', note]) + '\nexec ' + q(cmd)] };
  }
  return { name: `Run tests${which} ${path.basename(file)} (${target})`, cmd: klc, args: cmd.slice(1) };
}

function scopeFor(file) {
  return vscode.workspace.getWorkspaceFolder(vscode.Uri.file(file)) || vscode.TaskScope.Workspace;
}

// DEF is kept as the task's definition (resolveTask must return the same one).
function makeTask(def, scope, spec) {
  const exec = new vscode.ProcessExecution(spec.cmd, spec.args, { cwd: spec.cwd });
  const task = new vscode.Task(def, scope, spec.name, 'kl', exec, spec.matchers);
  if (def.action === 'build') task.group = vscode.TaskGroup.Build;
  // A run's terminal is the program's stdin (os.read_line): focus it, so
  // typing goes to the program (the board's through `ssh -t`).
  task.presentationOptions = { reveal: vscode.TaskRevealKind.Always, clear: true, panel: vscode.TaskPanelKind.Dedicated, focus: def.action !== 'build' && def.action !== 'test' };
  return task;
}

// The file a task definition names (variables substituted), or the active
// .kl file.
function resolveFile(defFile, scope) {
  const editor = vscode.window.activeTextEditor;
  const active = editor && editor.document.languageId === 'kl' && !editor.document.isUntitled
    ? editor.document.uri.fsPath : undefined;
  const folder = scope && typeof scope === 'object' && scope.uri ? scope.uri.fsPath : undefined;
  let file = util.substituteVars(defFile || '${file}', { file: active, workspaceFolder: folder });
  if (file.includes('${')) return undefined;
  if (!path.isAbsolute(file) && folder) file = path.join(folder, file);
  return file;
}

class KlTaskProvider {
  provideTasks() {
    const editor = vscode.window.activeTextEditor;
    if (!editor || editor.document.languageId !== 'kl' || editor.document.isUntitled) return [];
    const file = editor.document.uri.fsPath;
    return Object.keys(ACTIONS).map((action) => {
      const def = { type: 'kl', action, file };
      return makeTask(def, scopeFor(file), taskSpec(def));
    });
  }

  resolveTask(task) {
    const def = task.definition;
    if (!ACTIONS[def.action]) return undefined;
    const file = resolveFile(def.file, task.scope);
    if (!file) return undefined;
    const spec = taskSpec(Object.assign({}, def, { file }));
    return makeTask(def, task.scope || scopeFor(file), spec);
  }
}

// The commands: run ACTION on the active .kl file (saved first), or on
// MORE.uri; MORE's other fields go into the task's definition (`filter`).
async function runAction(action, out, more) {
  const editor = vscode.window.activeTextEditor;
  const fromLens = more && more.uri ? vscode.workspace.textDocuments.find((d) => d.uri.toString() === more.uri.toString()) : undefined;
  if (!fromLens && (!editor || editor.document.languageId !== 'kl')) {
    vscode.window.showErrorMessage('Kl: open a .kl file first.');
    return;
  }
  const doc = fromLens || editor.document;
  if (doc.isUntitled) {
    vscode.window.showErrorMessage('Kl: save the file first.');
    return;
  }
  if (doc.isDirty && !(await doc.save())) return;
  const missing = util.klcMissing(vscode.workspace.getConfiguration('kl', doc.uri).get('klcPath'));
  if (missing) {
    vscode.window.showErrorMessage('Kl: ' + missing);
    return;
  }
  const file = doc.uri.fsPath;
  const def = { type: 'kl', action, file };
  if (more && more.filter) Object.assign(def, { filter: more.filter, exact: !!more.exact });
  const spec = taskSpec(def);
  const task = makeTask(def, scopeFor(file), spec);
  try {
    await vscode.tasks.executeTask(task);
  } catch (e) {
    // No workspace (a lone file): run it in a plain terminal instead.
    out.appendLine(`[tasks] ${e.message}; running in a terminal instead`);
    const term = vscode.window.createTerminal({ name: 'Kl: ' + spec.name, shellPath: spec.cmd, shellArgs: spec.args, cwd: spec.cwd });
    term.show();
  }
}

// "Run test" above each `test fn` (milestone P).
class KlTestLenses {
  provideCodeLenses(doc) {
    return util.testFns(doc.getText()).map((t) => new vscode.CodeLens(new vscode.Range(t.line, 0, t.line, 0), {
      title: 'Run test', command: 'kl.runTest', arguments: [doc.uri, t.name],
    }));
  }
}

module.exports = { KlTaskProvider, KlTestLenses, runAction, taskSpec, boardRunScript, buildThenScript, ACTIONS };
