// Node stand-ins on gjs (GLib/Gio), enough to load the Kl extension and let it
// spawn real processes: Buffer, path, fs, os, child_process, process.
// Usage: gjs e2e-shim.js <extension dir> <test file>
const ByteArray = imports.byteArray;
const GLib = imports.gi.GLib;
const Gio = imports.gi.Gio;
const enc = new TextEncoder(), dec = new TextDecoder('utf-8');
function readText(f) { return ByteArray.toString(GLib.file_get_contents(f)[1]); }

class Buffer extends Uint8Array {
  static alloc(n) { return new Buffer(n); }
  static from(s, e) {
    if (s instanceof Uint8Array) { const b = new Buffer(s.length); b.set(s); return b; }
    if (e === 'latin1') { const b = new Buffer(s.length); for (let i = 0; i < s.length; i++) b[i] = s.charCodeAt(i) & 255; return b; }
    const u = enc.encode(s); const b = new Buffer(u.length); b.set(u); return b;
  }
  static concat(list) { let n = 0; for (const x of list) n += x.length; const b = new Buffer(n); let o = 0; for (const x of list) { b.set(x, o); o += x.length; } return b; }
  static byteLength(s) { return enc.encode(s).length; }
  subarray(s, t) { const v = Uint8Array.prototype.subarray.call(this, s, t); const b = new Buffer(v.length); b.set(v); return b; }
  toString(e, s, t) {
    const v = Uint8Array.prototype.subarray.call(this, s || 0, t === undefined ? this.length : t);
    if (e === 'latin1' || e === 'ascii') { let r = ''; for (const c of v) r += String.fromCharCode(c); return r; }
    return dec.decode(v);
  }
  indexOf(x) {
    const n = typeof x === 'string' ? enc.encode(x) : x;
    outer: for (let i = 0; i + n.length <= this.length; i++) { for (let j = 0; j < n.length; j++) if (this[i + j] !== n[j]) continue outer; return i; }
    return -1;
  }
}
globalThis.Buffer = Buffer;
const env = {};
for (const k of GLib.listenv()) env[k] = GLib.getenv(k);
globalThis.process = { env, pid: 99999, platform: 'linux', arch: 'x64' };

function normalize(p) {
  const abs = p.startsWith('/'); const out = [];
  for (const s of p.split('/')) { if (!s || s === '.') continue; if (s === '..') { if (out.length && out[out.length - 1] !== '..') out.pop(); else if (!abs) out.push('..'); } else out.push(s); }
  return (abs ? '/' : '') + out.join('/') || (abs ? '/' : '.');
}
const path = {
  sep: '/', delimiter: ':', normalize,
  join: (...a) => normalize(a.filter((x) => x !== '').join('/')),
  isAbsolute: (p) => p.startsWith('/'),
  resolve: (...a) => { let r = GLib.get_current_dir(); for (const x of a) r = x.startsWith('/') ? x : r + '/' + x; return normalize(r); },
  dirname: (p) => { const i = p.replace(/\/+$/, '').lastIndexOf('/'); return i < 0 ? '.' : i === 0 ? '/' : p.slice(0, i); },
  basename: (p, ext) => { let b = p.replace(/\/+$/, ''); b = b.slice(b.lastIndexOf('/') + 1); if (ext && b.endsWith(ext) && b !== ext) b = b.slice(0, -ext.length); return b; },
  extname: (p) => { const b = path.basename(p); const i = b.lastIndexOf('.'); return i <= 0 ? '' : b.slice(i); },
};
const T = GLib.FileTest;
const fs = {
  constants: { X_OK: 1 },
  accessSync: (p) => { if (!GLib.file_test(p, T.IS_EXECUTABLE)) throw new Error('EACCES ' + p); },
  statSync: (p) => {
    if (!GLib.file_test(p, T.EXISTS)) throw new Error('ENOENT ' + p);
    const i = Gio.File.new_for_path(p).query_info('standard::size,time::modified,time::modified-usec,unix::inode', Gio.FileQueryInfoFlags.NONE, null);
    return {
      isFile: () => GLib.file_test(p, T.IS_REGULAR),
      size: i.get_size(),
      mtimeMs: i.get_attribute_uint64('time::modified') * 1000 + i.get_attribute_uint32('time::modified-usec') / 1000,
      ino: i.get_attribute_uint64('unix::inode'),
    };
  },
  existsSync: (p) => GLib.file_test(p, T.EXISTS),
  realpathSync: (p) => { const [ok, out] = GLib.spawn_sync(null, ['readlink', '-f', p], null, GLib.SpawnFlags.SEARCH_PATH, null); const r = dec.decode(out).trim(); if (!r) throw new Error('ENOENT'); return r; },
  readFileSync: (p) => { if (!GLib.file_test(p, T.EXISTS)) throw new Error('ENOENT ' + p); return readText(p); },
  mkdirSync: (p) => { GLib.mkdir_with_parents(p, 0o755); },
};
const os = { homedir: () => GLib.get_home_dir() };

function emitter() {
  const h = {};
  return {
    on(e, f) { (h[e] = h[e] || []).push(f); return this; },
    once(e, f) { const g = (...a) => { h[e] = h[e].filter((x) => x !== g); f(...a); }; return this.on(e, g); },
    emit(e, ...a) { for (const f of (h[e] || []).slice()) f(...a); },
  };
}
const spawned = [];
function spawn(cmd, args, opts) {
  const child = emitter();
  child.exitCode = null; child.signalCode = null;
  const F = Gio.SubprocessFlags;
  const launcher = new Gio.SubprocessLauncher({ flags: F.STDIN_PIPE | F.STDOUT_PIPE | F.STDERR_PIPE });
  if (opts && opts.cwd) launcher.set_cwd(opts.cwd);
  let proc;
  try {
    proc = launcher.spawnv([cmd].concat(args));
  } catch (e) {
    const err = new Error(String(e.message || e)); err.code = 'ENOENT';
    child.stdout = emitter(); child.stderr = emitter(); child.stdin = emitter();
    setTimeout(() => child.emit('error', err), 0);
    return child;
  }
  spawned.push(proc);
  child.pid = Number(proc.get_identifier());
  let pending = 3;
  const finish = () => { if (--pending === 0) child.emit('close', child.exitCode, child.signalCode); };
  const reader = (stream) => {
    const em = emitter(); let encoding = null;
    em.setEncoding = (e) => { encoding = e; };
    const step = () => stream.read_bytes_async(65536, GLib.PRIORITY_DEFAULT, null, (s, res) => {
      let bytes;
      try { bytes = s.read_bytes_finish(res); } catch (e) { finish(); return; }
      const data = bytes.get_data();
      if (!data || data.length === 0) { em.emit('end'); finish(); return; }
      const b = Buffer.from(data);
      em.emit('data', encoding ? b.toString('utf8') : b);
      step();
    });
    step();
    return em;
  };
  child.stdout = reader(proc.get_stdout_pipe());
  child.stderr = reader(proc.get_stderr_pipe());
  const sin = proc.get_stdin_pipe();
  child.stdin = emitter(); child.stdin.destroyed = false;
  child.stdin.write = (d) => { if (child.stdin.destroyed) return false; const u = typeof d === 'string' ? enc.encode(d) : d; try { sin.write_all(u, null); } catch (e) { child.stdin.emit('error', e); } return true; };
  child.stdin.end = () => { if (child.stdin.destroyed) return; child.stdin.destroyed = true; try { sin.close(null); } catch (e) { /* */ } };
  child.kill = () => { proc.send_signal(15); return true; };
  proc.wait_async(null, (p, res) => {
    try { p.wait_finish(res); } catch (e) { /* */ }
    if (p.get_if_signaled()) child.signalCode = 'SIGTERM'; else child.exitCode = p.get_exit_status();
    child.emit('exit', child.exitCode, child.signalCode);
    finish();
  });
  return child;
}
globalThis.__spawned = spawned;

const cache = {};
const stubs = { path, fs, os, child_process: { spawn } };
function load(file) {
  if (cache[file]) return cache[file].exports;
  const module = { exports: {} }; cache[file] = module;
  const req = (name) => {
    if (name === 'vscode') return globalThis.__vscode;
    if (stubs[name]) return stubs[name];
    if (name.startsWith('.')) { let f = normalize(path.dirname(file) + '/' + name); if (!f.endsWith('.js')) f += '.js'; return load(f); }
    throw new Error('no module ' + name);
  };
  new Function('require', 'module', 'exports', '__dirname', '__filename', readText(file))(req, module, module.exports, path.dirname(file), file);
  return module.exports;
}
globalThis.requireExt = (rel) => load(normalize(ARGV[0] + '/' + rel));
globalThis.EXT_DIR = ARGV[0];
let failures = 0, passes = 0;
globalThis.check = (name, ok, detail) => { if (ok) { passes++; print('ok    ' + name); } else { failures++; print('FAIL  ' + name + (detail ? '\n      ' + detail : '')); } };
globalThis.sleep = (ms) => new Promise((r) => setTimeout(r, ms));
globalThis.waitFor = async (f, ms, what) => { const t0 = Date.now(); while (!f()) { if (Date.now() - t0 > ms) throw new Error('timed out waiting for ' + what); await sleep(20); } };
const loop = new GLib.MainLoop(null, false);
let status = 0; // (exit() in a promise's callback, with the loop running, hangs gjs)
Promise.resolve().then(() => new (Object.getPrototypeOf(async function () {}).constructor)(readText(ARGV[1]))()).then(() => {
  print(`${passes} passed, ${failures} failed`);
  for (const p of spawned) { try { p.force_exit(); } catch (e) { /* */ } }
  if (failures) status = 1;
  loop.quit();
}, (e) => { print('ERROR ' + e + '\n' + e.stack); for (const p of spawned) { try { p.force_exit(); } catch (x) { /* */ } } status = 2; loop.quit(); });
loop.run();
if (status) imports.system.exit(status);
