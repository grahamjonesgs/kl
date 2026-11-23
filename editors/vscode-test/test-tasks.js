const settings = {
  klcPath: '/fake/bin/klc', target: 'x86_64-linux', runArgs: [],
  'board.host': 'root@192.168.68.59', 'board.sshKey': '~/.ssh/key', 'board.remoteDir': '/tmp/kl dir',
  klaussccPath: '/fake/bin/klausscc', emulatorMaxInstructions: 0,
};
globalThis.__vscode = {
  workspace: { getConfiguration: () => ({ get: (k, d) => (k in settings ? settings[k] : d) }), getWorkspaceFolder: () => undefined },
  Uri: { file: (p) => ({ fsPath: p }) },
  window: {},
};
const T = requireExt('src/tasks.js');
const file = "/w/my prog's.kl";
const specs = {
  build: T.taskSpec({ action: 'build', file }),
  run: T.taskSpec({ action: 'run', file }),
  runChecked: T.taskSpec({ action: 'runChecked', file }),
  runNone: T.taskSpec({ action: 'run', file, target: 'klausscpu-none' }),
  runBoard: T.taskSpec({ action: 'runOnBoard', file, args: ['a b', "c'd", '$HOME'] }),
};
settings.buildArgs = ['helpers.c', '-l', 'm'];
specs.buildC = T.taskSpec({ action: 'build', file });
specs.runC = T.taskSpec({ action: 'run', file });
specs.boardC = T.taskSpec({ action: 'runOnBoard', file });
settings.buildArgs = [];
settings.runArgs = ['x y'];
specs.runArgs = T.taskSpec({ action: 'run', file });
settings.emulatorMaxInstructions = 1000;
specs.runNoneMax = T.taskSpec({ action: 'runChecked', file, target: 'klausscpu-none' });
check('build', [specs.build.cmd, specs.build.args, specs.build.cwd, specs.build.name], ['bash', ['-c', "set -e\nmkdir -p /w/.kl-build/x86_64-linux\nexec /fake/bin/klc build '/w/my prog'\\''s.kl' --target x86_64-linux -o '/w/.kl-build/x86_64-linux/my prog'\\''s'"], '/w', "Build my prog's.kl (x86_64-linux)"]);
check('run', [specs.run.cmd, specs.run.args], ['/fake/bin/klc', ['run', file]]);
// kl.buildArgs: C files and libraries on every build (F).
check('build with C files', specs.buildC.args[1].split('\n')[2], "exec /fake/bin/klc build '/w/my prog'\\''s.kl' --target x86_64-linux -o '/w/.kl-build/x86_64-linux/my prog'\\''s' helpers.c -l m");
check('run with C files', specs.runC.args, ['run', file, 'helpers.c', '-l', 'm']);
check('board with C files', specs.boardC.args[1].split('\n')[2].endsWith("-o '/w/.kl-build/klausscpu-linux/my prog'\\''s' helpers.c -l m"), true);
check('runChecked', specs.runChecked.args, ['run', file, '--checked']);
check('board name', specs.runBoard.name, "Run on board my prog's.kl");
check('matchers', specs.runBoard.matchers, ['$kl']);

// Run tests (milestone P): klc test; the emulator's klausscc for bare metal;
// the board's Linux target runs them on this PC, with a note.
settings.emulatorMaxInstructions = 0;
settings.runArgs = [];
const tx = T.taskSpec({ action: 'test', file });
check('test', [tx.cmd, tx.args, tx.matchers, tx.name], ['/fake/bin/klc', ['test', file], ['$kl', '$kl-test'], "Run tests my prog's.kl (x86_64-linux)"]);
const tf = T.taskSpec({ action: 'test', file, filter: 'parse', exact: true, checked: true });
check('one test, checked', tf.args, ['test', file, '--checked', '--filter', 'parse', '--exact']);
const tn = T.taskSpec({ action: 'test', file, target: 'klausscpu-none' });
check('test on the emulator', [tn.cmd, tn.args[1]], ['bash', "export KLC_KLAUSSCC=/fake/bin/klausscc\nexec /fake/bin/klc test '/w/my prog'\\''s.kl' --target klausscpu-none"]);
const tb = T.taskSpec({ action: 'test', file, target: 'klausscpu-linux' });
check('test for the board runs here', tb.args[1].split('\n')[1], "exec /fake/bin/klc test '/w/my prog'\\''s.kl'");
settings.runArgs = ['x y'];
check('test arguments', T.taskSpec({ action: 'test', file }).args, ['test', file, '--', 'x y']);
