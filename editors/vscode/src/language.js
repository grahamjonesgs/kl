'use strict';
// The language client: runs `klc lsp`, keeps it in step with the open .kl
// documents, and turns its answers into vscode objects.

const vscode = require('vscode');
const cp = require('child_process');
const fs = require('fs');
const os = require('os');
const { Connection, ResponseError, METHOD_NOT_FOUND } = require('./lspConnection');
const util = require('./util');

const MAX_RESTARTS = 5;          // automatic restarts ...
const RESTART_WINDOW_MS = 180000; // ... within this long
const KLC_POLL_MS = 2000;        // how often to look for a rebuilt klc
// Semantic tokens (0.15.0): klc lsp's legend, lifetimes and loop labels.
const TOKEN_TYPES = ['lifetime', 'label'];
const TOKEN_MODIFIERS = ['declaration', 'defaultLibrary'];

function isKl(doc) {
  return doc.languageId === 'kl' && (doc.uri.scheme === 'file' || doc.uri.scheme === 'untitled');
}

// ---- LSP -> vscode ---------------------------------------------------------

function toRange(r) {
  return new vscode.Range(r.start.line, r.start.character, r.end.line, r.end.character);
}

function toTextEdit(e) {
  return new vscode.TextEdit(toRange(e.range), e.newText);
}

function fromPosition(p) {
  return { line: p.line, character: p.character };
}

function toLocation(l) {
  if (l.targetUri) return new vscode.Location(vscode.Uri.parse(l.targetUri), toRange(l.targetSelectionRange || l.targetRange));
  return new vscode.Location(vscode.Uri.parse(l.uri), toRange(l.range));
}

// LSP kinds start at 1, vscode's at 0.
function toKind(n, max, fallback) {
  return typeof n === 'number' && n >= 1 && n <= max ? n - 1 : fallback;
}

function toMarkdown(c) {
  if (c === null || c === undefined) return undefined;
  if (typeof c === 'string') return new vscode.MarkdownString(c);
  if (Array.isArray(c)) {
    const md = new vscode.MarkdownString();
    for (const part of c) {
      if (typeof part === 'string') md.appendMarkdown(part + '\n\n');
      else if (part && part.language) md.appendCodeblock(part.value, part.language);
    }
    return md;
  }
  if (c.kind === 'markdown') return new vscode.MarkdownString(c.value);
  if (c.kind === 'plaintext') return new vscode.MarkdownString().appendText(c.value);
  if (c.language !== undefined) return new vscode.MarkdownString().appendCodeblock(c.value, c.language);
  return undefined;
}

function toDocumentation(d) {
  if (d === null || d === undefined) return undefined;
  if (typeof d === 'string') return d;
  return toMarkdown(d);
}

function toDiagnostic(d) {
  const sev = toKind(d.severity, 4, vscode.DiagnosticSeverity.Error);
  const diag = new vscode.Diagnostic(toRange(d.range), d.message, sev);
  diag.source = d.source || 'klc';
  if (d.code !== undefined && d.code !== null) diag.code = d.code;
  // A lint's tags (0.17.0): Unnecessary (1) greys the code out, Deprecated (2) strikes it through.
  if (Array.isArray(d.tags)) {
    const tags = d.tags.filter((t) => t === 1 || t === 2)
      .map((t) => (t === 1 ? vscode.DiagnosticTag.Unnecessary : vscode.DiagnosticTag.Deprecated));
    if (tags.length) diag.tags = tags;
  }
  if (Array.isArray(d.relatedInformation)) {
    diag.relatedInformation = d.relatedInformation.map((ri) =>
      new vscode.DiagnosticRelatedInformation(toLocation(ri.location), ri.message));
  }
  return diag;
}

function toCompletionItem(it) {
  const item = new vscode.CompletionItem(it.label, toKind(it.kind, 25, undefined));
  if (it.detail) item.detail = it.detail;
  const doc = toDocumentation(it.documentation);
  if (doc) item.documentation = doc;
  if (it.sortText) item.sortText = it.sortText;
  if (it.filterText) item.filterText = it.filterText;
  let text = it.insertText;
  if (it.textEdit && it.textEdit.newText !== undefined) {
    text = it.textEdit.newText;
    const r = it.textEdit.range || it.textEdit.replace;
    if (r) item.range = toRange(r);
  }
  if (text !== undefined && text !== null) {
    item.insertText = it.insertTextFormat === 2 ? new vscode.SnippetString(text) : text;
  }
  return item;
}

function toDocumentSymbol(s) {
  const range = toRange(s.range);
  let sel = s.selectionRange ? toRange(s.selectionRange) : range;
  if (!range.contains(sel)) sel = range; // vscode throws otherwise
  const sym = new vscode.DocumentSymbol(s.name || '?', s.detail || '',
    toKind(s.kind, 26, vscode.SymbolKind.Variable), range, sel);
  if (Array.isArray(s.children)) sym.children = s.children.map(toDocumentSymbol);
  return sym;
}

// A WorkspaceEdit's `changes` (or `documentChanges` of text edits).
function toWorkspaceEdit(we) {
  const edit = new vscode.WorkspaceEdit();
  if (!we) return edit;
  for (const uri of Object.keys(we.changes || {})) {
    for (const e of we.changes[uri]) edit.replace(vscode.Uri.parse(uri), toRange(e.range), e.newText);
  }
  for (const dc of we.documentChanges || []) {
    // A module's file renamed (0.19.0), after the edits of the old name.
    if (dc.kind === 'rename') {
      edit.renameFile(vscode.Uri.parse(dc.oldUri), vscode.Uri.parse(dc.newUri));
      continue;
    }
    if (!dc.textDocument || !Array.isArray(dc.edits)) continue;
    for (const e of dc.edits) edit.replace(vscode.Uri.parse(dc.textDocument.uri), toRange(e.range), e.newText);
  }
  return edit;
}

// Every open document a rename's edit changes must still be the version klc
// renamed in, or none of the edit is applied: throws.
function checkVersions(we) {
  for (const dc of (we && we.documentChanges) || []) {
    const v = dc.textDocument && dc.textDocument.version;
    if (typeof v !== 'number') continue;
    const open = vscode.workspace.textDocuments.find((d) => d.uri.toString() === dc.textDocument.uri);
    if (open && open.version !== v) throw new Error(`Kl: ${open.uri.toString().replace(/^.*\//, '')} changed while renaming; try again`);
  }
}

function toSignatureHelp(r) {
  if (!r || !Array.isArray(r.signatures) || r.signatures.length === 0) return undefined;
  const help = new vscode.SignatureHelp();
  help.signatures = r.signatures.map((s) => {
    const info = new vscode.SignatureInformation(s.label, toDocumentation(s.documentation));
    info.parameters = (s.parameters || []).map((p) => new vscode.ParameterInformation(p.label, toDocumentation(p.documentation)));
    if (typeof s.activeParameter === 'number') info.activeParameter = s.activeParameter;
    return info;
  });
  help.activeSignature = typeof r.activeSignature === 'number' ? r.activeSignature : 0;
  help.activeParameter = typeof r.activeParameter === 'number' ? r.activeParameter : 0;
  return help;
}

// vscode's diagnostic as LSP's, for a code action request.
function fromDiagnostic(d) {
  const p = (x) => ({ line: x.line, character: x.character });
  return { range: { start: p(d.range.start), end: p(d.range.end) }, severity: (d.severity || 0) + 1, message: d.message, source: d.source };
}

function toSymbols(result) {
  if (!Array.isArray(result)) return undefined;
  return result.map((s) => s.location
    ? new vscode.SymbolInformation(s.name || '?', toKind(s.kind, 26, vscode.SymbolKind.Variable),
      s.containerName || '', toLocation(s.location))
    : toDocumentSymbol(s));
}

// ---- the client -------------------------------------------------------------

class KlLanguageClient {
  constructor(context, out) {
    this.context = context;
    this.out = out;
    this.diagnostics = vscode.languages.createDiagnosticCollection('kl');
    this.child = null;
    this.conn = null;
    this.running = false;  // initialized, documents in sync
    this.stopping = false;
    this.restarts = [];    // times of automatic restarts
    this.opened = new Set(); // uris the server has open
    this.exited = null;      // promise of the current child's exit
    this.klcWatch = null;    // the rebuilt-klc poll (watchKlc)
  }

  log(msg) {
    this.out.appendLine('[client] ' + msg);
  }

  config() {
    return vscode.workspace.getConfiguration('kl');
  }

  start() {
    this.stopping = false;
    const choice = util.klcChoice(this.config().get('klcPath'));
    const klc = choice.path;
    const folder = vscode.workspace.workspaceFolders && vscode.workspace.workspaceFolders[0];
    const cwd = folder && folder.uri.scheme === 'file' ? folder.uri.fsPath : os.homedir();
    this.log(`starting ${klc} lsp` + (choice.watch.length > 1 ? ` (the newer of ${choice.watch.join(' and ')})` : ''));
    this.watchKlc(choice.watch);
    if (choice.warning) {
      this.log('warning: ' + choice.warning);
      if (!this.warnedInstall) vscode.window.showWarningMessage('Kl: ' + choice.warning);
      this.warnedInstall = true;
    }
    const stale = util.staleBuild(klc);
    if (stale) this.log('warning: ' + stale);
    let child;
    try {
      child = cp.spawn(klc, ['lsp'], { cwd, stdio: ['pipe', 'pipe', 'pipe'] });
    } catch (e) {
      this.spawnFailed(klc, e);
      return;
    }
    this.child = child;
    let markExited;
    this.exited = new Promise((resolve) => { markExited = resolve; });
    child.on('error', (e) => {
      markExited();
      if (this.child === child) this.spawnFailed(klc, e);
    });
    child.on('exit', (code, signal) => {
      markExited();
      if (this.child === child) this.onExit(code, signal);
    });
    child.stdin.on('error', (e) => this.log('writing to the server: ' + e.message));
    child.stderr.setEncoding('utf8');
    child.stderr.on('data', (text) => this.out.append(text));

    const conn = new Connection(child.stdout, child.stdin, {
      onNotification: (m, p) => this.onNotification(m, p),
      onRequest: (m, p) => this.onRequest(m, p),
      onError: (e) => this.log('protocol: ' + e.message),
    });
    this.conn = conn;
    const params = {
      processId: process.pid,
      clientInfo: { name: 'kl-language (VS Code)', version: this.context.extension ? this.context.extension.packageJSON.version : '' },
      rootUri: folder ? folder.uri.toString() : null,
      workspaceFolders: (vscode.workspace.workspaceFolders || []).map((f) => ({ uri: f.uri.toString(), name: f.name })),
      capabilities: {
        general: { positionEncodings: ['utf-16'] },
        workspace: {
          didChangeConfiguration: { dynamicRegistration: false },
          workspaceEdit: { documentChanges: true, resourceOperations: ['rename'] },
          fileOperations: { willRename: true },
        },
        textDocument: {
          synchronization: { didSave: true, willSave: false, dynamicRegistration: false },
          publishDiagnostics: { relatedInformation: true, tagSupport: { valueSet: [1, 2] } },
          hover: { contentFormat: ['markdown', 'plaintext'] },
          definition: { linkSupport: false },
          references: {},
          completion: {
            completionItem: { snippetSupport: true, documentationFormat: ['markdown', 'plaintext'] },
            contextSupport: true,
          },
          documentSymbol: { hierarchicalDocumentSymbolSupport: true },
          formatting: { dynamicRegistration: false },
          rangeFormatting: { dynamicRegistration: false },
          rename: { prepareSupport: true },
          signatureHelp: { signatureInformation: { documentationFormat: ['markdown', 'plaintext'], parameterInformation: { labelOffsetSupport: true } }, contextSupport: true },
          codeAction: { codeActionLiteralSupport: { codeActionKind: { valueSet: ['quickfix'] } }, isPreferredSupport: true },
          semanticTokens: { requests: { full: true }, tokenTypes: TOKEN_TYPES, tokenModifiers: TOKEN_MODIFIERS, formats: ['relative'] },
        },
      },
      initializationOptions: this.initOptions(),
    };
    conn.request('initialize', params).then((res) => {
      if (this.conn !== conn) return;
      this.serverInfo = res && res.serverInfo;
      const ws = res && res.capabilities && res.capabilities.workspace;
      this.willRename = !!(ws && ws.fileOperations && ws.fileOperations.willRename);
      conn.notify('initialized', {});
      this.running = true;
      this.log('server initialized' + (this.serverInfo ? ` (${this.serverInfo.name} ${this.serverInfo.version || ''})` : ''));
      for (const doc of vscode.workspace.textDocuments) this.didOpen(doc);
      // The semantic tokens asked for before the server ran are null:
      // ask again.
      if (this.tokensChanged) this.tokensChanged.fire();
    }, (e) => {
      this.log('initialize failed: ' + e.message);
    });
  }

  // Restart the server when the klc binary changes (bootstrap/build.sh
  // installing a new build/klc), so it never runs a stale compiler. FILES
  // are the binaries to watch: just the klc that runs (util.klcChoice). It
  // polls each file's size, mtime and inode, and restarts once a change has held still for one poll (the build has
  // finished writing it). A file that is missing (not built yet, or
  // mid-build) keeps its last stamp and counts as changed when it appears.
  // kl.restartOnKlcChange turns it off.
  watchKlc(files) {
    this.unwatchKlc();
    if (typeof files === 'string') files = [util.which(files) || files];
    const stamp = (file) => {
      try {
        const st = fs.statSync(file);
        if (st.mtimeMs === undefined) return undefined;  // no mtime: can't tell
        return [st.size, st.mtimeMs, st.ino].join(':');
      } catch (e) {
        return null;  // missing, perhaps mid-build
      }
    };
    const seen = files.map(stamp);
    if (seen.includes(undefined)) return;
    let pending = null;
    const watch = {
      files,
      seen,
      timer: setInterval(() => {
        if (this.klcWatch !== watch || this.stopping) return;
        // A file that is missing now keeps its last stamp.
        const now = files.map((f, i) => { const s = stamp(f); return s === null ? watch.seen[i] : s; });
        const key = now.join('|');
        if (key === watch.seen.join('|')) { pending = null; return; }
        if (key !== pending) { pending = key; return; }  // still changing
        const changed = files.filter((f, i) => now[i] !== watch.seen[i]);
        watch.seen = now;
        pending = null;
        if (!this.config().get('restartOnKlcChange', true)) return;
        if (!changed.some((f) => util.isExecutable(f))) return;
        this.log(`${changed.join(' and ')} changed (rebuilt?): restarting the language server`);
        if (vscode.window.setStatusBarMessage) vscode.window.setStatusBarMessage('Kl: klc changed, language server restarted', 5000);
        this.restart();
      }, KLC_POLL_MS),
    };
    this.klcWatch = watch;
  }

  unwatchKlc() {
    if (this.klcWatch) clearInterval(this.klcWatch.timer);
    this.klcWatch = null;
  }

  target() {
    const t = this.config().get('target');
    return util.TARGETS.includes(t) ? t : util.hostTarget();
  }

  // kl.lint (0.17.0, SELF_HOSTING_PLAN §129): klc lint's warnings in the editor; on unless set
  // false.
  lint() {
    return this.config().get('lint', true) !== false;
  }

  // The server's initializationOptions: the target, kl.lint, and kl.watchdogSeconds when it is
  // set (a number of seconds, 0 off; unset, the server's own default: SELF_HOSTING_PLAN §107).
  initOptions() {
    const o = { target: this.target(), lint: this.lint() };
    const w = this.config().get('watchdogSeconds');
    if (typeof w === 'number' && w >= 0) o.watchdogSeconds = w;
    return o;
  }

  spawnFailed(klc, e) {
    this.child = null;
    this.running = false;
    if (this.conn) this.conn.close('the server did not start');
    this.conn = null;
    this.log(`cannot run \`${klc} lsp\`: ${e.message}`);
    const why = util.klcMissing(this.config().get('klcPath'));
    if (why) this.log(why + ' Then: "Kl: Restart Language Server".');
    this.out.show(true);
    vscode.window.showErrorMessage(
      why ? `Kl: no language server: ${why}`
        : `Kl: cannot start the language server (\`${klc} lsp\`): ${util.spawnError(klc, e)}. Set kl.klcPath to the klc binary.`,
      'Open Settings').then((pick) => {
      if (pick) vscode.commands.executeCommand('workbench.action.openSettings', 'kl.klcPath');
    });
  }

  onExit(code, signal) {
    const wasStopping = this.stopping;
    this.child = null;
    this.running = false;
    this.opened.clear();
    if (this.conn) this.conn.close('the server exited');
    this.conn = null;
    // At window reload or deactivation VS Code may have disposed the
    // collection already (it owns it through the subscriptions).
    try { this.diagnostics.clear(); } catch (e) { /* disposed */ }
    if (wasStopping) {
      this.log('server stopped');
      return;
    }
    this.log(`server exited (${signal ? 'signal ' + signal : 'status ' + code})`);
    const now = Date.now();
    this.restarts = this.restarts.filter((t) => now - t < RESTART_WINDOW_MS);
    if (this.restarts.length < MAX_RESTARTS) {
      this.restarts.push(now);
      this.log('restarting it');
      setTimeout(() => { if (!this.child && !this.stopping) this.start(); }, 500);
    } else {
      this.out.show(true);
      vscode.window.showErrorMessage(
        `Kl: the language server stopped ${MAX_RESTARTS + 1} times in a few minutes; see the Kl output.`,
        'Restart').then((pick) => { if (pick) this.restart(); });
    }
  }

  // Shut the server down: shutdown, exit, then a kill if it lingers.
  async stop() {
    this.stopping = true;
    this.unwatchKlc();
    const child = this.child;
    const conn = this.conn;
    if (!child) return;
    const timeout = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
    if (conn && this.running) {
      try {
        await Promise.race([conn.request('shutdown', null), timeout(2000)]);
      } catch (e) { /* it may be gone already */ }
      conn.notify('exit', null);
    }
    this.running = false;
    try { child.stdin.end(); } catch (e) { /* ignore */ }
    await Promise.race([this.exited, timeout(1000)]);
    if (this.child === child) {
      // Still running (or its exit not handled yet): kill it and forget it.
      try { child.kill(); } catch (e) { /* ignore */ }
      this.child = null;
      this.opened.clear();
      if (this.conn) this.conn.close('the server was stopped');
      this.conn = null;
      try { this.diagnostics.clear(); } catch (e) { /* disposed */ }
      this.log('server stopped');
    }
  }

  async restart() {
    await this.stop();
    this.restarts = [];
    this.start();
  }

  onNotification(method, params) {
    switch (method) {
      case 'textDocument/publishDiagnostics': {
        const uri = vscode.Uri.parse(params.uri);
        this.diagnostics.set(uri, (params.diagnostics || []).map(toDiagnostic));
        break;
      }
      case 'window/logMessage':
        this.out.appendLine('[server] ' + params.message);
        break;
      case 'window/showMessage': {
        const show = params.type === 1 ? vscode.window.showErrorMessage
          : params.type === 2 ? vscode.window.showWarningMessage : vscode.window.showInformationMessage;
        show('Kl: ' + params.message);
        break;
      }
      default:
        if (!method.startsWith('$/')) this.log('ignored notification ' + method);
    }
  }

  // (No `workspace/configuration`: the client doesn't declare `workspace.configuration`, and
  // klc lsp never asks; the settings go in initializationOptions and didChangeConfiguration.)
  onRequest(method) {
    switch (method) {
      case 'window/workDoneProgress/create':
      case 'client/registerCapability':
      case 'client/unregisterCapability':
        return null;
      default:
        this.log('unsupported server request ' + method);
        throw new ResponseError(METHOD_NOT_FOUND, 'unsupported request ' + method);
    }
  }

  // ---- document sync ----

  didOpen(doc) {
    if (!this.running || !isKl(doc)) return;
    const uri = doc.uri.toString();
    if (this.opened.has(uri)) return;
    this.opened.add(uri);
    this.conn.notify('textDocument/didOpen', {
      textDocument: { uri, languageId: 'kl', version: doc.version, text: doc.getText() },
    });
  }

  didChange(e) {
    const doc = e.document;
    const uri = doc.uri.toString();
    if (!this.running || !this.opened.has(uri) || e.contentChanges.length === 0) return;
    this.conn.notify('textDocument/didChange', {
      textDocument: { uri, version: doc.version },
      contentChanges: [{ text: doc.getText() }],
    });
  }

  didSave(doc) {
    const uri = doc.uri.toString();
    if (this.running && this.opened.has(uri)) this.conn.notify('textDocument/didSave', { textDocument: { uri } });
  }

  didClose(doc) {
    const uri = doc.uri.toString();
    if (!this.opened.has(uri)) return;
    this.opened.delete(uri);
    if (this.running) this.conn.notify('textDocument/didClose', { textDocument: { uri } });
  }

  // kl.target or kl.lint changed: the server analyses every document again.
  targetChanged() {
    if (this.running) {
      this.conn.notify('workspace/didChangeConfiguration', { settings: { kl: { target: this.target(), lint: this.lint() } } });
    }
  }

  async send(method, params, token) {
    if (!this.running || !this.conn) return null;
    try {
      return await this.conn.request(method, params, token);
    } catch (e) {
      this.log(e.message);
      return null;
    }
  }

  // A request whose refusal (an error with a message: rename) is shown to
  // the user: vscode shows a provider's thrown error.
  async sendOrThrow(method, params, token) {
    if (!this.running || !this.conn) throw new Error('Kl: the language server is not running');
    try {
      return await this.conn.request(method, params, token);
    } catch (e) {
      this.log(`${method}: ${e.message}`);
      throw new Error(e.message);
    }
  }

  // Register the sync listeners and the language features.
  register() {
    const subs = this.context.subscriptions;
    this.tokensChanged = vscode.EventEmitter ? new vscode.EventEmitter() : null;
    const sel = [{ language: 'kl', scheme: 'file' }, { language: 'kl', scheme: 'untitled' }];
    const docPos = (doc, pos) => ({ textDocument: { uri: doc.uri.toString() }, position: fromPosition(pos) });
    subs.push(
      this.diagnostics,
      vscode.workspace.onDidOpenTextDocument((d) => this.didOpen(d)),
      vscode.workspace.onDidChangeTextDocument((e) => this.didChange(e)),
      vscode.workspace.onDidSaveTextDocument((d) => this.didSave(d)),
      vscode.workspace.onDidCloseTextDocument((d) => this.didClose(d)),
      vscode.languages.registerHoverProvider(sel, {
        provideHover: async (doc, pos, token) => {
          const r = await this.send('textDocument/hover', docPos(doc, pos), token);
          const md = r && toMarkdown(r.contents);
          return md ? new vscode.Hover(md, r.range ? toRange(r.range) : undefined) : undefined;
        },
      }),
      vscode.languages.registerDefinitionProvider(sel, {
        provideDefinition: async (doc, pos, token) => {
          const r = await this.send('textDocument/definition', docPos(doc, pos), token);
          if (!r) return undefined;
          return Array.isArray(r) ? r.map(toLocation) : toLocation(r);
        },
      }),
      // Go to Implementation (Ctrl+F12, milestone W): from a trait or one
      // of its methods to the `impl`s, from a call to the method that
      // answers it, from an `impl`'s method to the trait's declaration.
      vscode.languages.registerImplementationProvider(sel, {
        provideImplementation: async (doc, pos, token) => {
          const r = await this.send('textDocument/implementation', docPos(doc, pos), token);
          if (!r) return undefined;
          return Array.isArray(r) ? r.map(toLocation) : toLocation(r);
        },
      }),
      vscode.languages.registerReferenceProvider(sel, {
        provideReferences: async (doc, pos, ctx, token) => {
          const params = docPos(doc, pos);
          params.context = { includeDeclaration: !!ctx.includeDeclaration };
          const r = await this.send('textDocument/references', params, token);
          return Array.isArray(r) ? r.map(toLocation) : undefined;
        },
      }),
      vscode.languages.registerCompletionItemProvider(sel, {
        provideCompletionItems: async (doc, pos, token, ctx) => {
          const params = docPos(doc, pos);
          params.context = { triggerKind: ctx.triggerKind + 1 };
          if (ctx.triggerCharacter) params.context.triggerCharacter = ctx.triggerCharacter;
          const r = await this.send('textDocument/completion', params, token);
          if (!r) return undefined;
          if (Array.isArray(r)) return r.map(toCompletionItem);
          return new vscode.CompletionList((r.items || []).map(toCompletionItem), !!r.isIncomplete);
        },
      }, '.'),
      vscode.languages.registerDocumentSymbolProvider(sel, {
        provideDocumentSymbols: async (doc, token) => {
          const r = await this.send('textDocument/documentSymbol', { textDocument: { uri: doc.uri.toString() } }, token);
          return toSymbols(r);
        },
      }),
      // Go to Symbol in Workspace (Ctrl+T): the declarations of the
      // program's modules (milestone U's review).
      vscode.languages.registerWorkspaceSymbolProvider({
        provideWorkspaceSymbols: async (query, token) => toSymbols(await this.send('workspace/symbol', { query }, token)),
      }),
      // Format Document, Format Selection and editor.formatOnSave: klc fmt
      // (milestone Z). Edits made for an older version of the document
      // are dropped.
      vscode.languages.registerDocumentFormattingEditProvider(sel, {
        provideDocumentFormattingEdits: (doc, options, token) => this.format(doc, 'textDocument/formatting', {}, options, token),
      }),
      vscode.languages.registerDocumentRangeFormattingEditProvider(sel, {
        provideDocumentRangeFormattingEdits: (doc, range, options, token) =>
          this.format(doc, 'textDocument/rangeFormatting', { range: { start: fromPosition(range.start), end: fromPosition(range.end) } }, options, token),
      }),
      // Rename (F2), signature help and quick fixes (milestone L). A
      // rename klc refuses throws its message, which vscode shows.
      vscode.languages.registerRenameProvider(sel, {
        prepareRename: async (doc, pos, token) => {
          const r = await this.sendOrThrow('textDocument/prepareRename', docPos(doc, pos), token);
          if (!r) throw new Error('Kl: there is no name here to rename');
          if (r.range) return { range: toRange(r.range), placeholder: r.placeholder };
          return toRange(r);
        },
        provideRenameEdits: async (doc, pos, newName, token) => {
          const version = doc.version;
          const params = docPos(doc, pos);
          params.newName = newName;
          const r = await this.sendOrThrow('textDocument/rename', params, token);
          if (doc.version !== version) throw new Error('Kl: the document changed while renaming; try again');
          checkVersions(r);
          return toWorkspaceEdit(r);
        },
      }),
      vscode.languages.registerSignatureHelpProvider(sel, {
        provideSignatureHelp: async (doc, pos, token, ctx) => {
          const params = docPos(doc, pos);
          if (ctx) params.context = { triggerKind: ctx.triggerKind, triggerCharacter: ctx.triggerCharacter, isRetrigger: !!ctx.isRetrigger };
          return toSignatureHelp(await this.send('textDocument/signatureHelp', params, token));
        },
      }, { triggerCharacters: ['(', ','], retriggerCharacters: [')'] }),
      vscode.languages.registerCodeActionsProvider(sel, {
        provideCodeActions: async (doc, range, ctx, token) => {
          const version = doc.version;
          const diags = (ctx && ctx.diagnostics) || [];
          const params = {
            textDocument: { uri: doc.uri.toString() },
            range: { start: fromPosition(range.start), end: fromPosition(range.end) },
            context: { diagnostics: diags.map(fromDiagnostic), only: ['quickfix'] },
          };
          const r = await this.send('textDocument/codeAction', params, token);
          if (!Array.isArray(r) || doc.version !== version) return undefined;
          return r.filter((a) => a && a.edit).map((a) => {
            const action = new vscode.CodeAction(a.title, vscode.CodeActionKind.QuickFix);
            action.edit = toWorkspaceEdit(a.edit);
            // The vscode diagnostics it fixes: those with its message at its range.
            const same = (d, x) => d.message === x.message && d.range.start.line === x.range.start.line && d.range.start.character === x.range.start.character;
            action.diagnostics = diags.filter((d) => (a.diagnostics || []).some((x) => same(d, x)));
            if (r.length === 1) action.isPreferred = true;
            return action;
          });
        },
      }, { providedCodeActionKinds: [vscode.CodeActionKind.QuickFix] }));
    // A .kl file renamed in the explorer (0.19.0): klc's edits of the `use`s
    // and names that say it are made with it. (What klc won't do it says
    // itself, in a window/showMessage; the file is renamed all the same.)
    if (vscode.workspace.onWillRenameFiles) {
      subs.push(vscode.workspace.onWillRenameFiles((e) => {
        const files = e.files.filter((f) => f.oldUri.scheme === 'file' && f.oldUri.toString().endsWith('.kl'));
        if (files.length > 0) e.waitUntil(this.filesRenamed(files, e.token));
      }));
    }
    // Semantic tokens (0.15.0): lifetimes and loop labels told apart by
    // klc, over the grammar's guess.
    if (vscode.languages.registerDocumentSemanticTokensProvider && vscode.SemanticTokensLegend) {
      subs.push(vscode.languages.registerDocumentSemanticTokensProvider(sel, {
        onDidChangeSemanticTokens: this.tokensChanged ? this.tokensChanged.event : undefined,
        provideDocumentSemanticTokens: async (doc, token) => {
          const r = await this.send('textDocument/semanticTokens/full', { textDocument: { uri: doc.uri.toString() } }, token);
          if (!r || !Array.isArray(r.data)) return undefined;
          return new vscode.SemanticTokens(new Uint32Array(r.data));
        },
      }, new vscode.SemanticTokensLegend(TOKEN_TYPES, TOKEN_MODIFIERS)));
    }
  }

  // The edits for `files` about to be renamed; none, with a warning, when the
  // server can't be asked, answers with an error, or an open document changed
  // meanwhile (the files are renamed all the same).
  async filesRenamed(files, token) {
    const params = { files: files.map((f) => ({ oldUri: f.oldUri.toString(), newUri: f.newUri.toString() })) };
    try {
      if (this.running && !this.willRename) throw new Error('this klc is too old to do it');
      const r = await this.sendOrThrow('workspace/willRenameFiles', params, token);
      checkVersions(r);
      return toWorkspaceEdit(r);
    } catch (e) {
      const names = files.map((f) => f.oldUri.toString().replace(/^.*\//, '')).join(', ');
      vscode.window.showWarningMessage(`Kl: the \`use\`s of ${names} weren't changed: ${e.message.replace(/^Kl: /, '')}`);
      return new vscode.WorkspaceEdit();
    }
  }

  async format(doc, method, extra, options, token) {
    const version = doc.version;
    const params = Object.assign({ textDocument: { uri: doc.uri.toString() }, options: { tabSize: options.tabSize, insertSpaces: options.insertSpaces } }, extra);
    const r = await this.send(method, params, token);
    if (!Array.isArray(r) || doc.version !== version) return undefined;
    return r.map(toTextEdit);
  }
}

module.exports = { KlLanguageClient, TOKEN_TYPES, TOKEN_MODIFIERS };
