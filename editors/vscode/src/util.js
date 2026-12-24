'use strict';
// Helpers without the vscode API: settings-independent path finding, quoting,
// variable substitution and klc's diagnostics parser.

const fs = require('fs');
const path = require('path');
const os = require('os');

const TARGETS = ['x86_64-linux', 'arm64-macos', 'klausscpu-linux', 'klausscpu-none'];

// kl.target's default, also accepted in a task's or launch configuration's
// `target`: this machine for checking, running, testing and debugging, and the
// board's Linux for Build, as plain `klc build` (SELF_HOSTING_PLAN §157.3).
const AUTO = 'auto';
const BUILD_TARGET = 'klausscpu-linux';

// Whether the extension runs on a Mac. It runs where the files are: with
// Remote-SSH from a Mac to the PC, this is the PC (Linux).
function onMac() {
  return process.platform === 'darwin';
}

// klc's target for the machine the extension runs on. Every Mac is
// arm64-macos, whatever process.arch says (x64 is VS Code's Intel build under
// Rosetta; klc has no target for a real Intel Mac).
function hostTarget() {
  return onMac() ? 'arm64-macos' : 'x86_64-linux';
}

// The machine the extension runs on, in words.
function hostName() {
  return onMac() ? 'this Mac' : 'this PC';
}

// The target a setting means for checking, running, testing and debugging.
function resolveTarget(setting) {
  return !setting || setting === AUTO ? hostTarget() : setting;
}

// The target a setting means for Build.
function buildTarget(setting) {
  return !setting || setting === AUTO ? BUILD_TARGET : setting;
}

// Where a program for TARGET runs: the other kind of computer's target (a
// launch.json written on the PC, opened on a Mac) means this machine.
function runTarget(target) {
  return target === 'x86_64-linux' || target === 'arm64-macos' ? hostTarget() : target;
}

function expandHome(p) {
  if (typeof p !== 'string') return p;
  if (p === '~') return os.homedir();
  if (p.startsWith('~/')) return path.join(os.homedir(), p.slice(2));
  return p;
}

function isExecutable(p) {
  try {
    fs.accessSync(p, fs.constants.X_OK);
    return fs.statSync(p).isFile();
  } catch (e) {
    return false;
  }
}

// The full path of a command: itself when it contains a '/', else the first
// executable of that name on PATH.
function which(cmd) {
  if (!cmd) return undefined;
  if (cmd.includes('/')) return isExecutable(cmd) ? cmd : undefined;
  for (const dir of (process.env.PATH || '').split(path.delimiter)) {
    if (!dir) continue;
    const p = path.join(dir, cmd);
    if (isExecutable(p)) return p;
  }
  return undefined;
}

// The kl checkout a klc lives in, when it is <kl>/build/klc (the Kl klc that
// bootstrap/build.sh installs; <kl>/lib/prelude.kl must be there, as klc
// itself asks).
function klCheckout(klc) {
  const found = which(klc);
  if (!found) return undefined;
  let real;
  try {
    real = fs.realpathSync(found);
  } catch (e) {
    return undefined;
  }
  if (path.basename(path.dirname(real)) !== 'build') return undefined;
  const kl = path.dirname(path.dirname(real));
  return fs.existsSync(path.join(kl, 'lib', 'prelude.kl')) ? kl : undefined;
}

// Why a Kl klc (<kl>/build/klc) is stale, if it is: its BUILD-INFO's `sources`
// aren't the checkout's klk/*.kl, lib/*.kl and runtime/klrt.c (it embeds its
// library, so after an edit of lib/ it still has the old one: the SH6h
// review's m1). The digest is bootstrap/sources_digest.py's. undefined when
// it isn't stale or can't tell (no BUILD-INFO, no crypto module).
function staleBuild(klc) {
  try {
    const found = which(klc);
    if (!found) return undefined;
    const real = fs.realpathSync(found);
    if (path.basename(path.dirname(real)) !== 'build') return undefined;
    const kl = klCheckout(real);
    if (!kl) return undefined;
    const info = String(fs.readFileSync(path.join(path.dirname(real), 'BUILD-INFO'), 'utf8'));
    const line = info.split('\n').find((l) => l.startsWith('sources '));
    if (!line) return undefined;
    const built = line.slice(8).trim();
    const crypto = require('crypto');
    if (!crypto || !crypto.createHash) return undefined;
    const names = [];
    for (const d of ['klk', 'lib']) {
      for (const f of fs.readdirSync(path.join(kl, d))) if (f.endsWith('.kl')) names.push(d + '/' + f);
    }
    names.sort();
    names.push('runtime/klrt.c');
    const h = crypto.createHash('sha256');
    for (const n of names) {
      const b = fs.readFileSync(path.join(kl, n));
      const size = typeof b === 'string' ? Buffer.byteLength(b) : b.length;
      h.update(Buffer.from(`${n} ${size}\n`));
      h.update(typeof b === 'string' ? Buffer.from(b) : b);
    }
    const now = h.digest('hex').slice(0, 32);
    if (now === built) return undefined;
    return `${real} was built from other sources than ${kl}'s (BUILD-INFO's sources ${built}, the tree's ${now}): ` +
      'klk/, lib/ or runtime/klrt.c changed since, and klc embeds its library; rebuild it with bootstrap/build.sh';
  } catch (e) {
    return undefined;
  }
}

// A tool in a checkout next to the kl checkout (e.g.
// 'klausscpu-llvm/build/bin/lldb-dap'), when it is there.
function siblingTool(klc, rel) {
  const kl = klCheckout(klc);
  if (!kl) return undefined;
  const p = path.join(path.dirname(kl), rel);
  return isExecutable(p) ? p : undefined;
}

// A tool's command: the setting when it is set, else the sibling checkout's
// build, else the name itself (found on PATH when it runs). `found` says
// whether it exists.
function toolPath(setting, klc, rel, name) {
  if (setting) {
    const p = expandHome(setting);
    return { path: p, found: !!which(p), from: 'setting' };
  }
  const sib = siblingTool(klc, rel);
  if (sib) return { path: sib, found: true, from: 'sibling' };
  const onPath = which(name);
  return { path: onPath || name, found: !!onPath, from: 'PATH' };
}

// The klc to run and the files to watch for a rebuild: {path, watch}.
// With the default setting, `klc`, and no klc on PATH, it is the klc of the
// checkout the extension was installed from (install-vscode.sh writes it to
// kl-install.json). That klc (<kl>/build/klc, which bootstrap/build.sh
// replaces, with klc-tools beside it) is run and watched if it is executable.
// Otherwise (an explicit setting, a klc on PATH) only that one file is run
// and watched. A kl-install.json written before h2 can name the retired Rust
// klc, cargo's <kl>/target/release/klc or target/debug/klc (SELF_HOSTING_PLAN
// §85): then the choice has a `warning`, and <kl>/build/klc runs in its place
// when it is built (else the old one, still warned of).
function klcChoice(setting) {
  const p = expandHome(setting || 'klc');
  const plain = { path: p, watch: [which(p) || p] };
  if (p !== 'klc' || which('klc')) return plain;
  let info;
  try {
    info = JSON.parse(fs.readFileSync(process.env.KL_INSTALL_JSON || path.join(__dirname, '..', 'kl-install.json'), 'utf8'));
  } catch (e) { return plain; /* not installed by the script */ }
  if (!info || typeof info.klc !== 'string') return plain;
  const installed = info.klc;
  const rust = /^(.*)\/target\/(release|debug)\/klc$/.exec(installed);
  if (rust) {
    const built = path.join(rust[1], 'build', 'klc');
    const warning = `kl-install.json names ${installed}, the retired Rust klc (cargo's, before h2): ` +
      'run bootstrap/build.sh and editors/install-vscode.sh again in that checkout, and delete target/release/klc and target/debug/klc';
    if (isExecutable(built)) return { path: built, watch: [built], warning: warning + `; running ${built}` };
    if (isExecutable(installed)) return { path: installed, watch: [installed], warning };
    return Object.assign(plain, { warning });
  }
  if (isExecutable(installed)) return { path: installed, watch: [installed] };
  return plain;
}

// The klc to run (see klcChoice).
function klcPath(setting) {
  return klcChoice(setting).path;
}

// Why klcChoice's klc can't run, if it is missing: a message that says where it
// was looked for and what to do. undefined when it is there (or can't tell).
function klcMissing(setting) {
  const choice = klcChoice(setting);
  if (which(choice.path)) return undefined;
  const wanted = expandHome(setting || 'klc');
  // A relative path is the workspace's or the file's folder's: can't tell here.
  if (wanted.includes('/') && !path.isAbsolute(wanted)) return undefined;
  const how = `${onMac() ? 'on this Mac, build it' : 'build it'} with bootstrap/build.sh in a kl checkout, then run editors/install-vscode.sh there or set kl.klcPath to its build/klc`;
  if (wanted !== 'klc') {
    let there = false;
    try { there = fs.existsSync(wanted); } catch (e) { /* no */ }
    const why = there ? 'is not an executable file' : wanted.includes('/') ? 'does not exist' : 'is not on PATH';
    return `cannot find klc: kl.klcPath is ${wanted}, which ${why} on ${hostName()}. Correct it (in a Remote-SSH window, in the settings' Remote tab), or ${how}.`;
  }
  let installed;
  try {
    installed = JSON.parse(fs.readFileSync(process.env.KL_INSTALL_JSON || path.join(__dirname, '..', 'kl-install.json'), 'utf8')).klc;
  } catch (e) { /* not installed by the script */ }
  const also = typeof installed === 'string' ? `, and ${installed} (recorded when the extension was installed) is not there` : '';
  return `cannot find klc: there is none on PATH${also}. To get one, ${how}.`;
}

// Why running CMD failed with E, where Node's words don't say it: a program
// for another kind of machine.
function spawnError(cmd, e) {
  if (e && (e.code === 'ENOEXEC' || e.code === 'EBADARCH' || e.errno === -8 || e.errno === -86)) {
    return `${cmd} is not a program for ${hostName()} (built on another machine?)`;
  }
  return (e && e.message) || 'it did not start';
}

// The debug information clang leaves beside a -g program on a Mac (dsymutil's
// bundle; lldb finds it there by itself).
function dsymFile(program) {
  return path.join(program + '.dSYM', 'Contents', 'Resources', 'DWARF', path.basename(program));
}

// The path `xcrun -f` printed, among its warnings, if it is a program.
function xcrunPath(output) {
  return String(output).split(/\r?\n/).map((l) => l.trim()).find((l) => l.startsWith('/') && isExecutable(l));
}

// Quote one word for a POSIX shell.
function shQuote(s) {
  s = String(s);
  if (/^[A-Za-z0-9_\/.,:=@%+-]+$/.test(s)) return s;
  return "'" + s.replace(/'/g, "'\\''") + "'";
}

// Quote one argument for lldb's command line.
function lldbQuote(s) {
  return '"' + String(s).replace(/\\/g, '\\\\').replace(/"/g, '\\"') + '"';
}

// The host part of an ssh destination: 'root@1.2.3.4' -> '1.2.3.4'.
function hostOf(dest) {
  const at = dest.lastIndexOf('@');
  return at >= 0 ? dest.slice(at + 1) : dest;
}

// Where a build of FILE for TARGET goes: <dir>/.kl-build/<target>/<name>,
// with .elf for bare metal.
function buildOutput(file, target) {
  const dir = path.join(path.dirname(file), '.kl-build', target);
  const base = path.basename(file, '.kl');
  return path.join(dir, target === 'klausscpu-none' ? base + '.elf' : base);
}

// The path on the board a program is copied to.
function remotePath(remoteDir, local) {
  const dir = (remoteDir || '/tmp').replace(/\/+$/, '') || '/';
  return (dir === '/' ? '' : dir) + '/' + path.basename(local);
}

// Substitute the common ${...} variables (VS Code substitutes the rest, if
// any, in the configuration we hand on). ctx: {file, workspaceFolder}.
function substituteVars(s, ctx) {
  if (typeof s !== 'string') return s;
  return s.replace(/\$\{([A-Za-z]+)(?::([^}]*))?\}/g, (whole, name, arg) => {
    const file = ctx.file || '';
    switch (name) {
      case 'file': return file || whole;
      case 'fileDirname': return file ? path.dirname(file) : whole;
      case 'fileBasename': return file ? path.basename(file) : whole;
      case 'fileExtname': return file ? path.extname(file) : whole;
      case 'fileBasenameNoExtension':
        return file ? path.basename(file, path.extname(file)) : whole;
      case 'workspaceFolder': return ctx.workspaceFolder || whole;
      case 'workspaceFolderBasename':
        return ctx.workspaceFolder ? path.basename(ctx.workspaceFolder) : whole;
      case 'userHome': return os.homedir();
      case 'env': return arg !== undefined ? (process.env[arg] || '') : whole;
      default: return whole;
    }
  });
}

const DIAG_RE = /^(.+?):(\d+):(\d+): (error|warning|note): (.*)$/;
const NOTE_RE = /^\s+= (note|help): (.*)$/;

// klc's diagnostics on stderr -> [{file, line, column (1-based), severity,
// message}]; the `  = note:` and `  = help:` lines join the message before
// them.
function parseDiagnostics(text) {
  const out = [];
  let cur = null;
  for (const line of String(text).split(/\r?\n/)) {
    const m = DIAG_RE.exec(line);
    if (m) {
      cur = { file: m[1], line: +m[2], column: +m[3], severity: m[4], message: m[5] };
      out.push(cur);
      continue;
    }
    const n = NOTE_RE.exec(line);
    if (n && cur) cur.message += '\n' + n[1] + ': ' + n[2];
  }
  return out;
}

// The `test fn`s of a Kl file's text (milestone P), for the "Run test"
// code lenses: [{name, line}] (line 0-based), outside comments.
function testFns(text) {
  const out = [];
  const lines = text.split('\n');
  let inBlock = 0;
  for (let i = 0; i < lines.length; i++) {
    let l = lines[i];
    if (inBlock) {
      const end = l.indexOf('*/');
      if (end < 0) continue;
      inBlock = 0;
      l = l.slice(end + 2);
    }
    const m = /^\s*test\s+fn\s+([A-Za-z_][A-Za-z0-9_]*)\s*\(/.exec(l);
    if (m) out.push({ name: m[1], line: i });
    if (/^\s*\/\*/.test(l) && !/\*\//.test(l)) inBlock = 1;
  }
  return out;
}

module.exports = {
  testFns,
  klcChoice,
  klcPath,
  klcMissing, spawnError, dsymFile, xcrunPath,
  TARGETS, AUTO, BUILD_TARGET, onMac, hostTarget, hostName, resolveTarget, buildTarget, runTarget,
  expandHome, isExecutable, which, klCheckout, staleBuild, siblingTool, toolPath,
  shQuote, lldbQuote, hostOf, buildOutput, remotePath, substituteVars,
  parseDiagnostics,
};
