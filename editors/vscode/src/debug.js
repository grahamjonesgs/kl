'use strict';
// The `kl` debug type: builds the program with -g, starts what serves it
// (nothing on the PC or a Mac, klausscc's gdbserver for bare metal, lldb-server on the
// board over ssh), and hands VS Code an `lldb-dap` configuration.

const vscode = require('vscode');
const cp = require('child_process');
const fs = require('fs');
const path = require('path');
const util = require('./util');

const LLDB_DAP_EXTENSION = 'llvm-vs-code-extensions.lldb-dap';
const READY_TIMEOUT_MS = { emulator: 15000, jtag: 60000, linux: 30000 };
const START_TIMEOUT_MS = 60000; // a server whose session never starts is killed

// What each server prints once it is listening. klausscc (src/debug/mod.rs):
// "klausscc gdbserver: waiting for a debugger on 127.0.0.1:PORT" on stderr.
// lldb-server gdbserver prints its version ("lldb-server-<version>") after
// launching the program and just before it listens (lldb-gdbserver.cpp);
// "Listening" is debugserver's wording, accepted too.
const KLAUSSCC_READY = /waiting for a debugger/;
const LLDB_SERVER_READY = /lldb-server-\S+|[Ll]istening/;

// Run a command to completion, logging it. -> {code, output}; code is null
// when it could not start (output then says why).
function runProcess(cmd, args, opts, out) {
  out.appendLine('$ ' + [cmd].concat(args).map(util.shQuote).join(' '));
  return new Promise((resolve) => {
    let output = '';
    let child;
    try {
      child = cp.spawn(cmd, args, Object.assign({ stdio: ['ignore', 'pipe', 'pipe'] }, opts || {}));
    } catch (e) {
      out.appendLine(e.message);
      resolve({ code: null, output: e.message, error: e });
      return;
    }
    const take = (d) => { const s = d.toString(); output += s; out.append(s); };
    child.stdout.on('data', take);
    child.stderr.on('data', take);
    child.on('error', (e) => {
      out.appendLine(`${cmd}: ${e.message}`);
      resolve({ code: null, output: output + e.message, error: e });
    });
    child.on('close', (code) => resolve({ code, output }));
  });
}

// A terminal showing a server's output (the program's I/O); typing goes to
// its stdin. cooked: echo locally and send Enter as '\n' (klausscc's UART);
// otherwise raw (ssh -tt: the board's pty echoes).
function serverTerminal(name, child, cooked) {
  const write = new vscode.EventEmitter();
  let open = false;
  const early = [];
  const emit = (s) => { if (open) write.fire(s); else early.push(s); };
  const pty = {
    onDidWrite: write.event,
    open: () => { open = true; for (const s of early) write.fire(s); early.length = 0; },
    close: () => { if (child.exitCode === null && child.signalCode === null) child.kill(); },
    handleInput: (data) => {
      if (!child.stdin || child.stdin.destroyed) return;
      if (cooked) {
        data = data.replace(/\r/g, '\n');
        write.fire(data.replace(/\n/g, '\r\n'));
      }
      child.stdin.write(data);
    },
  };
  const terminal = vscode.window.createTerminal({ name, pty });
  return { terminal, print: (s) => emit(s.replace(/\r?\n/g, '\r\n')) };
}

class KlDebug {
  constructor(context, out, buildDiagnostics) {
    this.context = context;
    this.out = out;
    this.buildDiagnostics = buildDiagnostics;
    this.servers = new Map(); // id -> {child, terminal, timer}
    this.terminals = [];      // the servers' terminals, closed at the next start
    this.nextId = 1;
  }

  register() {
    const subs = this.context.subscriptions;
    subs.push(
      vscode.debug.registerDebugConfigurationProvider('kl', {
        provideDebugConfigurations: () => this.initialConfigurations(),
        resolveDebugConfiguration: (folder, config, token) => this.resolve(folder, config, token),
      }),
      vscode.debug.registerDebugConfigurationProvider('kl', {
        provideDebugConfigurations: () => this.initialConfigurations(),
      }, vscode.DebugConfigurationProviderTriggerKind.Dynamic),
      vscode.debug.onDidStartDebugSession((s) => {
        const server = this.servers.get(s.configuration.klServerId);
        if (server && server.timer) { clearTimeout(server.timer); server.timer = null; }
      }),
      vscode.debug.onDidTerminateDebugSession((s) => this.stopServer(s.configuration.klServerId)),
      { dispose: () => this.stopAll() });
  }

  initialConfigurations() {
    return [
      { type: 'kl', request: 'launch', name: 'Kl: debug on this machine', program: '${file}', target: util.AUTO, args: [], stopOnEntry: false },
      { type: 'kl', request: 'launch', name: 'Kl: debug bare metal on the emulator', program: '${file}', target: 'klausscpu-none', stopOnEntry: false },
      { type: 'kl', request: 'launch', name: 'Kl: debug on the board (Linux)', program: '${file}', target: 'klausscpu-linux', args: [], stopOnEntry: false },
    ];
  }

  // The "Kl: Debug" command: the active file, the current target.
  async debugActive() {
    const editor = vscode.window.activeTextEditor;
    if (!editor || editor.document.languageId !== 'kl' || editor.document.isUntitled) {
      vscode.window.showErrorMessage('Kl: open a saved .kl file first.');
      return;
    }
    const file = editor.document.uri.fsPath;
    const target = util.runTarget(util.resolveTarget(vscode.workspace.getConfiguration('kl', editor.document.uri).get('target')));
    const folder = vscode.workspace.getWorkspaceFolder(editor.document.uri);
    await vscode.debug.startDebugging(folder, {
      type: 'kl', request: 'launch', name: `Kl: debug ${path.basename(file)} (${target})`, program: file, target,
    });
  }

  fail(msg) {
    this.out.appendLine('[debug] ' + msg);
    this.out.show(true);
    vscode.window.showErrorMessage('Kl: ' + msg);
    return undefined; // aborts the debug start
  }

  async resolve(folder, config, token) {
    const editor = vscode.window.activeTextEditor;
    const active = editor && editor.document.languageId === 'kl' && !editor.document.isUntitled
      ? editor.document.uri.fsPath : undefined;
    if (!config.type && !config.request && !config.name) {
      // F5 without a launch.json
      if (!active) return this.fail('open a .kl file to debug it.');
      config = { type: 'kl', request: 'launch', name: 'Kl: debug', program: '${file}' };
    }
    if (config.type !== 'kl') return config;

    const workspaceFolder = folder && folder.uri.scheme === 'file' ? folder.uri.fsPath : undefined;
    const ctx = { file: active, workspaceFolder };
    let program = util.substituteVars(config.program || '${file}', ctx);
    if (program.includes('${')) return this.fail(`cannot work out the program from "${config.program || '${file}'}" (is a .kl file open?).`);
    if (!path.isAbsolute(program)) program = path.resolve(workspaceFolder || path.dirname(active || '.'), program);
    if (!fs.existsSync(program)) return this.fail(`${program} does not exist.`);
    const doc = vscode.workspace.textDocuments.find((d) => d.uri.scheme === 'file' && d.uri.fsPath === program);
    if (doc && doc.isDirty && !(await doc.save())) return undefined;

    const cfg = vscode.workspace.getConfiguration('kl', vscode.Uri.file(program));
    const wanted = util.resolveTarget(config.target || cfg.get('target'));
    if (!util.TARGETS.includes(wanted)) return this.fail(`unknown target "${wanted}" (${[util.AUTO].concat(util.TARGETS).join(', ')}).`);
    const target = util.runTarget(wanted);
    if (target !== wanted) this.out.appendLine(`[debug] a ${wanted} program doesn't run on ${util.hostName()}: debugging it for ${target}`);
    const missing = util.klcMissing(cfg.get('klcPath'));
    if (missing) return this.fail(missing);
    const klc = util.klcPath(cfg.get('klcPath'));
    const port = Number(config.port || cfg.get('debug.port') || 1234);
    const args = (Array.isArray(config.args) ? config.args : cfg.get('runArgs', [])).map((a) => util.substituteVars(String(a), ctx));

    if (!vscode.extensions.getExtension(LLDB_DAP_EXTENSION)) {
      return this.fail(`debugging needs the "LLDB DAP" extension (${LLDB_DAP_EXTENSION}); install it (with Remote-SSH: on the remote host).`);
    }
    // For KlaussCPU build first: without its checkouts both clang and lldb-dap
    // are missing, and klc's message says what to do about it.
    const out = util.buildOutput(program, target);
    const make = () => {
      this.stopAll(); // servers from an earlier session would hold the port
      return this.build(klc, program, target, out, !!config.checked);
    };
    const klauss = target !== util.hostTarget();
    if (klauss && !(await make())) return undefined;
    const dap = await this.findLldbDap(cfg.get('lldbDapPath'), klc, target);
    if (!dap.found) {
      return this.fail(dap.from === 'xcrun'
        ? 'cannot find lldb-dap, which comes with Xcode 16 or later and its command-line tools: install one (`xcode-select --install`) or choose it (`xcode-select -p` says which is used), or set kl.lldbDapPath.'
        : `cannot find lldb-dap ("${dap.path}"); set kl.lldbDapPath (the klausscpu-llvm build's lldb-dap knows KlaussCPU).`);
    }
    this.out.appendLine(`[debug] lldb-dap: ${dap.path} (${dap.from})`);

    if (!klauss && !(await make())) return undefined;
    if (token && token.isCancellationRequested) return undefined;

    // Everything not ours passes through to lldb-dap (sourceMap, preLaunchTask, ...).
    const result = Object.assign({}, config);
    for (const k of ['program', 'target', 'args', 'port', 'board', 'checked']) delete result[k];
    result.type = 'lldb-dap';
    result.name = config.name || 'Kl: debug';
    result.debugAdapterExecutable = dap.path;
    result.stopOnEntry = !!config.stopOnEntry;
    result.initCommands = (Array.isArray(config.initCommands) ? config.initCommands : []).slice();
    const formatters = path.join(this.context.extensionPath, 'lldb', 'kl_lldb.py');
    if (fs.existsSync(formatters)) result.initCommands.unshift('command script import ' + util.lldbQuote(formatters));

    if (target === util.hostTarget()) {
      if (util.onMac() && !fs.existsSync(util.dsymFile(out))) {
        this.out.appendLine(`[debug] no ${path.basename(out)}.dSYM beside the program: it has no line numbers for lldb (is dsymutil there? \`xcrun -f dsymutil\`)`);
      }
      result.request = 'launch';
      result.program = out;
      result.args = args;
      result.cwd = config.cwd || path.dirname(program);
      return result;
    }

    const id = `kl-${process.pid}-${this.nextId++}`;
    result.request = 'attach';
    result.klServerId = id;
    let started;
    if (target === 'klausscpu-none') {
      const emu = util.toolPath(cfg.get('klaussccPath'), klc, 'klausscc/target/release/klausscc', 'klausscc');
      if (!emu.found) return this.fail(`cannot find klausscc ("${emu.path}"); set kl.klaussccPath.`);
      const board = !!config.board;
      // board: the real board over JTAG (checked on the board, 2026-11-24), as
      // klausscpu-runtime debug/board-gdbserver.sh: the flash image has the debugger
      // built in (reload it with openFPGALoader -r so the boot loader has the UART);
      // needs a klausscc built with --features board; -s loads the ELF over the UART
      // halted at its entry.
      const emuArgs = ['--input', out, '--gdbserver', String(port)].concat(board ? ['--board', '-s'] : []);
      started = await this.startServer(id, board ? 'Kl: board (JTAG)' : 'Kl: emulator', emu.path, emuArgs,
        KLAUSSCC_READY, board ? READY_TIMEOUT_MS.jtag : READY_TIMEOUT_MS.emulator, true);
      result.attachCommands = ['target create ' + util.lldbQuote(out), 'gdb-remote ' + port];
    } else {
      // klausscpu-linux: copy it to the board and serve it with lldb-server.
      const host = cfg.get('board.host');
      const key = util.expandHome(cfg.get('board.sshKey') || '');
      const sshOpts = (key ? ['-i', key] : []).concat(['-o', 'BatchMode=yes']);
      const remote = util.remotePath(cfg.get('board.remoteDir'), out);
      const scp = await runProcess('scp', ['-q'].concat(sshOpts, [out, host + ':' + remote]), {}, this.out);
      if (scp.code !== 0) return this.fail(`copying ${path.basename(out)} to ${host}:${remote} failed; see the Kl output.`);
      const serve = [cfg.get('board.lldbServer') || 'lldb-server', 'gdbserver', '0.0.0.0:' + port, remote].concat(args);
      // ssh runs the command with the board's default PATH, which has no
      // /usr/local/bin (where lldb-server is installed).
      const remoteCmd = 'PATH="$PATH:/usr/local/bin" && chmod +x ' + util.shQuote(remote) + ' && exec ' + serve.map(util.shQuote).join(' ');
      // -tt: a pty on the board, so lldb-server's output isn't block-buffered
      // and it gets SIGHUP when the connection closes.
      started = await this.startServer(id, 'Kl: board lldb-server', 'ssh', ['-tt'].concat(sshOpts, [host, remoteCmd]),
        LLDB_SERVER_READY, READY_TIMEOUT_MS.linux, false);
      // lldb-server prints its version just before it listens: give it a moment.
      if (started) await new Promise((resolve) => setTimeout(resolve, 500));
      result.initCommands.push('platform select remote-linux');
      result.attachCommands = ['target create ' + util.lldbQuote(out), `gdb-remote ${util.hostOf(host)}:${port}`];
    }
    if (!started) return undefined;
    return result;
  }

  // The lldb-dap for TARGET -> util.toolPath's {path, found, from}. For a
  // Mac's own programs: the setting, else the one of the chosen Xcode or
  // command-line tools (`xcrun -f`; its debugserver is the one macOS lets
  // debug), else PATH's. Else (KlaussCPU, the PC) klausscpu-llvm's before PATH's.
  async findLldbDap(setting, klc, target) {
    if (setting || target !== 'arm64-macos') return util.toolPath(setting, klc, 'klausscpu-llvm/build/bin/lldb-dap', 'lldb-dap');
    const r = await runProcess('/usr/bin/xcrun', ['-f', 'lldb-dap'], {}, this.out);
    const xcode = r.code === 0 && util.xcrunPath(r.output);
    const p = xcode || util.which('lldb-dap');
    return { path: p || 'lldb-dap', found: !!p, from: p && !xcode ? 'PATH' : 'xcrun' };
  }

  // klc build -g; the errors go to the output, the Problems view and a notification.
  async build(klc, file, target, out, checked) {
    try { fs.mkdirSync(path.dirname(out), { recursive: true }); } catch (e) { /* klc says */ }
    this.buildDiagnostics.clear();
    // C files and libraries (`kl.buildArgs`), relative to the file's folder.
    const extra = vscode.workspace.getConfiguration('kl', vscode.Uri.file(file)).get('buildArgs', []).map(String);
    const args = ['build', '-g', file, '--target', target, '-o', out].concat(checked ? ['--checked'] : [], extra);
    const r = await runProcess(klc, args, { cwd: path.dirname(file) }, this.out);
    if (r.code === 0) return true;
    if (r.code === null) return this.fail(`cannot run klc ("${klc}"): ${util.spawnError(klc, r.error)}. Set kl.klcPath.`) || false;
    // A Mac (or PC) without KlaussCPU's toolchain: klc's first line says it
    // (build.kl: the board's Linux on a Mac, on the PC, then bare metal).
    const noClang = /^klc: (there is no KlaussCPU clang at .*|can't run .*klausscpu-clang: No such file or directory|.* is missing) *(\((?:os error|bare metal needs) .*)?$/m.exec(r.output);
    if (noClang) {
      return this.fail(`cannot build for ${target}: ${noClang[1]}. Put the klausscpu-runtime and klausscpu-llvm checkouts beside kl's, or choose ${util.hostTarget()} (${util.hostName()}) as the target.`) || false;
    }
    const byFile = new Map();
    for (const d of util.parseDiagnostics(r.output)) {
      const f = path.resolve(path.dirname(file), d.file);
      const pos = new vscode.Position(Math.max(0, d.line - 1), Math.max(0, d.column - 1));
      const sev = d.severity === 'error' ? vscode.DiagnosticSeverity.Error
        : d.severity === 'warning' ? vscode.DiagnosticSeverity.Warning : vscode.DiagnosticSeverity.Information;
      const diag = new vscode.Diagnostic(new vscode.Range(pos, pos), d.message, sev);
      diag.source = 'klc build';
      if (!byFile.has(f)) byFile.set(f, []);
      byFile.get(f).push(diag);
    }
    for (const [f, diags] of byFile) this.buildDiagnostics.set(vscode.Uri.file(f), diags);
    this.fail(`the build for ${target} failed; see the Kl output and the Problems view.`);
    return false;
  }

  // Start a server and wait until it says it is listening. -> true/false.
  startServer(id, name, cmd, args, ready, timeoutMs, cooked) {
    this.out.appendLine('$ ' + [cmd].concat(args).map(util.shQuote).join(' '));
    return new Promise((resolve) => {
      let child;
      try {
        child = cp.spawn(cmd, args, { stdio: ['pipe', 'pipe', 'pipe'] });
      } catch (e) {
        resolve(this.fail(`cannot start ${cmd}: ${e.message}`) || false);
        return;
      }
      const { terminal, print } = serverTerminal(name, child, cooked);
      terminal.show(true);
      this.terminals.push(terminal);
      const server = { child, terminal, timer: null };
      this.servers.set(id, server);
      let seen = '';
      let waiting = true;
      const done = (ok, why) => {
        if (!waiting) return;
        waiting = false;
        clearTimeout(readyTimer);
        if (ok) {
          // Killed if no debug session with this id starts.
          server.timer = setTimeout(() => this.stopServer(id), START_TIMEOUT_MS);
          resolve(true);
        } else {
          this.stopServer(id);
          resolve(this.fail(`${name}: ${why}; see the "${name}" terminal and the Kl output.`) || false);
        }
      };
      const readyTimer = setTimeout(() => done(false, `no ready message in ${timeoutMs / 1000} s`), timeoutMs);
      const take = (d) => {
        const s = d.toString();
        print(s);
        if (waiting) {
          seen = (seen + s).slice(-4096);
          if (ready.test(seen)) done(true);
        }
      };
      child.stdout.on('data', take);
      child.stderr.on('data', take);
      child.stdin.on('error', () => { /* it has gone */ });
      child.on('error', (e) => { this.out.appendLine(`${cmd}: ${e.message}`); done(false, e.message); });
      child.on('exit', (code, signal) => {
        print(`\n[${path.basename(cmd)} exited: ${signal || code}]\n`);
        done(false, `exited (${signal || code}) before it was ready`);
      });
    });
  }

  stopServer(id) {
    const server = id && this.servers.get(id);
    if (!server) return;
    this.servers.delete(id);
    if (server.timer) clearTimeout(server.timer);
    const c = server.child;
    if (c.exitCode === null && c.signalCode === null) {
      this.out.appendLine(`[debug] stopping server pid ${c.pid}`);
      try { c.kill(); } catch (e) { /* gone */ }
    }
  }

  // Stop every server and close the terminals of earlier sessions.
  stopAll() {
    for (const id of Array.from(this.servers.keys())) this.stopServer(id);
    for (const t of this.terminals) t.dispose();
    this.terminals = [];
  }
}

module.exports = { KlDebug, runProcess, KLAUSSCC_READY, LLDB_SERVER_READY };
