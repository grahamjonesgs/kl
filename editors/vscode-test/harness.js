// A tiny CommonJS loader for gjs with Node stand-ins, to run the extension's
// pure helpers. Usage: gjs harness.js <extension dir> <test file>
const ByteArray = imports.byteArray;
const GLib = imports.gi.GLib;
function readText(f) { return ByteArray.toString(GLib.file_get_contents(f)[1]); }

// --- Buffer (only what lspConnection.js uses) ---
const enc = new TextEncoder(), dec = new TextDecoder('utf-8');
class Buffer extends Uint8Array {
  static alloc(n) { return new Buffer(n); }
  static from(s, e) {
    if (e === 'latin1') { const b = new Buffer(s.length); for (let i = 0; i < s.length; i++) b[i] = s.charCodeAt(i) & 255; return b; }
    const u = enc.encode(s); const b = new Buffer(u.length); b.set(u); return b;
  }
  static concat(list) { let n = 0; for (const x of list) n += x.length; const b = new Buffer(n); let o = 0; for (const x of list) { b.set(x, o); o += x.length; } return b; }
  static byteLength(s) { return enc.encode(s).length; }
  toString(e, s, t) {
    const v = this.subarray(s || 0, t === undefined ? this.length : t);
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
globalThis.process = { env: { PATH: '/fake/bin:/usr/bin' }, pid: 4242, platform: 'linux', arch: 'x64' };
globalThis.setTimeout = globalThis.setTimeout || ((f) => f());

// --- path (posix subset) ---
function normalize(p) {
  const abs = p.startsWith('/'); const out = [];
  for (const s of p.split('/')) { if (!s || s === '.') continue; if (s === '..') { if (out.length && out[out.length - 1] !== '..') out.pop(); else if (!abs) out.push('..'); } else out.push(s); }
  return (abs ? '/' : '') + out.join('/') || (abs ? '/' : '.');
}
const path = {
  sep: '/', delimiter: ':',
  normalize,
  join: (...a) => normalize(a.filter((x) => x !== '').join('/')),
  isAbsolute: (p) => p.startsWith('/'),
  resolve: (...a) => { let r = '/cwd'; for (const x of a) r = x.startsWith('/') ? x : r + '/' + x; return normalize(r); },
  dirname: (p) => { const i = p.replace(/\/+$/, '').lastIndexOf('/'); return i < 0 ? '.' : i === 0 ? '/' : p.slice(0, i); },
  basename: (p, ext) => { let b = p.replace(/\/+$/, ''); b = b.slice(b.lastIndexOf('/') + 1); if (ext && b.endsWith(ext) && b !== ext) b = b.slice(0, -ext.length); return b; },
  extname: (p) => { const b = path.basename(p); const i = b.lastIndexOf('.'); return i <= 0 ? '' : b.slice(i); },
};
// --- fs: a virtual file system {path: {exec, link}} ---
const vfs = {};
const fs = {
  constants: { X_OK: 1 },
  accessSync: (p) => { if (!vfs[normalize(p)] || !vfs[normalize(p)].exec) throw new Error('ENOENT ' + p); },
  statSync: (p) => { if (!vfs[normalize(p)]) throw new Error('ENOENT'); return { isFile: () => true, mtimeMs: vfs[normalize(p)].mtime }; },
  realpathSync: (p) => { const e = vfs[normalize(p)]; if (!e) throw new Error('ENOENT'); return e.link || normalize(p); },
  readFileSync: (p) => { const e = vfs[normalize(p)]; if (!e || e.text === undefined) throw new Error('ENOENT ' + p); return e.text; },
  existsSync: (p) => !!vfs[normalize(p)],
  readdirSync: (d) => {
    const pre = normalize(d) + '/', out = [];
    for (const k of Object.keys(vfs)) { const rest = k.startsWith(pre) ? k.slice(pre.length) : ''; if (rest && !rest.includes('/') && !out.includes(rest)) out.push(rest); }
    return out;
  },
  mkdirSync: () => {},
};
// --- crypto: sha256 only (util.staleBuild) ---
const crypto = {
  createHash: (alg) => {
    if (alg !== 'sha256') throw new Error('no hash ' + alg);
    const c = new GLib.Checksum(GLib.ChecksumType.SHA256);
    return { update(b) { c.update(b); return this; }, digest() { return c.get_string(); } };
  },
};
const os = { homedir: () => '/home/u' };
globalThis.__vfs = vfs;

const dir = ARGV[0];
const cache = {};
// child_process: only what a test puts in __cp (test-host.js).
globalThis.__cp = {};
const stubs = { path, fs, os, crypto, child_process: globalThis.__cp, vscode: globalThis.__vscode || {} };
function load(file) {
  if (cache[file]) return cache[file].exports;
  const module = { exports: {} }; cache[file] = module;
  const req = (name) => {
    if (name === 'vscode') return globalThis.__vscode;
    if (stubs[name]) return stubs[name];
    if (name.startsWith('.')) { let f = normalize(path.dirname(file) + '/' + name); if (!f.endsWith('.js')) f += '.js'; return load(f); }
    return {}; // not used by the code under test
  };
  new Function('require', 'module', 'exports', '__dirname', '__filename', readText(file))(req, module, module.exports, path.dirname(file), file);
  return module.exports;
}
let failures = 0, passes = 0;
globalThis.check = (name, got, want) => {
  const g = JSON.stringify(got), w = JSON.stringify(want);
  if (g === w) passes++; else { failures++; print('FAIL ' + name + '\n  got:  ' + g + '\n  want: ' + w); }
};
globalThis.requireExt = (rel) => load(normalize(dir + '/' + rel));
globalThis.readText = readText;
globalThis.Buffer = Buffer;
const loop = new GLib.MainLoop(null, false);
let status = 0; // (exit() in a promise's callback, with the loop running, hangs gjs)
Promise.resolve(new Function(readText(ARGV[1]))()).then(() => {
  print(`${passes} passed, ${failures} failed`);
  if (failures) status = 1;
  loop.quit();
}, (e) => { print('ERROR ' + e + '\n' + e.stack); status = 2; loop.quit(); });
loop.run();
if (status) imports.system.exit(status);
