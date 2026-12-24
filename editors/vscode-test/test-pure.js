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
__vfs['/fake/bin/klc'] = { exec: true, link: '/src/kl/build/klc' };
__vfs['/src/kl/build/klc'] = { exec: true };
__vfs['/src/klausscpu-llvm/build/bin/lldb-dap'] = { exec: true };
__vfs['/usr/bin/lldb-dap'] = { exec: true };
__vfs['/src/kl/lib/prelude.kl'] = { exec: false, text: 'x' };
check('klCheckout', [U.klCheckout('klc'), U.klCheckout('/src/kl/build/klc'), U.klCheckout('nope')], ['/src/kl', '/src/kl', undefined]);
check('klCheckout of a klc outside build/', U.klCheckout('/src/kl3/bin/klc'), undefined);
__vfs['/src/kl2/build/klc'] = { exec: true };
check('klCheckout of build/klc without lib/prelude.kl', U.klCheckout('/src/kl2/build/klc'), undefined);
__vfs['/src/kl2/lib/prelude.kl'] = { exec: false, text: 'x' };
check('klCheckout of build/klc (the Kl klc)', U.klCheckout('/src/kl2/build/klc'), '/src/kl2');
// a stale build/klc (BUILD-INFO's sources: bootstrap/sources_digest.py of these files)
__vfs['/src/kl2/klk/a.kl'] = { exec: false, text: 'fn main() {}\n' };
__vfs['/src/kl2/klk/notkl.txt'] = { exec: false, text: 'no' };
__vfs['/src/kl2/lib/b.kl'] = { exec: false, text: '\u00e9\n' };
__vfs['/src/kl2/runtime/klrt.c'] = { exec: false, text: 'int x;\n' };
check('staleBuild without BUILD-INFO', U.staleBuild('/src/kl2/build/klc'), undefined);
__vfs['/src/kl2/build/BUILD-INFO'] = { exec: false, text: 'commit x\nsources 69f654c26fef6b641a1caee71196d77f\n' };
check('staleBuild of a current build', U.staleBuild('/src/kl2/build/klc'), undefined);
__vfs['/src/kl2/lib/b.kl'] = { exec: false, text: '\u00e9\u00e9\n' };
check('staleBuild after an edit of lib/', /^\/src\/kl2\/build\/klc was built from other sources .*sources 69f654c26fef6b641a1caee71196d77f, the tree's [0-9a-f]{32}\): .*bootstrap\/build.sh$/.test(U.staleBuild('/src/kl2/build/klc') || ''), true);
check('staleBuild of a klc outside build/', U.staleBuild('/src/kl3/bin/klc'), undefined);
check('toolPath sibling', U.toolPath('', 'klc', 'klausscpu-llvm/build/bin/lldb-dap', 'lldb-dap'), { path: '/src/klausscpu-llvm/build/bin/lldb-dap', found: true, from: 'sibling' });
check('toolPath PATH', U.toolPath('', 'nope', 'klausscpu-llvm/build/bin/lldb-dap', 'lldb-dap'), { path: '/usr/bin/lldb-dap', found: true, from: 'PATH' });
check('toolPath none', U.toolPath('', 'klc', 'klausscc/target/release/klausscc', 'klausscc'), { path: 'klausscc', found: false, from: 'PATH' });
check('toolPath setting', U.toolPath('~/x/lldb-dap', 'klc', 'r', 'lldb-dap'), { path: '/home/u/x/lldb-dap', found: false, from: 'setting' });

// the klc choice: kl-install.json at <kl>/build/klc
const choose = (setting, installKlc, path) => {
  process.env.KL_INSTALL_JSON = '/ext/kl-install.json';
  process.env.PATH = path === undefined ? '/nobin' : path;
  __vfs['/ext/kl-install.json'] = { exec: false, text: JSON.stringify({ klc: installKlc }) };
  return U.klcChoice(setting);
};
__vfs['/x/klc'] = { exec: true, mtime: 1 };
check('klcChoice explicit setting', choose('/x/klc', '/k/build/klc'), { path: '/x/klc', watch: ['/x/klc'] });
check('klcChoice klc on PATH', choose('klc', '/k/build/klc', '/fake/bin'), { path: 'klc', watch: ['/fake/bin/klc'] });
check('klcChoice install klc missing', choose('klc', '/k/build/klc'), { path: 'klc', watch: ['klc'] });
__vfs['/k/build/klc'] = { exec: true, mtime: 1 };
check('klcChoice install says build/klc: it alone', choose('klc', '/k/build/klc'), { path: '/k/build/klc', watch: ['/k/build/klc'] });
__vfs['/other/klc'] = { exec: true, mtime: 1 };
check('klcChoice install elsewhere', choose('klc', '/other/klc'), { path: '/other/klc', watch: ['/other/klc'] });
// kl-install.json from before h2: the retired Rust klc under target/ (h2 review m2)
const rustWarn = (p) => `kl-install.json names ${p}, the retired Rust klc (cargo's, before h2): run bootstrap/build.sh and editors/install-vscode.sh again in that checkout, and delete target/release/klc and target/debug/klc`;
__vfs['/k/target/release/klc'] = { exec: true, mtime: 1 };
check('klcChoice install says target/release/klc, build/klc built: build/klc, warned', choose('klc', '/k/target/release/klc'),
  { path: '/k/build/klc', watch: ['/k/build/klc'], warning: rustWarn('/k/target/release/klc') + '; running /k/build/klc' });
__vfs['/r/target/debug/klc'] = { exec: true, mtime: 1 };
check('klcChoice install says target/debug/klc, no build/klc: it runs, warned', choose('klc', '/r/target/debug/klc'),
  { path: '/r/target/debug/klc', watch: ['/r/target/debug/klc'], warning: rustWarn('/r/target/debug/klc') });
check('klcChoice install says a missing target/release/klc: plain, warned', choose('klc', '/q/target/release/klc'),
  { path: 'klc', watch: ['klc'], warning: rustWarn('/q/target/release/klc') });
choose('klc', '/k/build/klc');
check('klcPath is the choice', U.klcPath('klc'), '/k/build/klc');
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
  // Quotes (milestones V-b, LT1, LT3a): the `chars` and `labels` rules in
  // the grammar's order, applied as TextMate does (at each position the
  // earliest match, the first rule on a tie): each `'name` gets the scope
  // of the capture or rule that covers it.
  const repo = grammar.repository;
  const quoteRules = [{ match: repo.chars.match, name: repo.chars.name }].concat(repo.labels.patterns);
  const scopes = (line) => {
    const out = [];
    let at = 0;
    while (at < line.length) {
      let best = null;
      for (const r of quoteRules) {
        const re = new RegExp(r.match, 'g');
        re.lastIndex = at;
        const m = re.exec(line);
        if (m && (!best || m.index < best.m.index)) best = { m, r };
      }
      if (!best) break;
      const { m, r } = best;
      if (r.captures) {
        let from = m.index;
        for (let k = 1; k < m.length; k++) {
          if (m[k] === undefined) continue;
          const i = line.indexOf(m[k], from);
          if (r.captures[k] && m[k].startsWith("'")) out.push([m[k], r.captures[k].name]);
          from = i + m[k].length;
        }
      } else {
        out.push([m[0], r.name]);
      }
      at = m.index + Math.max(m[0].length, 1);
    }
    return out;
  };
  const LT = 'storage.modifier.lifetime.kl', LB = 'entity.name.label.kl', CH = 'constant.character.kl';
  check("mark: struct Lexer<'a>", scopes("struct Lexer<'a> {"), [["'a", LT]]);
  check("mark: struct Window<'a, T>", scopes("struct Window<'a, T> {"), [["'a", LT]]);
  check("a character 'a'", scopes("let c = 'a';"), [["'a'", CH]]);
  check("characters '\\'' and 'x'", scopes("let q = '\\''; let x = 'x';"), [["'\\''", CH], ["'x'", CH]]);
  check("lifetimes: *'a const T, []'b T", scopes("fn f<'a, 'b: 'a>(x: *'a const i64, y: []'b i64)"), [["'a", LT], ["'b", LT], ["'a", LT], ["'a", LT], ["'b", LT]]);
  check("lifetime: str<'b>, 'static, '_", scopes("y: str<'b>, z: str<'static>, w: L<'_>"), [["'b", LT], ["'static", LT], ["'_", LT]]);
  check("lifetime: T: 'a + Ord, dyn Tr + 'static", scopes("fn g<'a, T: 'a + Ord>(b: box dyn Tr + 'static)"), [["'a", LT], ["'a", LT], ["'static", LT]]);
  check("labels: 'outer: for, break 'outer", scopes("'outer: for i in xs { break 'outer; }"), [["'outer", LB], ["'outer", LB]]);
  check("labels: continue 'a beside a lifetime 'a", scopes("fn f<'a>(x: str<'a>) { 'a: loop { continue 'a; } }"), [["'a", LT], ["'a", LT], ["'a", LB], ["'a", LB]]);
  check("labels: a labelled block, 'b: {", scopes("let v = 'b: { break 'b 5; };"), [["'b", LB], ["'b", LB]]);
  check("labels: while, a character beside", scopes("'w: while c != 'x' { break 'w; }"), [["'w", LB], ["'x'", CH], ["'w", LB]]);
  check("no label: 'b: 'a is a bound", scopes("fn h<'b: 'a>()"), [["'b", LT], ["'a", LT]]);
  check("break's keyword scope", (() => { const r = repo.labels.patterns[0]; return r.captures['1'].name; })(), 'keyword.control.kl');
  check("the semantic token scopes match the grammar's", (() => {
    const pkg = JSON.parse(readText(ARGV[0] + '/package.json'));
    const sc = pkg.contributes.semanticTokenScopes[0].scopes;
    return [sc.lifetime[0], sc.label[0], pkg.contributes.semanticTokenTypes[0].id];
  })(), [LT, LB, 'lifetime']);
  check("a quote isn't auto-closed (a lifetime's start)", JSON.parse(readText(ARGV[0] + '/language-configuration.json')).autoClosingPairs.some((p) => p.open === "'"), false);
  check("the client's legend is klc's", (() => { const L = requireExt('src/language.js'); return [L.TOKEN_TYPES, L.TOKEN_MODIFIERS]; })(), [['lifetime', 'label'], ['declaration', 'defaultLibrary']]);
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
  // `pub` before a field (PF2, SELF_HOSTING_PLAN §155)
  const pubs = rules.filter((r) => r.name === 'storage.modifier.kl' && r.match.startsWith('\\bpub'));
  const isPub = (line) => pubs.some((r) => new RegExp(r.match).test(line));
  check('pub before an item', isPub('pub fn f() {}'), true);
  check('pub before a field', isPub('    pub x: i64,'), true);
  check('pub before a field on the struct\'s line', isPub('struct A { pub from: i64, to: i64 }'), true);
  check('a field named pub', isPub('    pub: i64,'), false);
  check('a field whose name starts with pub', isPub('    public: i64,'), false);
  check('Drop and Formatter are types', rules.some((r) => r.name === 'support.type.kl' && new RegExp(r.match).test('Formatter') && new RegExp(r.match).test('Drop')), true);
}

return pending;
