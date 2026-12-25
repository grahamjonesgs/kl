// The extension on a Mac and on the PC: the host is faked (process.platform
// and process.arch), and so are the programs it starts (__cp), the files
// (__vfs) and vscode. Nothing here needs a Mac.
const MAC = ['darwin', 'arm64'], PC = ['linux', 'x64'];
const on = ([platform, arch]) => { process.platform = platform; process.arch = arch; };
const settings = {};
const errors = [], log = [], started = [];
const DAP_XCODE = '/Applications/Xcode.app/Contents/Developer/usr/bin/lldb-dap';
const out = { appendLine: (s) => log.push(s), append: (s) => log.push(s), show() {} };
const nothing = { dispose() {} };
const statusItems = [], quickPicks = [], commands = {};
class Emitter { constructor() { this.event = () => nothing; } fire() {} }
const file = '/w/prog.kl';
const editor = { document: { languageId: 'kl', isUntitled: false, isDirty: false, uri: { fsPath: file, scheme: 'file', toString: () => 'file://' + file } } };
globalThis.__vscode = {
  workspace: {
    getConfiguration: () => ({ get: (k, d) => (k in settings ? settings[k] : d), update: async (k, v) => { settings[k] = v; } }),
    getWorkspaceFolder: () => undefined, textDocuments: [], workspaceFolders: undefined,
    onDidChangeTextDocument: () => nothing, onDidOpenTextDocument: () => nothing, onDidSaveTextDocument: () => nothing,
    onDidCloseTextDocument: () => nothing, onDidChangeConfiguration: () => nothing,
  },
  Uri: { file: (p) => ({ fsPath: p }) },
  Position: class {}, Range: class {}, Diagnostic: class {}, DiagnosticSeverity: {}, EventEmitter: Emitter,
  CodeActionKind: {}, ConfigurationTarget: { Global: 1 }, StatusBarAlignment: { Left: 1 },
  TaskScope: { Workspace: 2 }, TaskRevealKind: {}, TaskPanelKind: {}, TaskGroup: {},
  ProcessExecution: class { constructor(c, a) { this.process = c; this.args = a; } },
  Task: class { constructor(d, s, n, src, e) { this.name = n; this.execution = e; } },
  DebugConfigurationProviderTriggerKind: {},
  languages: new Proxy({}, { get: (t, name) => (name === 'createDiagnosticCollection' ? () => ({ clear() {}, set() {}, delete() {}, dispose() {} }) : () => nothing) }),
  extensions: { getExtension: (id) => ({ id }) },
  tasks: { registerTaskProvider: () => nothing, executeTask: async (t) => { started.push(t.name); } },
  debug: { registerDebugConfigurationProvider: () => nothing, onDidStartDebugSession: () => nothing, onDidTerminateDebugSession: () => nothing },
  commands: { registerCommand: (n, f) => { commands[n] = f; return nothing; }, executeCommand: async () => {} },
  window: {
    activeTextEditor: editor,
    createOutputChannel: () => Object.assign({ dispose() {} }, out),
    createStatusBarItem: () => { const s = { show() {}, hide() {}, dispose() {} }; statusItems.push(s); return s; },
    showErrorMessage: async (m) => { errors.push(m); }, showWarningMessage: async () => {},
    showQuickPick: async (items) => { quickPicks.push(items); return undefined; },
    onDidChangeActiveTextEditor: () => nothing,
  },
};
// The programs: each command's {code, out, err, make (files it leaves)}, or an error.
const programs = {};
const ran = [];
__cp.spawn = (cmd, args) => {
  ran.push([cmd].concat(args).join(' '));
  const h = {}, stream = () => { const s = {}; return { on: (e, f) => { s[e] = f; }, setEncoding() {}, write() {}, end() {}, emit: (e, x) => s[e] && s[e](x) }; };
  const child = { on: (e, f) => { h[e] = f; }, stdout: stream(), stderr: stream(), stdin: stream(), kill() {}, exitCode: null, signalCode: null };
  const p = programs[cmd] ? programs[cmd](args) : { error: Object.assign(new Error(`spawn ${cmd} ENOENT`), { code: 'ENOENT' }) };
  Promise.resolve().then(() => {
    if (p.error) { h.error(p.error); return; }
    if (p.wait) return; // a server
    for (const f of p.make || []) __vfs[f] = { exec: true };
    if (p.out) child.stdout.emit('data', p.out);
    if (p.err) child.stderr.emit('data', p.err);
    if (h.close) h.close(p.code || 0);
  });
  return child;
};

const U = requireExt('src/util.js');
const T = requireExt('src/tasks.js');
const { KlDebug } = requireExt('src/debug.js');
const { KlLanguageClient } = requireExt('src/language.js');
const KLC = '/src/kl/build/klc';
process.env.PATH = '/usr/bin:/bin';
process.env.KL_INSTALL_JSON = '/ext/kl-install.json';
for (const p of [KLC, file]) __vfs[p] = { exec: true };
__vfs['/src/kl/lib/prelude.kl'] = { text: '' };
__vfs['/ext/kl-install.json'] = { text: JSON.stringify({ klc: KLC }) };
const script = (spec) => spec.args[1].split('\n');

// ---- the host and what a target means ----
const hosts = [[MAC, 'arm64-macos'], [['darwin', 'x64'], 'arm64-macos'], [PC, 'x86_64-linux']];
for (const [h, want] of hosts) { on(h); check('hostTarget ' + h.join(' '), U.hostTarget(), want); }
for (const [h, own] of [[MAC, 'arm64-macos'], [PC, 'x86_64-linux']]) {
  on(h);
  const w = ' on ' + h[0];
  check('auto: checking, running, debugging use the machine' + w, ['auto', undefined, ''].map(U.resolveTarget), [own, own, own]);
  check('auto: Build is the board' + w, ['auto', undefined, own].map(U.buildTarget), ['klausscpu-linux', 'klausscpu-linux', own]);
  check('either computer\'s target runs here' + w, U.TARGETS.map(U.runTarget), [own, own, 'klausscpu-linux', 'klausscpu-none']);

  // ---- the tasks ----
  const spec = (def) => T.taskSpec(Object.assign({ file }, def));
  check('Run' + w, [spec({ action: 'run' }).cmd, spec({ action: 'run' }).args, spec({ action: 'run' }).name], [KLC, ['run', file], `Run prog.kl (${own})`]);
  check('Run with arguments' + w, script(spec({ action: 'run', args: ['a'] })),
    ['set -e', `mkdir -p /w/.kl-build/${own}`, `${KLC} build ${file} --target ${own} -o /w/.kl-build/${own}/prog`, `exec /w/.kl-build/${own}/prog a`]);
  check('Run tests' + w, [spec({ action: 'test' }).cmd, spec({ action: 'test' }).args, spec({ action: 'test' }).name], [KLC, ['test', file], `Run tests prog.kl (${own})`]);
  for (const other of ['x86_64-linux', 'arm64-macos']) check(`Run, target ${other}` + w, spec({ action: 'run', target: other }).name, `Run prog.kl (${own})`);
  const b = script(spec({ action: 'build' }));
  check('Build: the board, after a line that says so' + w, [b.length, b[1].includes("set the target to " + own), b[3]],
    [4, true, `exec ${KLC} build ${file} --target klausscpu-linux -o /w/.kl-build/klausscpu-linux/prog`]);
  check('Build for the machine, chosen: no such line' + w, script(spec({ action: 'build', target: own })),
    ['set -e', `mkdir -p /w/.kl-build/${own}`, `exec ${KLC} build ${file} --target ${own} -o /w/.kl-build/${own}/prog`]);
  check('Build, a task\'s own auto: no status bar hint' + w, [spec({ action: 'build' }), spec({ action: 'build', target: 'auto' })].map((s) => /status bar/.test(JSON.stringify(s))), [true, false]);
  settings.target = own;
  check('Build, kl.target the machine' + w, spec({ action: 'build' }).name, `Build prog.kl (${own})`);
  delete settings.target;
  const tb = spec({ action: 'test', target: 'klausscpu-linux' });
  check('Run tests for the board run here' + w, [tb.name, script(tb)[0].includes(own), script(tb)[1]], [`Run tests prog.kl (${own})`, true, `exec ${KLC} test ${file}`]);

  // ---- the language server's target ----
  const client = new KlLanguageClient({ subscriptions: [] }, out);
  check('the server\'s target' + w, client.initOptions().target, own);
  settings.target = 'klausscpu-none';
  check('the server\'s target, set' + w, client.initOptions().target, 'klausscpu-none');
  delete settings.target;
}

// ---- package.json ----
{
  const pkg = JSON.parse(readText(ARGV[0] + '/package.json')).contributes;
  const all = [U.AUTO].concat(U.TARGETS);
  const t = pkg.configuration.properties['kl.target'];
  const launch = pkg.debuggers[0];
  check('package.json: the target lists', [t.enum, pkg.taskDefinitions[0].properties.target.enum, launch.configurationAttributes.launch.properties.target.enum], [all, all, all]);
  check('package.json: kl.target', [t.enumDescriptions.length, t.default], [all.length, U.AUTO]);
  const dbg = new KlDebug({ subscriptions: [], extensionPath: '/ext' }, out, { clear() {}, set() {} });
  check('package.json: the initial configurations are debug.js\'s', launch.initialConfigurations, dbg.initialConfigurations());
  check('package.json: no configuration names one computer', JSON.stringify([launch.initialConfigurations, launch.configurationSnippets]).match(/x86_64-linux|arm64-macos/), null);
}

// ---- klc not found ----
on(MAC);
check('klc found: no message', U.klcMissing('klc'), undefined);
delete __vfs[KLC];
const m1 = U.klcMissing(undefined);
check('klc missing: where it was looked for, what to do', ['PATH', KLC, 'this Mac', 'bootstrap/build.sh', 'kl.klcPath'].filter((s) => !m1.includes(s)), []);
check('klc missing: a path that is not there', /kl\.klcPath is \/no\/klc, which does not exist on this Mac/.test(U.klcMissing('/no/klc')), true);
__vfs['/no/klc'] = { exec: false };
check('klc missing: not a program', /not an executable file/.test(U.klcMissing('/no/klc')), true);
check('klc: a relative path isn\'t judged', U.klcMissing('build/klc'), undefined);
check('a program for another machine', [U.spawnError('/x/klc', { errno: -86, message: 'spawn Unknown system error -86' }), U.spawnError('/x/klc', { code: 'ENOEXEC', message: 'spawn ENOEXEC' }), U.spawnError('/x', { code: 'EACCES', message: 'spawn EACCES' })],
  ['/x/klc is not a program for this Mac (built on another machine?)', '/x/klc is not a program for this Mac (built on another machine?)', 'spawn EACCES']);
check('xcrunPath: among warnings', [U.xcrunPath('xcrun: warning: x\n' + DAP_XCODE + '\n'), (__vfs[DAP_XCODE] = { exec: true }, U.xcrunPath('xcrun: warning: x\n' + DAP_XCODE + '\n'))], [undefined, DAP_XCODE]);

return (async () => {
  await T.runAction('run', out);
  check('Kl: Run without klc: the message, no task', [started.length, errors.length, errors[0] && errors[0].startsWith('Kl: cannot find klc')], [0, 1, true]);
  const lost = new KlLanguageClient({ subscriptions: [] }, out);
  lost.start();
  await new Promise((r) => { Promise.resolve().then(() => 0).then(() => 0).then(r); });
  lost.unwatchKlc();
  check('the server without klc: the same message', /^Kl: no language server: cannot find klc/.test(errors[1] || ''), true);
  __vfs[KLC] = { exec: true };
  await T.runAction('run', out);
  check('Kl: Run with klc', started, ['Run prog.kl (arm64-macos)']);

  // ---- debugging ----
  const debug = new KlDebug({ subscriptions: [], extensionPath: '/ext' }, out, { clear() {}, set() {} });
  const resolve = async (config) => { errors.length = 0; ran.length = 0; log.length = 0; return debug.resolve(undefined, Object.assign({ type: 'kl', request: 'launch', name: 'd', program: '${file}' }, config), undefined); };
  const outOf = (args) => args[args.indexOf('-o') + 1];
  programs[KLC] = (args) => ({ make: [outOf(args)].concat(args.includes('arm64-macos') ? [U.dsymFile(outOf(args))] : []) });
  programs['/usr/bin/xcrun'] = () => ({ out: DAP_XCODE + '\n' });
  // The PC's debugger beside the checkout must not be taken for a Mac's programs.
  const DAP_KL = '/src/klausscpu-llvm/build/bin/lldb-dap';
  __vfs[DAP_KL] = { exec: true };
  on(MAC);
  const M = '/w/.kl-build/arm64-macos/prog';
  let c = await resolve({});
  check('debug on a Mac: Xcode\'s lldb-dap launches the -g build', c && [c.type, c.request, c.program, c.cwd, c.debugAdapterExecutable, errors.length], ['lldb-dap', 'launch', M, '/w', DAP_XCODE, 0]);
  check('debug on a Mac: the commands run', ran, ['/usr/bin/xcrun -f lldb-dap', `${KLC} build -g ${file} --target arm64-macos -o ${M}`]);
  check('the .dSYM is there: nothing said', log.some((l) => /dSYM/.test(l)), false);
  c = await resolve({ target: 'x86_64-linux' });
  check('a launch.json from the PC works on a Mac, and says so', [c && c.program, log.some((l) => /doesn't run on this Mac/.test(l))], [M, true]);
  delete __vfs[U.dsymFile(M)];
  programs[KLC] = (args) => ({ make: [outOf(args)] });
  c = await resolve({});
  check('no .dSYM: said in the output', [!!c, log.some((l) => /no prog\.dSYM/.test(l))], [true, true]);
  settings.lldbDapPath = DAP_KL;
  c = await resolve({});
  check('kl.lldbDapPath wins, xcrun not run', [c && c.debugAdapterExecutable, ran.length], [DAP_KL, 1]);
  delete settings.lldbDapPath;
  programs['/usr/bin/xcrun'] = () => ({ code: 72, err: 'xcrun: error: unable to find utility "lldb-dap", not a developer tool or in PATH\n' });
  c = await resolve({});
  check('no lldb-dap on a Mac: what to install', [c, errors.length, /Xcode 16 or later.*xcode-select --install/.test(errors[0])], [undefined, 1, true]);
  __vfs['/usr/bin/lldb-dap'] = { exec: true };
  c = await resolve({});
  check('else PATH\'s', c && c.debugAdapterExecutable, '/usr/bin/lldb-dap');
  delete __vfs['/usr/bin/lldb-dap'];
  // klc's own words, from a Mac (SELF_HOSTING_PLAN §157.3, §158), which has no KlaussCPU lldb-dap either.
  delete __vfs[DAP_KL];
  for (const [target, said] of [
    ['klausscpu-linux', 'klc: there is no KlaussCPU clang at /src/kl/../klausscpu-runtime/linux/rustc/klausscpu-clang\n  `klc build` makes ...\n'],
    ['klausscpu-none', "klc: /src/kl/../klausscpu-llvm/build/bin/clang is missing (bare metal needs klausscpu-llvm's build/bin, or KLAUSSCPU_LLVM_BIN, and ...)\n"],
  ]) {
    programs[KLC] = () => ({ code: 1, err: said });
    c = await resolve({ target });
    check('no KlaussCPU clang, ' + target, [c, errors.length, /cannot build for \S+: .*\/(klausscpu-)?clang( is missing)?\. Put .*choose arm64-macos \(this Mac\)/.test(errors[0]), ran.some((r) => r.includes('xcrun'))], [undefined, 1, true, false]);
  }
  programs[KLC] = (args) => ({ make: [outOf(args)] });
  c = await resolve({ target: 'klausscpu-none' });
  check('no KlaussCPU lldb-dap: said after the build', [c, errors.length, /cannot find lldb-dap/.test(errors[0]), ran.length], [undefined, 1, true, 1]);
  __vfs[DAP_KL] = { exec: true };
  delete __vfs[KLC];
  c = await resolve({});
  check('debug without klc', [c, /cannot find klc/.test(errors[0]), ran.length], [undefined, true, 0]);
  __vfs[KLC] = { exec: true };

  // The PC, as before; also what a Mac connected to it by Remote-SSH gets.
  on(PC);
  programs[KLC] = (args) => ({ make: [outOf(args)] });
  for (const target of [undefined, 'auto', 'x86_64-linux', 'arm64-macos']) {
    c = await resolve(target ? { target } : {});
    check(`debug on the PC, target ${target}`, [c && c.program, c && c.debugAdapterExecutable, ran.length, log.some((l) => /dSYM/.test(l))], ['/w/.kl-build/x86_64-linux/prog', DAP_KL, 1, false]);
  }

  programs[KLC] = () => ({ code: 1, err: "klc: can't run /src/kl/../klausscpu-runtime/linux/rustc/klausscpu-clang: No such file or directory (os error 2)\n" });
  c = await resolve({ target: 'klausscpu-linux' });
  check('no KlaussCPU clang on the PC', [c, errors.length, /cannot build for klausscpu-linux: can't run .*klausscpu-clang: No such file or directory\. Put .*choose x86_64-linux \(this PC\)/.test(errors[0])], [undefined, 1, true]);

  // ---- the status bar and the picker ----
  const ext = requireExt('extension.js');
  for (const [h, own, name] of [[MAC, 'arm64-macos', 'this Mac'], [PC, 'x86_64-linux', 'this PC']]) {
    on(h);
    programs[KLC] = () => ({ wait: true });
    ext.activate({ subscriptions: [], extensionPath: '/ext' });
    const s = statusItems[statusItems.length - 1];
    check('the status bar on ' + h[0], [s.text, s.tooltip.includes(name)], [`$(circuit-board) auto (${own})`, true]);
    await commands['kl.selectTarget']();
    const items = quickPicks[quickPicks.length - 1];
    check('the picker on ' + h[0], [items.map((i) => i.label), items.filter((i) => i.description.includes('(current)')).map((i) => i.label), items.find((i) => i.label === own).description.startsWith(name)],
      [['auto'].concat(U.TARGETS), ['auto'], true]);
    ext.deactivate();
  }
})();
