'use strict';
// Helpers without the vscode API: settings-independent path finding, quoting,
// variable substitution and klc's diagnostics parser.

const fs = require('fs');
const path = require('path');
const os = require('os');

const TARGETS = ['x86_64-linux', 'klausscpu-linux', 'klausscpu-none'];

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
// bootstrap/build.sh installs, 0.16.0; <kl>/lib/prelude.kl must be there, as
// klc itself asks) or <kl>/target/<profile>/klc (the Rust klc, klc-rust).
function klCheckout(klc) {
  const found = which(klc);
  if (!found) return undefined;
  let real;
  try {
    real = fs.realpathSync(found);
  } catch (e) {
    return undefined;
  }
  if (path.basename(path.dirname(real)) === 'build') {
    const kl = path.dirname(path.dirname(real));
    return fs.existsSync(path.join(kl, 'lib', 'prelude.kl')) ? kl : undefined;
  }
  const targetDir = path.dirname(path.dirname(real));
  if (path.basename(targetDir) !== 'target') return undefined;
  return path.dirname(targetDir);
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
// kl-install.json). When that is <kl>/build/klc (the Kl klc, 0.16.0), it is
// run and watched (bootstrap/build.sh replaces it, with klc-tools beside it).
// When that is <kl>/target/<release|debug>/klc (the Rust klc), both
// profiles count: the one that exists and has the newer mtime is chosen, and
// both are watched (so a debug-only `cargo build` is noticed). Otherwise
// (an explicit setting, a klc on PATH, any other kl-install.json) only that
// one file is run and watched.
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
  const profileDir = path.dirname(installed);
  const targetDir = path.dirname(profileDir);
  if (path.basename(installed) === 'klc' && path.basename(targetDir) === 'target' &&
      ['release', 'debug'].includes(path.basename(profileDir))) {
    const files = ['release', 'debug'].map((prof) => path.join(targetDir, prof, 'klc'));
    let best, bestTime = -Infinity;
    for (const f of files) {
      if (!isExecutable(f)) continue;
      let t;
      try { t = fs.statSync(f).mtimeMs; } catch (e) { continue; }
      if (t === undefined) t = 0;
      if (t > bestTime) { best = f; bestTime = t; }  // a tie keeps release
    }
    if (best) return { path: best, watch: files };
  }
  if (isExecutable(installed)) return { path: installed, watch: [installed] };
  return plain;
}

// The klc to run (see klcChoice).
function klcPath(setting) {
  return klcChoice(setting).path;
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
  TARGETS, expandHome, isExecutable, which, klCheckout, staleBuild, siblingTool, toolPath,
  shQuote, lldbQuote, hostOf, buildOutput, remotePath, substituteVars,
  parseDiagnostics,
};
