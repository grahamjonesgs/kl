// End-to-end test of the extension without VS Code (run.sh): activate it
// with a stub of the vscode API on gjs (e2e-shim.js gives it Node's
// child_process, fs and path), with the real klc lsp, klc builds, klausscc
// and lldb-dap; call its providers, commands and debug resolution as VS Code
// would, and drive lldb-dap over DAP with the configurations it makes
// (dap_kl.py).
// The kl checkout (editors/vscode is the extension) and a scratch directory.
const KL = EXT_DIR.replace(/\/editors\/vscode\/?$/, '');
const TMP = imports.gi.GLib.getenv('KL_E2E_TMP') || imports.gi.GLib.get_tmp_dir();
const HERE = KL + '/editors/vscode-test';
// The klc under test: the Kl klc bootstrap/build.sh installs (build/klc, with klc-tools beside
// it), or KL_E2E_KLC (the Rust klc, target/debug/klc, for comparison).
const KLC = imports.gi.GLib.getenv('KL_E2E_KLC') || KL + '/build/klc';
// (No lints: tests/lsp/sample.kl has some on purpose, and the checks here are of the errors.)
const settings = { 'kl.target': 'x86_64-linux', 'kl.klcPath': KLC, 'kl.debug.port': 0, 'kl.lint': false };
const providers = {};
const collections = {};
const messages = [];
const terminals = [];
const tasks = [];
const disposable = { dispose() {} };
const ev = () => () => disposable;
const listeners = {};
const on = (name) => (f) => { (listeners[name] = listeners[name] || []).push(f); return disposable; };
class Position { constructor(l, c) { this.line = l; this.character = c; } }
class Range {
  constructor(a, b, c, d) { if (a instanceof Position) { this.start = a; this.end = b; } else { this.start = new Position(a, b); this.end = new Position(c, d); } }
  contains(r) { const le = (x, y) => x.line < y.line || (x.line === y.line && x.character <= y.character); return le(this.start, r.start) && le(r.end, this.end); }
}
class Uri {
  constructor(s) { this.s = s; this.scheme = s.split(':')[0]; this.fsPath = s.startsWith('file://') ? decodeURIComponent(s.slice(7)) : undefined; }
  static parse(s) { return new Uri(s); }
  static file(p) { return new Uri('file://' + encodeURI(p)); }
  toString() { return this.s; }
}
class MarkdownString {
  constructor(v) { this.value = v || ''; }
  appendMarkdown(s) { this.value += s; return this; }
  appendText(s) { this.value += s; return this; }
  appendCodeblock(s, l) { this.value += '```' + (l || '') + '\n' + s + '\n```\n'; return this; }
}
const vscode = {
  Position, Range, Uri, MarkdownString,
  Location: class { constructor(uri, range) { this.uri = uri; this.range = range; } },
  Hover: class { constructor(c, r) { this.contents = c; this.range = r; } },
  Diagnostic: class { constructor(r, m, s) { this.range = r; this.message = m; this.severity = s; } },
  DiagnosticRelatedInformation: class { constructor(l, m) { this.location = l; this.message = m; } },
  DiagnosticSeverity: { Error: 0, Warning: 1, Information: 2, Hint: 3 },
  DiagnosticTag: { Unnecessary: 1, Deprecated: 2 },
  CompletionItem: class { constructor(l, k) { this.label = l; this.kind = k; } },
  CompletionList: class { constructor(items, inc) { this.items = items; this.isIncomplete = inc; } },
  SnippetString: class { constructor(v) { this.value = v; } },
  DocumentSymbol: class { constructor(n, d, k, r, s) { this.name = n; this.detail = d; this.kind = k; this.range = r; this.selectionRange = s; this.children = []; } },
  SymbolInformation: class { constructor(n, k, c, l) { this.name = n; this.kind = k; this.location = l; } },
  CodeLens: class { constructor(r, c) { this.range = r; this.command = c; } },
  TextEdit: class { constructor(r, t) { this.range = r; this.newText = t; } },
  WorkspaceEdit: class { constructor() { this.list = []; } replace(uri, range, newText) { this.list.push({ uri, range, newText }); } renameFile(from, to) { this.list.push({ from, to }); } },
  SignatureHelp: class { constructor() { this.signatures = []; this.activeSignature = 0; this.activeParameter = 0; } },
  SignatureInformation: class { constructor(label, doc) { this.label = label; this.documentation = doc; this.parameters = []; } },
  ParameterInformation: class { constructor(label, doc) { this.label = label; this.documentation = doc; } },
  CodeAction: class { constructor(title, kind) { this.title = title; this.kind = kind; } },
  CodeActionKind: { QuickFix: 'quickfix' },
  SemanticTokensLegend: class { constructor(t, m) { this.tokenTypes = t; this.tokenModifiers = m; } },
  SemanticTokens: class { constructor(data) { this.data = data; } },
  SymbolKind: { Variable: 12 },
  StatusBarAlignment: { Left: 1 },
  ConfigurationTarget: { Global: 1, Workspace: 2 },
  TaskGroup: { Build: 'build' },
  TaskRevealKind: { Always: 1 }, TaskPanelKind: { Dedicated: 2 }, TaskScope: { Workspace: 2 },
  ProcessExecution: class { constructor(c, a, o) { this.process = c; this.args = a; this.options = o; } },
  Task: class { constructor(d, s, n, src, e, m) { this.definition = d; this.scope = s; this.name = n; this.execution = e; this.problemMatchers = m; } },
  EventEmitter: class { constructor() { this.l = []; this.event = (f) => { this.l.push(f); return disposable; }; } fire(x) { for (const f of this.l) f(x); } },
  DebugConfigurationProviderTriggerKind: { Initial: 1, Dynamic: 2 },
  extensions: { getExtension: (id) => id === 'llvm-vs-code-extensions.lldb-dap' ? { id } : undefined },
  workspace: {
    workspaceFolders: undefined,
    textDocuments: [],
    getConfiguration: (sec) => ({ get: (k, d) => { const v = settings[(sec ? sec + '.' : '') + k]; return v === undefined ? d : v; }, update: async (k, v) => { settings[sec + '.' + k] = v; for (const f of listeners.config || []) f({ affectsConfiguration: (s) => s === sec + '.' + k }); } }),
    getWorkspaceFolder: () => undefined,
    onDidOpenTextDocument: on('open'), onDidChangeTextDocument: on('change'), onDidSaveTextDocument: on('save'), onDidCloseTextDocument: on('close'),
    onDidChangeConfiguration: on('config'),
    onWillRenameFiles: on('willRename'),
  },
  languages: {
    createDiagnosticCollection: (name) => { const m = new Map(); const c = { name, set: (u, d) => m.set(u.toString(), d), get: (u) => m.get(u.toString()), delete: (u) => m.delete(u.toString()), clear: () => m.clear(), dispose() {}, map: m }; collections[name] = c; return c; },
    registerHoverProvider: (sel, p) => { providers.hover = p; return disposable; },
    registerDefinitionProvider: (sel, p) => { providers.definition = p; return disposable; },
    registerReferenceProvider: (sel, p) => { providers.references = p; return disposable; },
    registerImplementationProvider: (sel, p) => { providers.implementation = p; return disposable; },
    registerCompletionItemProvider: (sel, p, ...trig) => { providers.completion = p; providers.trigger = trig; return disposable; },
    registerDocumentSymbolProvider: (sel, p) => { providers.symbols = p; return disposable; },
    registerWorkspaceSymbolProvider: (p) => { providers.workspaceSymbols = p; return disposable; },
    registerCodeLensProvider: (sel, p) => { providers.lenses = p; return disposable; },
    registerDocumentFormattingEditProvider: (sel, p) => { providers.format = p; return disposable; },
    registerDocumentRangeFormattingEditProvider: (sel, p) => { providers.formatRange = p; return disposable; },
    registerRenameProvider: (sel, p) => { providers.rename = p; return disposable; },
    registerSignatureHelpProvider: (sel, p, meta) => { providers.signature = p; providers.signatureMeta = meta; return disposable; },
    registerCodeActionsProvider: (sel, p, meta) => { providers.codeActions = p; providers.codeActionsMeta = meta; return disposable; },
    registerDocumentSemanticTokensProvider: (sel, p, legend) => { providers.tokens = p; providers.tokensLegend = legend; return disposable; },
  },
  window: {
    activeTextEditor: undefined,
    createOutputChannel: () => ({ appendLine: (s) => messages.push(s), append: (s) => messages.push(s), show() {}, dispose() {} }),
    createStatusBarItem: () => ({ show() { this.shown = true; }, hide() { this.shown = false; }, dispose() {} }),
    showErrorMessage: async (m) => { messages.push('ERROR: ' + m); }, showWarningMessage: async (m) => { messages.push('WARN: ' + m); }, showInformationMessage: async () => {},
    showQuickPick: async (items) => items.find((i) => i.label === 'klausscpu-linux'),
    onDidChangeActiveTextEditor: on('editor'),
    createTerminal: (o) => { const t = { name: o.name, out: '', dispose() {}, show() {} }; if (o.pty) { o.pty.onDidWrite((s) => { t.out += s; }); o.pty.open(); } terminals.push(t); return t; },
  },
  commands: { registerCommand: (n, f) => { providers['cmd:' + n] = f; return disposable; }, executeCommand: async () => {} },
  tasks: { registerTaskProvider: (t, p) => { providers.taskProvider = p; return disposable; }, executeTask: async (t) => { tasks.push(t); } },
  debug: {
    registerDebugConfigurationProvider: (t, p, k) => { if (!k) providers.debug = p; return disposable; },
    onDidStartDebugSession: on('dstart'), onDidTerminateDebugSession: on('dend'),
    startDebugging: async (f, c) => { providers.started = c; return true; },
  },
};
globalThis.__vscode = vscode;

function doc(path, text) {
  return { uri: Uri.file(path), languageId: 'kl', version: 1, getText: () => text, isDirty: false, isUntitled: false, save: async () => true, fileName: path };
}
const sample = KL + '/tests/lsp/sample.kl';
const sampleText = imports.byteArray.toString(imports.gi.GLib.file_get_contents(sample)[1]);
const d = doc(sample, sampleText);
vscode.workspace.textDocuments.push(d);
vscode.window.activeTextEditor = { document: d };
const tok = { isCancellationRequested: false, onCancellationRequested: () => disposable };
function posOf(text, pat, delta) { const off = text.indexOf(pat) + delta; const before = text.slice(0, off); const line = before.split('\n').length - 1; return new Position(line, off - before.lastIndexOf('\n') - 1); }

const ext = requireExt('extension.js');
const context = { subscriptions: [], extensionPath: EXT_DIR, extension: { packageJSON: { version: '0.2.7' } } };
ext.activate(context);
check('activate registered the providers', providers.hover && providers.definition && providers.implementation && providers.references && providers.completion && providers.symbols && providers.debug && providers.taskProvider && providers.format && providers.formatRange && providers.rename && providers.signature && providers.codeActions, Object.keys(providers).join(' '));
check('completion triggers on .', JSON.stringify(providers.trigger) === '["."]');

// The server starts and the open document's diagnostics arrive.
await waitFor(() => collections.kl && collections.kl.map.has(d.uri.toString()), 10000, 'diagnostics');
check('diagnostics of a good file: none', collections.kl.get(d.uri).length === 0, JSON.stringify(collections.kl.get(d.uri)));

const h = await providers.hover.provideHover(d, posOf(sampleText, 'Board.leds', 7), tok);
check('hover on a register', h && h.contents.value.includes('reg Board.leds : RW u16') && h.range.start.line === 17, h && JSON.stringify(h));
const def = await providers.definition.provideDefinition(d, posOf(sampleText, 'scale(&origin', 2), tok);
check('definition', def && def.uri.toString() === d.uri.toString() && def.range.start.line === 10, JSON.stringify(def));
const refs = await providers.references.provideReferences(d, posOf(sampleText, 'origin = ', 1), { includeDeclaration: true }, tok);
check('references', refs && refs.length === 2, JSON.stringify(refs));
const syms = await providers.symbols.provideDocumentSymbols(d, tok);
check('symbols', syms && syms.map((s) => s.name).join(',') === 'Point,Mode,LIMIT,scale,main' && syms[0].children.length === 2 && syms[0].kind === 22, syms && JSON.stringify(syms.map((s) => [s.name, s.kind])));

const wsyms = await providers.workspaceSymbols.provideWorkspaceSymbols('scale', tok);
check('workspace symbols', wsyms && wsyms.length === 1 && wsyms[0].name === 'scale' && wsyms[0].kind === 11 && wsyms[0].location.uri.toString() === d.uri.toString(), wsyms && JSON.stringify(wsyms.map((s) => [s.name, s.kind])));

// Typing: a change, then completion after '.' and the new diagnostics.
const typed = sampleText.replace('    let sw = Board.switches.sw3;\n', '    let sw = Board.switches.sw3;\n    origin.\n');
const d2 = Object.assign({}, d, { version: 2, getText: () => typed });
for (const f of listeners.change) f({ document: d2, contentChanges: [{}] });
await waitFor(() => (collections.kl.get(d.uri) || []).length > 0, 10000, 'diagnostics after a change');
const diag = collections.kl.get(d.uri)[0];
check('diagnostics after typing', diag.severity === 0 && diag.message.length > 0, JSON.stringify(diag));
const c = await providers.completion.provideCompletionItems(d2, posOf(typed, 'origin.\n', 7), tok, { triggerKind: 1, triggerCharacter: '.' });
// The fields, then the prelude's methods a struct has (milestone W's review).
check('completion after .', c && c.map((i) => i.label).join(',') === 'x,y,clone,eq,ne' && c[0].kind === 4 && c[0].detail === 'i32', JSON.stringify(c));
for (const f of listeners.change) f({ document: d, contentChanges: [{}] });
await waitFor(() => (collections.kl.get(d.uri) || []).length === 0, 10000, 'diagnostics cleared');
check('diagnostics cleared after undo', true);

// Format Document and Format Selection (milestone Z): the edits, applied,
// give what klc fmt gives; edits for an older version are dropped.
const applyEdits = (text, edits) => {
  const lines = text.split('\n');
  const off = (p) => lines.slice(0, p.line).reduce((n, l) => n + l.length + 1, 0) + p.character;
  const sorted = edits.slice().sort((a, b) => off(b.range.start) - off(a.range.start));
  for (const e of sorted) text = text.slice(0, off(e.range.start)) + e.newText + text.slice(off(e.range.end));
  return text;
};
const fmtPath = TMP + '/fmt.kl';
const fmtText = 'fn main()\n{\nlet x=1;   // one\n    print(x);\n  if x>0 {print(x);}\n    print(x);\n\n\n  let v=[1,2,\n  3];\n}\n';
const fmtWant = 'fn main() {\n    let x = 1; // one\n    print(x);\n    if x > 0 { print(x); }\n    print(x);\n\n    let v = [1, 2,\n        3];\n}\n';
imports.gi.GLib.file_set_contents(fmtPath, fmtText);
const df = doc(fmtPath, fmtText);
for (const f of listeners.open) f(df);
const opts = { tabSize: 4, insertSpaces: true };
const fe = await providers.format.provideDocumentFormattingEdits(df, opts, tok);
check('Format Document', fe && fe.length > 0 && applyEdits(fmtText, fe) === fmtWant, JSON.stringify(fe));
const fr = await providers.formatRange.provideDocumentRangeFormattingEdits(df, new Range(4, 0, 4, 5), opts, tok);
check('Format Selection: only its lines', fr && applyEdits(fmtText, fr) === fmtText.replace('  if x>0 {print(x);}', '    if x > 0 { print(x); }'), JSON.stringify(fr));
const dfOld = Object.assign({}, df);
let ver = 1;
Object.defineProperty(dfOld, 'version', { get: () => ver++ });
const stale = await providers.format.provideDocumentFormattingEdits(dfOld, opts, tok);
check('Format Document: edits for an older version dropped', stale === undefined, JSON.stringify(stale));
const run2 = imports.gi.GLib.spawn_sync(TMP, [KLC, 'fmt', '--check', fmtPath], null, 0, null);
check('klc fmt --check lists the file', imports.byteArray.toString(run2[1]), fmtPath + '\n');

// Rename (F2), signature help and quick fixes (milestone L).
const renPath = TMP + '/ren.kl';
const renText = 'fn add(a: i64, b: i64) -> i64 {\n    a + b\n}\n\nfn main() {\n    let total = add(1, 2);\n    let k = 1;\n    k = 2;\n    print(total, k);\n}\n';
imports.gi.GLib.file_set_contents(renPath, renText);
const dr = doc(renPath, renText);
for (const f of listeners.open) f(dr);
const pr = await providers.rename.prepareRename(dr, posOf(renText, 'total =', 1), tok);
check('prepareRename: the name and its range', pr && pr.placeholder === 'total' && pr.range.start.line === 5 && pr.range.start.character === 8 && pr.range.end.character === 13, JSON.stringify(pr));
const we = await providers.rename.provideRenameEdits(dr, posOf(renText, 'total =', 1), 'sum', tok);
const renamed = we && applyEdits(renText, we.list.filter((e) => e.uri.toString() === dr.uri.toString()));
check('rename: every use', renamed && renamed.includes('    let sum = add(1, 2);') && renamed.includes('print(sum, k);') && we.list.length === 2, JSON.stringify(we));
// The edit names each open document's version: one changed meanwhile
// (here, VS Code's copy is newer than the server's) drops the whole edit.
const drNewer = Object.assign({}, dr, { version: 7 });
vscode.workspace.textDocuments.push(drNewer);
let staleRename = null;
try {
  await providers.rename.provideRenameEdits(dr, posOf(renText, 'total =', 1), 'sum', tok);
} catch (e) {
  staleRename = e.message;
}
vscode.workspace.textDocuments.pop();
check('rename: an open document changed meanwhile: no edit', staleRename && staleRename.includes('ren.kl changed while renaming'), String(staleRename));
let refusal = null;
try {
  await providers.rename.provideRenameEdits(dr, posOf(renText, 'print(', 1), 'show', tok);
} catch (e) {
  refusal = e.message;
}
check('rename: a refusal shows why', refusal && refusal.includes('`print` is built into Kl'), String(refusal));
let noName = null;
try {
  await providers.rename.prepareRename(dr, posOf(renText, 'let total', 1), tok);
} catch (e) {
  noName = e.message;
}
check('prepareRename: not on a name', noName && noName.includes('no name here'), String(noName));
// A module renamed (0.19.0): F2 gives the edits, then the file's rename; the
// explorer's rename asks for the edits alone; a refusal there is a message.
{
  imports.gi.GLib.mkdir_with_parents(TMP + '/mods/geo', 0o755);
  const put = (p, t) => imports.gi.GLib.file_set_contents(TMP + '/mods/' + p, t);
  const useText = 'use geo.shapes;\n\nfn main() {\n    print(shapes.area(2));\n}\n';
  put('geo/shapes.kl', 'pub fn area(n: i64) -> i64 {\n    n * n\n}\n');
  put('main.kl', useText);
  const um = doc(TMP + '/mods/main.kl', useText);
  for (const f of listeners.open) f(um);
  const at = posOf(useText, 'shapes.area', 1);
  const mp = await providers.rename.prepareRename(um, at, tok);
  check('rename a module: prepareRename', mp && mp.placeholder === 'shapes', JSON.stringify(mp));
  const me = await providers.rename.provideRenameEdits(um, at, 'forms', tok);
  const last = me && me.list[me.list.length - 1];
  const text = me && applyEdits(useText, me.list.filter((e) => e.range));
  check('rename a module: the edits, then the file', text === useText.replace(/shapes/g, 'forms') && last.from.toString().endsWith('/mods/geo/shapes.kl') && last.to.toString().endsWith('/mods/geo/forms.kl'), JSON.stringify(me));
  const ask = async (from, to) => {
    let got;
    for (const f of listeners.willRename) f({ files: [{ oldUri: Uri.file(TMP + '/mods/' + from), newUri: Uri.file(TMP + '/mods/' + to) }], token: tok, waitUntil: (p) => { got = p; } });
    return got && await got;
  };
  const we2 = await ask('geo/shapes.kl', 'geo/forms.kl');
  check('a file renamed in the explorer: the edits', we2 && we2.list.every((e) => e.range) && applyEdits(useText, we2.list) === useText.replace(/shapes/g, 'forms'), JSON.stringify(we2));
  check('another file renamed: nothing asked', await ask('notes.txt', 'n.txt') === undefined);
  const before = messages.length;
  const we3 = await ask('geo/shapes.kl', 'geo/fmt.kl');
  check('a clash in the explorer: no edits, and a message', we3 && we3.list.length === 0 && messages.slice(before).some((m) => m.startsWith('WARN: ') && m.includes('klc has a library `fmt`')), JSON.stringify([we3, messages.slice(before)]));
  for (const f of listeners.close || []) f(um);
}
check('signature help triggers on ( and ,', JSON.stringify(providers.signatureMeta.triggerCharacters) === '["(",","]', JSON.stringify(providers.signatureMeta));
const sh = await providers.signature.provideSignatureHelp(dr, posOf(renText, 'add(1, 2)', 7), tok, { triggerKind: 2, triggerCharacter: ',', isRetrigger: false });
const sig0 = sh && sh.signatures[0];
check('signature help: the function and the active parameter', sig0 && sig0.label === 'fn add(a: i64, b: i64) -> i64' && sh.activeParameter === 1 && JSON.stringify(sig0.parameters.map((p) => p.label)) === '[[7,13],[15,21]]', JSON.stringify(sh));
await waitFor(() => (collections.kl.get(dr.uri) || []).length > 0, 10000, 'the rename document diagnostics');
const rd = collections.kl.get(dr.uri);
check('quick fixes: the light bulb kind', JSON.stringify(providers.codeActionsMeta.providedCodeActionKinds) === '["quickfix"]');
const acts = await providers.codeActions.provideCodeActions(dr, rd[0].range, { diagnostics: rd }, tok);
const fixed = acts && acts[0] && applyEdits(renText, acts[0].edit.list);
check('quick fixes: let to var', acts && acts.length === 1 && acts[0].title === 'declare `k` with `var`' && acts[0].kind === 'quickfix' && acts[0].isPreferred && acts[0].diagnostics.length === 1 && fixed.includes('    var k = 1;'), JSON.stringify(acts));
for (const f of listeners.close || []) f(dr);

// Lifetimes (milestone LT3a): semantic tokens with klc's legend, the
// hover's signature with elided lifetimes named, rename of a lifetime
// (not the label of the same name), the quick fix "name the lifetime".
{
  const ltPath = TMP + '/lifetimes.kl';
  const ltText = "fn pick<'a>(x: str<'a>, c: u8) -> str<'a> {\n    'a: loop {\n        break 'a;\n    }\n    let d = 'a';\n    x\n}\n\nfn src(x: str, y: *const i64) -> str {\n    x\n}\n\nfn bigger(a: *const i64, b: *const i64) -> *const i64 {\n    a\n}\n\nfn main() {\n    let n = 1;\n    print(pick(\"x\", 1), src(\"y\", &n));\n}\n";
  imports.gi.GLib.file_set_contents(ltPath, ltText);
  const lt = doc(ltPath, ltText);
  for (const f of listeners.open) f(lt);
  check('semantic tokens: the legend is klc\'s', providers.tokens && JSON.stringify(providers.tokensLegend.tokenTypes) === '["lifetime","label"]' && JSON.stringify(providers.tokensLegend.tokenModifiers) === '["declaration","defaultLibrary"]', JSON.stringify(providers.tokensLegend));
  const st = await providers.tokens.provideDocumentSemanticTokens(lt, tok);
  const data = st && Array.from(st.data);
  // `'a` declared, two uses, the label declared and used (a character isn't one).
  check('semantic tokens: lifetimes and labels', data && JSON.stringify(data.slice(0, 25)) === JSON.stringify([0, 8, 2, 0, 1, 0, 11, 2, 0, 0, 0, 19, 2, 0, 0, 1, 4, 2, 1, 1, 1, 14, 2, 1, 0]) && data.length === 25, JSON.stringify(data));
  const hv = await providers.hover.provideHover(lt, posOf(ltText, 'src("y"', 1), tok);
  check('hover: elided lifetimes named', hv && hv.contents.value.includes("fn src<'a, 'b>(x: str<'a>, y: *'b const i64) -> str<'a>"), hv && JSON.stringify(hv.contents));
  const lwe = await providers.rename.provideRenameEdits(lt, posOf(ltText, "pick<'a", 6), "'s", tok);
  const lren = lwe && applyEdits(ltText, lwe.list);
  check('rename: a lifetime, not the label', lren && lren.startsWith("fn pick<'s>(x: str<'s>, c: u8) -> str<'s> {\n    'a: loop {\n        break 'a;"), JSON.stringify(lwe));
  await waitFor(() => (collections.kl.get(lt.uri) || []).length > 0, 10000, 'the lifetimes document diagnostics');
  const ld = collections.kl.get(lt.uri);
  const lacts = await providers.codeActions.provideCodeActions(lt, ld[0].range, { diagnostics: ld }, tok);
  const lfixed = lacts && lacts[0] && applyEdits(ltText, lacts[0].edit.list);
  check('quick fix: name the lifetime', lfixed && lfixed.includes("fn bigger<'a>(a: *'a const i64, b: *'a const i64) -> *'a const i64 {"), JSON.stringify(lacts));
  for (const f of listeners.close || []) f(lt);
}

// LT2's tools (milestone LT3b): the hover of `v.iter()` shows the call's
// instance; the quick fixes "collect `String`s" (on a `partition`: a
// `collect` into a local `[dyn]str` compiles since LT2x) and `(*w).len`.
{
  const itPath = TMP + '/iters.kl';
  const itText = "fn main() {\n    var v: [dyn]i64 = [];\n    v.push(3);\n    var ws: [dyn]str = [];\n    ws.push(\"ab\");\n    let (long, short): ([dyn]str, [dyn]str) = ws.iter().copied().partition(|w| w.len > 1);\n    let n = ws.iter().filter(|w| w.len > 1).count();\n    print(v.iter().count(), long.len, short.len, n, \"\\n\");\n}\n";
  imports.gi.GLib.file_set_contents(itPath, itText);
  const it = doc(itPath, itText);
  for (const f of listeners.open) f(it);
  const ih = await providers.hover.provideHover(it, posOf(itText, 'iter().count', 1), tok);
  check('hover: the built-in\'s instance', ih && ih.contents.value.includes('xs.iter() -> iter.Iter<i64>'), ih && JSON.stringify(ih.contents));
  await waitFor(() => (collections.kl.get(it.uri) || []).length > 1, 10000, 'the iterators document diagnostics');
  const idg = collections.kl.get(it.uri);
  const iacts = [];
  for (const d of idg) {
    const a = await providers.codeActions.provideCodeActions(it, d.range, { diagnostics: [d] }, tok);
    for (const x of a || []) iacts.push(x);
  }
  const strs = iacts.find((x) => x.title.startsWith('collect `String`s'));
  const sfixed = strs && applyEdits(itText, strs.edit.list);
  check('quick fix: collect Strings', sfixed && sfixed.includes('let (long, short): ([dyn]String, [dyn]String) = ws.iter().copied().map(|s| format(s)).partition(|w| w.len > 1);'), JSON.stringify(iacts.map((x) => x.title)));
  const der = iacts.find((x) => x.title.startsWith('read through both views'));
  const dfixed = der && applyEdits(itText, der.edit.list);
  check('quick fix: (*w).len', dfixed && dfixed.includes('filter(|w| (*w).len > 1)'), JSON.stringify(iacts.map((x) => x.title)));
  for (const f of listeners.close || []) f(it);
}

// Traits (milestone W): Go to Implementation (Ctrl+F12) from a trait to
// its `impl`s, from a call to the `impl`'s method, from an `impl`'s method
// to the trait's declaration.
const trPath = TMP + '/traits.kl';
const trText = 'trait Shape {\n    fn area(self) -> i64;\n}\n\nstruct Sq { s: i64 }\n\nimpl Shape for Sq {\n    fn area(self) -> i64 { self.s * self.s }\n}\n\nstruct Re { w: i64, h: i64 }\n\nimpl Shape for Re {\n    fn area(self) -> i64 { self.w * self.h }\n}\n\nfn main() {\n    let q = Sq { s: 2 };\n    print(q.area(), Re { w: 1, h: 2 }.area());\n}\n';
imports.gi.GLib.file_set_contents(trPath, trText);
const trDoc = doc(trPath, trText);
for (const f of listeners.open) f(trDoc);
const impls = await providers.implementation.provideImplementation(trDoc, posOf(trText, 'trait Shape', 7), tok);
check('Go to Implementation: a trait\'s impls', impls && impls.length === 2 && impls[0].range.start.line === 6 && impls[1].range.start.line === 12 && impls[0].uri.toString() === trDoc.uri.toString(), JSON.stringify(impls));
const atCall = await providers.implementation.provideImplementation(trDoc, posOf(trText, 'q.area()', 3), tok);
check('Go to Implementation: at a call, the impl\'s method', atCall && atCall.length === 1 && atCall[0].range.start.line === 7, JSON.stringify(atCall));
const toTrait = await providers.implementation.provideImplementation(trDoc, posOf(trText, 'fn area(self) -> i64 { self.s', 4), tok);
check('Go to Implementation: from an impl\'s method, the trait\'s declaration', toTrait && toTrait.length === 1 && toTrait[0].range.start.line === 1, JSON.stringify(toTrait));
const th = await providers.hover.provideHover(trDoc, posOf(trText, 'q.area()', 3), tok);
check('hover on a trait method\'s call: the impl answering it', th && th.contents.value.includes('method of trait `Shape`, answered here by `impl Shape for Sq`'), th && JSON.stringify(th.contents));
for (const f of listeners.close || []) f(trDoc);

// The target picker tells the server: Uart under Linux is an error.
const uartPath = TMP + '/uart.kl';
const uartText = 'use board;\nfn main() {\n    wait Uart.tx_data = 65;\n}\n';
imports.gi.GLib.file_set_contents(uartPath, uartText);
const du = doc(uartPath, uartText);
for (const f of listeners.open) f(du);
await waitFor(() => collections.kl.map.has(du.uri.toString()), 10000, 'uart diagnostics');
check('x86_64: Uart allowed', collections.kl.get(du.uri).length === 0);
await providers['cmd:kl.selectTarget']();
check('target picked', settings['kl.target'] === 'klausscpu-linux');
await waitFor(() => (collections.kl.get(du.uri) || []).length > 0, 10000, 'linux diagnostics');
check('klausscpu-linux: Uart is an error', collections.kl.get(du.uri)[0].message.includes("can't be used in a klausscpu-linux program"), collections.kl.get(du.uri)[0].message);
settings['kl.target'] = 'x86_64-linux';
for (const f of listeners.config) f({ affectsConfiguration: (s) => s === 'kl.target' });

// Tasks.
await providers['cmd:kl.build']();
check('Kl: Build runs a task', tasks.length === 1 && tasks[0].execution.process === 'bash' && tasks[0].execution.args[1].includes('--target') && tasks[0].problemMatchers[0] === '$kl', JSON.stringify(tasks[0] && tasks[0].execution));

// Tests (milestone P): Run tests, and a "Run test" lens above each test fn.
const testsPath = TMP + '/t.kl';
const testsText = 'fn double(n: i64) -> i64 { n * 2 }\n\ntest fn doubles() {\n    assert_eq(double(2), 4);\n}\n\n/*\ntest fn commented() {}\n*/\n  test fn second() -> Result<(), str> { Ok(()) }\n';
imports.gi.GLib.file_set_contents(testsPath, testsText);
const dt = doc(testsPath, testsText);
vscode.workspace.textDocuments.push(dt);
vscode.window.activeTextEditor = { document: dt };
await providers['cmd:kl.runTests']();
const tt = tasks[tasks.length - 1];
check('Kl: Run tests runs klc test', tt.execution.args.join(' ') === `test ${testsPath}` && tt.problemMatchers.join(' ') === '$kl $kl-test', JSON.stringify(tt.execution) + JSON.stringify(tt.problemMatchers));
const lenses = providers.lenses.provideCodeLenses(dt);
check('a lens above each test fn', lenses.map((l) => [l.range.start.line, l.command.title, l.command.arguments[1]]), [[2, 'Run test', 'doubles'], [9, 'Run test', 'second']]);
await providers['cmd:kl.runTest'](...lenses[1].command.arguments);
const t1 = tasks[tasks.length - 1];
check('Run test runs one test', t1.execution.args.join(' ') === `test ${testsPath} --filter second --exact` && t1.definition.filter === 'second', JSON.stringify(t1.execution));
const run = imports.gi.GLib.spawn_sync(TMP, [KLC].concat(t1.execution.args), null, imports.gi.GLib.SpawnFlags.SEARCH_PATH, null);
check('which passes', imports.byteArray.toString(run[1]), 'ok    second\n1 passed, 0 failed\n');

// Debugging on the PC: build -g and a launch config.
const dbg = KL + '/tests/debug/locals.kl';
const dd = doc(dbg, '');
vscode.window.activeTextEditor = { document: dd };
let cfg = await providers.debug.resolveDebugConfiguration(undefined, { type: 'kl', request: 'launch', name: 'x', program: '${file}', target: 'x86_64-linux' }, tok);
check('debug on the PC: an lldb-dap launch', cfg && cfg.type === 'lldb-dap' && cfg.request === 'launch' && /lldb-dap$/.test(cfg.debugAdapterExecutable) && cfg.initCommands[0].includes('kl_lldb.py'), JSON.stringify(cfg) + '\n' + messages.slice(-5).join('\n'));
check('debug on the PC: the -g build exists', cfg && imports.gi.GLib.file_test(cfg.program, imports.gi.GLib.FileTest.IS_EXECUTABLE), cfg && cfg.program);
const dap = (c, name) => {
  const f = TMP + '/' + name + '.json';
  imports.gi.GLib.file_set_contents(f, JSON.stringify(c));
  const [ok, out, err, status] = imports.gi.GLib.spawn_sync(null, ['python3', HERE + '/dap_kl.py', f, dbg, '44'], null, imports.gi.GLib.SpawnFlags.SEARCH_PATH, null);
  const text = imports.byteArray.toString(out) + imports.byteArray.toString(err);
  print(text.split('\n').map((l) => '      | ' + l).join('\n'));
  return status === 0;
};
check('lldb-dap with the PC config: breakpoint, locals, next', dap(cfg, 'pc'));

// Bare metal: build, klausscc --gdbserver, an attach config.
settings['kl.debug.port'] = 20000 + Math.floor(Math.random() * 20000);
cfg = await providers.debug.resolveDebugConfiguration(undefined, { type: 'kl', request: 'launch', name: 'y', program: '${file}', target: 'klausscpu-none' }, tok);
check('bare metal: an lldb-dap attach', cfg && cfg.type === 'lldb-dap' && cfg.request === 'attach' && cfg.attachCommands[1] === 'gdb-remote ' + settings['kl.debug.port'], JSON.stringify(cfg) + '\n' + messages.slice(-8).join('\n'));
check('bare metal: the emulator terminal', terminals.some((t) => t.name === 'Kl: emulator' && t.out.includes('waiting for a debugger')), terminals.map((t) => t.name + ': ' + t.out).join('\n'));
check('lldb-dap with the bare-metal config: breakpoint, locals, next', dap(cfg, 'emu'));
// A fresh emulator for the command-line check (lldb-dap's disconnect ended it).
cfg = await providers.debug.resolveDebugConfiguration(undefined, { type: 'kl', request: 'launch', name: 'y', program: '${file}', target: 'klausscpu-none' }, tok);
// Attach with the command-line lldb, using the config's commands.
const lldb = (imports.gi.GLib.getenv('KLAUSSCPU_LLVM_BIN') || KL + '/../klausscpu-llvm/build/bin') + '/lldb';
const script = TMP + '/attach.lldb';
const lines = cfg.initCommands.concat(cfg.attachCommands, ['breakpoint set --file locals.kl --line 44', 'continue', 'frame variable view shape', 'kill']);
imports.gi.GLib.file_set_contents(script, lines.join('\n') + '\n');
const [ok, out] = imports.gi.GLib.spawn_sync(null, [lldb, '-b', '-s', script], null, 0, null);
const o = imports.byteArray.toString(out);
check('lldb attaches with those commands', o.includes('stop reason = breakpoint 1.1') && o.includes('view = len=2') && o.includes('Rect(6, 7)'), o.slice(-1500));
for (const f of listeners.dend) f({ configuration: cfg });
await sleep(300);
check('the emulator stops with the session', messages.some((m) => /stopping server pid/.test(m)), messages.slice(-5).join('\n'));

// A build error stops the debug start.
const badPath = TMP + '/bad.kl';
imports.gi.GLib.file_set_contents(badPath, 'fn main() { let x: i32 = true; }\n');
vscode.window.activeTextEditor = { document: doc(badPath, '') };
cfg = await providers.debug.resolveDebugConfiguration(undefined, { type: 'kl', request: 'launch', name: 'z', program: '${file}', target: 'x86_64-linux' }, tok);
check('a build error: no debug session, an error', cfg === undefined && messages.some((m) => m.startsWith('ERROR: Kl: the build')), messages.slice(-3).join('\n'));
const bd = collections['kl-build'] && collections['kl-build'].map.get(Uri.file(badPath).toString());
check('a build error: in the Problems view', bd && bd.length === 1 && bd[0].range.start.line === 0, JSON.stringify(bd));

// A rebuilt klc restarts the server: point kl.klcPath at a wrapper script,
// then rewrite it as a build would.
const wrapper = TMP + '/klc-wrapper';
const writeWrapper = (tag) => {
  imports.gi.GLib.file_set_contents(wrapper, `#!/bin/sh\n# ${tag}\nexec ${KLC} "$@"\n`);
  imports.gi.GLib.spawn_sync(null, ['chmod', '+x', wrapper], null, imports.gi.GLib.SpawnFlags.SEARCH_PATH, null);
};
writeWrapper('first');
const inits = () => messages.filter((m) => /server initialized/.test(m)).length;
let before = inits();
await vscode.workspace.getConfiguration('kl').update('klcPath', wrapper);
await waitFor(() => inits() > before, 20000, 'the server on the wrapper');
check('kl.klcPath change restarts the server', messages.some((m) => m.includes(`starting ${wrapper} lsp`)), messages.slice(-4).join('\n'));
before = inits();
await sleep(1100);  // a new mtime even on a coarse clock
writeWrapper('rebuilt, longer');
await waitFor(() => inits() > before, 20000, 'the restart after klc changed');
check('a rebuilt klc restarts the server', messages.some((m) => m.includes(`${wrapper} changed (rebuilt?)`)), messages.slice(-4).join('\n'));
before = inits();
await vscode.workspace.getConfiguration('kl').update('restartOnKlcChange', false);
await sleep(1100);
writeWrapper('rebuilt again, with the setting off');
await sleep(6000);
check('kl.restartOnKlcChange false: no restart', inits() === before, messages.slice(-4).join('\n'));

// Without a klc setting or a klc on PATH, kl-install.json points at
// <kl>/build/klc, the Kl klc bootstrap/build.sh installs: it runs, it alone is
// watched, and a rebuild restarts the server on it.
await vscode.workspace.getConfiguration('kl').update('restartOnKlcChange', true);
const writeFk = (file, tag) => {
  imports.gi.GLib.file_set_contents(file, `#!/bin/sh\n# ${tag}\nexec ${KLC} "$@"\n`);
  imports.gi.GLib.spawn_sync(null, ['chmod', '+x', file], null, imports.gi.GLib.SpawnFlags.SEARCH_PATH, null);
};
process.env.KL_INSTALL_JSON = TMP + '/kl-install.json';
process.env.PATH = '/usr/bin:/bin';
process.env.KLK_LSP_WATCHDOG = '0'; // (C2 review, NIT-5: the real server's watchdog is off, whatever the caller's environment says)
const fbKlc = TMP + '/fakekl2/build/klc';
imports.gi.GLib.mkdir_with_parents(TMP + '/fakekl2/build', 0o755);
writeFk(fbKlc, 'build 1');
imports.gi.GLib.file_set_contents(TMP + '/kl-install.json', JSON.stringify({ klc: fbKlc }));
before = inits();
await vscode.workspace.getConfiguration('kl').update('klcPath', 'klc');
await waitFor(() => inits() > before, 20000, 'the server on the install build/klc');
check('install klc at <kl>/build/klc: it runs, watched alone', messages.some((m) => m.includes(`starting ${fbKlc} lsp`) && !m.includes(' and ')), messages.slice(-4).join('\n'));
before = inits();
await sleep(1100);
writeFk(fbKlc, 'build 2, longer');
await waitFor(() => inits() > before, 20000, 'the restart after build/klc was rebuilt');
check('a rebuilt build/klc restarts the server', messages.some((m) => m.includes(`${fbKlc} changed (rebuilt?)`)), messages.slice(-4).join('\n'));
// A kl-install.json from before h2 names the retired Rust klc (target/release/klc):
// warned, and the checkout's build/klc runs in its place (h2 review m2).
const oldKlc = TMP + '/fakekl2/target/release/klc';
imports.gi.GLib.mkdir_with_parents(TMP + '/fakekl2/target/release', 0o755);
writeFk(oldKlc, 'the retired Rust klc');
imports.gi.GLib.file_set_contents(TMP + '/kl-install.json', JSON.stringify({ klc: oldKlc }));
const mark = messages.length;
before = inits();
await vscode.workspace.getConfiguration('kl').update('klcPath', 'klc');
await waitFor(() => inits() > before, 20000, 'the server when kl-install.json names target/release/klc');
{
  const now = messages.slice(mark);
  check('install klc under target/: warned, build/klc runs in its place',
    now.some((m) => m.startsWith('WARN: Kl: kl-install.json names ' + oldKlc + ', the retired Rust klc')) && now.some((m) => m.includes(`starting ${fbKlc} lsp`)),
    now.slice(-6).join('\n'));
}
delete process.env.KL_INSTALL_JSON;

await ext.deactivate();
check('deactivate shuts the server down', messages.some((m) => /server stopped/.test(m)), messages.slice(-4).join('\n'));
// A module renamed in the explorer with no server to ask (0.19.0): a message says so.
{
  const n = messages.length;
  let got;
  for (const f of listeners.willRename) f({ files: [{ oldUri: Uri.file(TMP + '/mods/geo/shapes.kl'), newUri: Uri.file(TMP + '/mods/geo/forms.kl') }], token: tok, waitUntil: (p) => { got = p; } });
  const we = got && await got;
  check('a file renamed with the server stopped: no edits, and a message', we && we.list.length === 0 && messages.slice(n).some((m) => m.startsWith("WARN: Kl: the `use`s of shapes.kl weren't changed: the language server is not running")), JSON.stringify([we, messages.slice(n)]));
}
