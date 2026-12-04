// ---- framing ----
const L = requireExt('src/lspConnection.js');
const msgs = [], errs = [];
function reader() { msgs.length = 0; errs.length = 0; return new L.MessageReader((m) => msgs.push(m), (e) => errs.push(e.message)); }
const m1 = { jsonrpc: '2.0', id: 1, result: { value: 'héllo → 😀 ü' } };
const m2 = { jsonrpc: '2.0', method: 'x', params: { s: '日本語' } };
const e1 = L.encodeMessage(m1), e2 = L.encodeMessage(m2);
check('header length is bytes', e1.toString('latin1', 0, 20).startsWith('Content-Length: ' + (e1.length - e1.indexOf('\r\n\r\n') - 4)), true);
let r = reader(); r.push(e1); check('one message', msgs, [m1]);
// byte at a time
r = reader(); const both = Buffer.concat([e1, e2]);
for (let i = 0; i < both.length; i++) r.push(both.subarray(i, i + 1));
check('byte by byte', msgs, [m1, m2]); check('no errors', errs, []);
// every split point
let allOk = true;
for (let k = 1; k < both.length; k++) { r = reader(); r.push(both.subarray(0, k)); r.push(both.subarray(k)); if (JSON.stringify(msgs) !== JSON.stringify([m1, m2])) { allOk = false; print('split ' + k); } }
check('every split point', allOk, true);
// two and a half in one chunk, then the rest
r = reader(); const three = Buffer.concat([e1, e2, e1]); r.push(three.subarray(0, e1.length + e2.length + 10)); check('2.5 chunk', msgs.length, 2); r.push(three.subarray(e1.length + e2.length + 10)); check('rest', msgs, [m1, m2, m1]);
// other headers, case
r = reader(); const body = Buffer.from('{"jsonrpc":"2.0","method":"y"}');
r.push(Buffer.concat([Buffer.from('content-length: ' + body.length + '\r\nContent-Type: application/vscode-jsonrpc; charset=utf-8\r\n\r\n', 'latin1'), body]));
check('headers', msgs, [{ jsonrpc: '2.0', method: 'y' }]);
// bad JSON then good
r = reader(); const badBody = Buffer.from('{oops');
r.push(Buffer.concat([Buffer.from('Content-Length: 5\r\n\r\n', 'latin1'), badBody, e2]));
check('bad json skipped', [msgs, errs.length], [[m2], 1]);
// missing Content-Length
r = reader(); r.push(Buffer.concat([Buffer.from('X: 1\r\n\r\n', 'latin1'), e2])); check('no length', [msgs, errs.length], [[m2], 1]);

// ---- Connection ----
function fakeStream() { const h = {}; return { on: (ev, f) => { h[ev] = f; }, emit: (ev, x) => h[ev](x) }; }
const written = [];
const outStream = { write: (b) => { const rr = new L.MessageReader((m) => written.push(m), () => {}); rr.push(b); } };
const inp = fakeStream();
const notes = [];
const conn = new L.Connection(inp, outStream, {
  onNotification: (m, p) => notes.push([m, p]),
  onRequest: (m, p) => { if (m === 'workspace/configuration') return [{ target: 't' }]; throw new L.ResponseError(L.METHOD_NOT_FOUND, 'unsupported ' + m); },
  onError: (e) => notes.push(['error', e.message]),
});
let got = null, failed = null;
conn.request('textDocument/hover', { a: 1 }).then((x) => { got = x; });
check('request written', written[0], { jsonrpc: '2.0', id: 1, method: 'textDocument/hover', params: { a: 1 } });
inp.emit('data', L.encodeMessage({ jsonrpc: '2.0', id: 1, result: { contents: 'x' } }));
conn.request('bad', null).then(() => {}, (e) => { failed = e; });
inp.emit('data', L.encodeMessage({ jsonrpc: '2.0', id: 2, error: { code: -32602, message: 'no' } }));
inp.emit('data', L.encodeMessage({ jsonrpc: '2.0', method: 'window/logMessage', params: { type: 3, message: 'hi' } }));
inp.emit('data', L.encodeMessage({ jsonrpc: '2.0', id: 77, method: 'client/unknown', params: {} }));
inp.emit('data', L.encodeMessage({ jsonrpc: '2.0', id: 'c', method: 'workspace/configuration', params: { items: [{ section: 'kl' }] } }));
// cancellation
let cancelCb = null; const disposed = [];
const token = { isCancellationRequested: false, onCancellationRequested: (f) => { cancelCb = f; return { dispose: () => disposed.push(1) }; } };
let cancelled = 'pending';
conn.request('slow', {}, token).then((x) => { cancelled = x; });
cancelCb();
let closedErr = null;
const ticks = () => Promise.resolve().then(() => 0).then(() => 0).then(() => 0);
const done = async () => {
  await ticks();
  conn.request('never', {}).then(() => {}, (e) => { closedErr = e.message; });
  conn.close('gone');
  await ticks();
  check('result', got, { contents: 'x' });
  check('error code', failed && [failed.code, failed.message], [-32602, 'bad: no']);
  check('notification', notes, [['window/logMessage', { type: 3, message: 'hi' }]]);
  const replies = written.filter((w) => w.id === 77 || w.id === 'c');
  check('server request replies', replies, [{ jsonrpc: '2.0', id: 77, error: { code: -32601, message: 'unsupported client/unknown' } }, { jsonrpc: '2.0', id: 'c', result: [{ target: 't' }] }]);
  check('cancel', [cancelled, disposed.length, written.some((w) => w.method === '$/cancelRequest' && w.params.id === 3)], [null, 1, true]);
  check('close rejects', closedErr, 'gone');
  check('write after close', conn.write({}), false);
};
const pending = done();

// ---- util ----
const U = requireExt('src/util.js');
check('shQuote plain', U.shQuote('/tmp/a-b_c.kl'), '/tmp/a-b_c.kl');
check('shQuote space', U.shQuote('a b'), "'a b'");
check('shQuote quote', U.shQuote("it's"), "'it'\\''s'");
check('shQuote empty', U.shQuote(''), "''");
check('lldbQuote', U.lldbQuote('/a b/"x"\\y'), '"/a b/\\"x\\"\\\\y"');
check('hostOf', [U.hostOf('root@192.168.68.59'), U.hostOf('board'), U.hostOf('a@b@c')], ['192.168.68.59', 'board', 'c']);
check('buildOutput', [U.buildOutput('/p/x/prog.kl', 'x86_64-linux'), U.buildOutput('/p/x/prog.kl', 'klausscpu-none')], ['/p/x/.kl-build/x86_64-linux/prog', '/p/x/.kl-build/klausscpu-none/prog.elf']);
check('remotePath', [U.remotePath('/tmp', '/a/b/prog'), U.remotePath('/tmp/', '/a/prog'), U.remotePath('', '/a/prog'), U.remotePath('/', '/a/prog')], ['/tmp/prog', '/tmp/prog', '/tmp/prog', '/prog']);
check('expandHome', [U.expandHome('~'), U.expandHome('~/.ssh/k'), U.expandHome('/x/~')], ['/home/u', '/home/u/.ssh/k', '/x/~']);
const ctx = { file: '/w/src/main.kl', workspaceFolder: '/w' };
check('substituteVars', ['${file}', '${fileDirname}/x', '${fileBasenameNoExtension}', '${workspaceFolder}/a', '${env:PATH}', '${input:foo}', '${userHome}'].map((s) => U.substituteVars(s, ctx)),
  ['/w/src/main.kl', '/w/src/x', 'main', '/w/a', '/fake/bin:/usr/bin', '${input:foo}', '/home/u']);
check('substituteVars no file', U.substituteVars('${file}', {}), '${file}');
const stderr = [
  '/w/a.kl:3:5: error: unknown name `foo`',
  '   |',
  ' 3 | let x = foo;',
  '   |         ^^^',
  '  = note: did you mean `for`?',
  '  = help: rename it',
  '/w/a.kl:1:1: warning: unused',
  '/w/b.kl:10:2: note: defined here',
  '2 errors found',
].join('\n');
check('parseDiagnostics', U.parseDiagnostics(stderr), [
  { file: '/w/a.kl', line: 3, column: 5, severity: 'error', message: 'unknown name `foo`\nnote: did you mean `for`?\nhelp: rename it' },
  { file: '/w/a.kl', line: 1, column: 1, severity: 'warning', message: 'unused' },
  { file: '/w/b.kl', line: 10, column: 2, severity: 'note', message: 'defined here' },
]);
// test fns for the code lenses (milestone P)
check('testFns', U.testFns('fn a() {}\ntest fn one() {\n}\n  test  fn two_2() -> Result<(), E> {}\n// test fn no() {}\n/* \ntest fn hidden() {}\n*/\nlet test = 1;\ntest fn(x)\n'), [{ name: 'one', line: 1 }, { name: 'two_2', line: 3 }]);
// tool finding with a virtual fs
__vfs['/fake/bin/klc'] = { exec: true, link: '/src/kl/target/release/klc' };
__vfs['/src/kl/target/release/klc'] = { exec: true };
__vfs['/src/klausscpu-llvm/build/bin/lldb-dap'] = { exec: true };
__vfs['/usr/bin/lldb-dap'] = { exec: true };
check('klCheckout', [U.klCheckout('klc'), U.klCheckout('/src/kl/target/release/klc'), U.klCheckout('nope')], ['/src/kl', '/src/kl', undefined]);
check('toolPath sibling', U.toolPath('', 'klc', 'klausscpu-llvm/build/bin/lldb-dap', 'lldb-dap'), { path: '/src/klausscpu-llvm/build/bin/lldb-dap', found: true, from: 'sibling' });
check('toolPath PATH', U.toolPath('', 'nope', 'klausscpu-llvm/build/bin/lldb-dap', 'lldb-dap'), { path: '/usr/bin/lldb-dap', found: true, from: 'PATH' });
check('toolPath none', U.toolPath('', 'klc', 'klausscc/target/release/klausscc', 'klausscc'), { path: 'klausscc', found: false, from: 'PATH' });
check('toolPath setting', U.toolPath('~/x/lldb-dap', 'klc', 'r', 'lldb-dap'), { path: '/home/u/x/lldb-dap', found: false, from: 'setting' });

// the klc choice: kl-install.json at the newer of target/release|debug/klc
const choose = (setting, installKlc, path) => {
  process.env.KL_INSTALL_JSON = '/ext/kl-install.json';
  process.env.PATH = path === undefined ? '/nobin' : path;
  __vfs['/ext/kl-install.json'] = { exec: false, text: JSON.stringify({ klc: installKlc }) };
  return U.klcChoice(setting);
};
const REL = '/k/target/release/klc', DBG = '/k/target/debug/klc';
const mk = (rel, dbg) => {
  delete __vfs[REL]; delete __vfs[DBG];
  if (rel !== undefined) __vfs[REL] = { exec: true, mtime: rel };
  if (dbg !== undefined) __vfs[DBG] = { exec: true, mtime: dbg };
};
mk(200, 100); check('klcChoice release newer', choose('klc', REL), { path: REL, watch: [REL, DBG] });
mk(100, 200); check('klcChoice debug newer', choose('klc', REL), { path: DBG, watch: [REL, DBG] });
check('klcChoice debug newer, install says debug', choose('', DBG), { path: DBG, watch: [REL, DBG] });
mk(undefined, 100); check('klcChoice only debug exists', choose('klc', REL), { path: DBG, watch: [REL, DBG] });
mk(100, undefined); check('klcChoice only release exists', choose('klc', DBG), { path: REL, watch: [REL, DBG] });
mk(undefined, undefined); check('klcChoice neither exists', choose('klc', REL), { path: 'klc', watch: ['klc'] });
mk(100, 200); check('klcChoice explicit setting', choose('/x/klc', REL), { path: '/x/klc', watch: ['/x/klc'] });
check('klcChoice klc on PATH', choose('klc', REL, '/fake/bin'), { path: 'klc', watch: ['/fake/bin/klc'] });
__vfs['/other/klc'] = { exec: true, mtime: 1 };
check('klcChoice install elsewhere', choose('klc', '/other/klc'), { path: '/other/klc', watch: ['/other/klc'] });
__vfs['/k/target/profile/klc'] = { exec: true, mtime: 1 };
check('klcChoice other profile dir', choose('klc', '/k/target/profile/klc'), { path: '/k/target/profile/klc', watch: ['/k/target/profile/klc'] });
check('klcPath is the choice', (mk(100, 200), choose('klc', REL), U.klcPath('klc')), DBG);
delete process.env.KL_INSTALL_JSON; process.env.PATH = '/fake/bin:/usr/bin';

// ---- the grammar: a call with written type arguments (U's review, M7) ----
{
  const grammar = JSON.parse(readText(ARGV[0] + '/syntaxes/kl.tmLanguage.json'));
  const rules = [];
  (function walk(x) { if (Array.isArray(x)) x.forEach(walk); else if (x && typeof x === 'object') { if (x.match) rules.push(x); Object.values(x).forEach(walk); } })(grammar);
  const call = new RegExp(rules.find((r) => r.name === 'entity.name.function.call.kl').match);
  const dotCall = new RegExp(rules.find((r) => r.captures && r.captures['2'] && r.captures['2'].name === 'entity.name.function.kl' && /call after a dot/.test(r.comment || '')).match);
  const word = (re, text) => { const m = re.exec(text); return m && (m[2] || m[0]); };
  check('call: f(x)', word(call, 'f(x)'), 'f');
  check('call: max.<i64>(1, 2)', word(call, 'max.<i64>(1, 2)'), 'max');
  check('call: util.max.<Pair<i64, u8>>(a)', word(call, 'max.<Pair<i64, u8>>(a)'), 'max');
  check('no call: a < b', word(call, 'let c = a < b;'), null);
  check('dot call: s.map_a.<String>(f)', word(dotCall, '.map_a.<String>(f)'), 'map_a');
  check('dot call: x.y(1)', word(dotCall, '.y(1)'), 'y');
  check('no dot call: x.y', word(dotCall, '.y + 1'), null);
  // the view mark (milestone V-b): `'a` in a struct's generics is a label's
  // token; a character literal isn't
  const label = new RegExp(rules.find((r) => r.name === 'entity.name.label.kl').match);
  check("mark: struct Lexer<'a>", (label.exec("struct Lexer<'a> {") || [])[0], "'a");
  check("mark: struct Window<'a, T>", (label.exec("struct Window<'a, T> {") || [])[0], "'a");
  check("no mark: a character 'a'", label.exec("let c = 'a';"), null);
  // named lifetimes (milestone LT1): the same rule, in a signature's types
  check("lifetime: *'a const T", (label.exec("fn f<'a>(x: *'a const i64)") || [])[0], "'a");
  check("lifetime: str<'b>", (label.exec("y: str<'b>") || [])[0], "'b");
  check("lifetime: 'static", (label.exec("x: str<'static>") || [])[0], "'static");
  // traits (milestone W): trait Name, and the prelude's trait names as types
  const traitRule = new RegExp(rules.find((r) => r.captures && r.captures['1'] && r.captures['1'].name === 'storage.type.trait.kl').match);
  const m1 = traitRule.exec('trait Shape: Display {');
  check('trait Shape: keyword and name', m1 && [m1[1], m1[2]].join(' '), 'trait Shape');
  check('no trait word: let trait = 1', traitRule.exec('let trait = 1;'), null);
  check('no trait word: for trait in 0..3 (review T22)', traitRule.exec('for trait in 0..3 {'), null);
  check('no trait word: trait as u8 (review T22)', traitRule.exec('let x = trait as u8;'), null);
  check('pub trait: pub is a modifier (review T22)', rules.some((r) => r.name === 'storage.modifier.kl' && new RegExp(r.match).test('pub trait Shape {')), true);
  check('derive is an attribute name', rules.some((r) => r.name === 'entity.name.function.attribute.kl' && /derive/.test(r.match)), true);
  check('impl Shape for i64: impl, name', (() => { const m = new RegExp(rules.find((r) => r.captures && r.captures['1'] && r.captures['1'].name === 'storage.type.impl.kl').match).exec('impl Shape for i64 {'); return m && m[2]; })(), 'Shape');
  // where (milestone I; the tools review's T19): before a predicate or at a
  // line's end, not a variable's
  const whereRule = new RegExp(rules.find((r) => r.captures && r.captures['1'] && r.captures['1'].name === 'keyword.other.where.kl').match);
  const isWhere = (text) => { const m = whereRule.exec(text); return !!(m && m[1] === 'where'); };
  check('where after a signature', isWhere('fn f<T>(x: T) -> T where T: Copy {'), true);
  check('where after an impl header', isWhere('impl Tr for V where T: Copy {'), true);
  check('where on a line of its own', isWhere('where'), true);
  check('where before a predicate on its line', isWhere('    where T: ops.Add<Output = T>,'), true);
  check('where before a projection', isWhere('where Self.Item: Ord'), true);
  check('where at the end of a header', isWhere('fn e<T>(x: T) -> T where'), true);
  check('no where: where += 1', isWhere('where += 1;'), false);
  check('no where: where[0] = 2', isWhere('where[0] = 2;'), false);
  check('no where: let where = 1', isWhere('let where = 1;'), false);
  check('no where: for where in xs', isWhere('for where in xs {'), false);
  check('no where: where as u8', isWhere('let b = where as u8 < 50;'), false);
  check('no where: s.where', isWhere('let a = s.where;'), false);
  check('where before a qualified type', isWhere('fn f<T>(x: T) -> i64 where <T as Tr>.Item: Copy {'), true);
  check('where before an array type', isWhere('fn h<T>(x: T) -> i64 where [4]T: Copy {'), true);
  check('where before a pointer type', isWhere('fn k<T>(x: T) -> i64 where *const T: Copy {'), true);
  check('no where: where < x', isWhere('let b = where < x;'), false);
  check('no where: where * y', isWhere('let b = where * y;'), false);
  check('Drop and Formatter are types', rules.some((r) => r.name === 'support.type.kl' && new RegExp(r.match).test('Formatter') && new RegExp(r.match).test('Drop')), true);
}

return pending;
