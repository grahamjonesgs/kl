'use strict';
// JSON-RPC 2.0 with LSP's Content-Length framing over a readable and a
// writable stream (a child's stdout and stdin). No vscode API here.

const HEADER_END = '\r\n\r\n';

// Splits a byte stream into messages. Lengths count bytes, so the body is
// decoded only once all of it is there (a multi-byte UTF-8 character may be
// split across chunks); one chunk may hold several messages.
class MessageReader {
  constructor(onMessage, onError) {
    this.buf = Buffer.alloc(0);
    this.want = -1; // body length of the message being read; -1: in the headers
    this.onMessage = onMessage;
    this.onError = onError;
  }

  push(chunk) {
    this.buf = this.buf.length ? Buffer.concat([this.buf, chunk]) : chunk;
    for (;;) {
      if (this.want < 0) {
        const end = this.buf.indexOf(HEADER_END);
        if (end < 0) return;
        const headers = this.buf.toString('latin1', 0, end);
        this.buf = this.buf.subarray(end + HEADER_END.length);
        let len = -1;
        for (const line of headers.split('\r\n')) {
          const m = /^content-length:\s*(\d+)\s*$/i.exec(line);
          if (m) len = parseInt(m[1], 10);
        }
        if (len < 0) {
          this.onError(new Error('a message without Content-Length: ' + JSON.stringify(headers)));
          continue;
        }
        this.want = len;
      }
      if (this.buf.length < this.want) return;
      const body = this.buf.toString('utf8', 0, this.want);
      this.buf = this.buf.subarray(this.want);
      this.want = -1;
      let msg;
      try {
        msg = JSON.parse(body);
      } catch (e) {
        this.onError(new Error('bad JSON from the server: ' + e.message));
        continue;
      }
      try {
        this.onMessage(msg);
      } catch (e) {
        this.onError(e);
      }
    }
  }
}

function encodeMessage(msg) {
  const body = Buffer.from(JSON.stringify(msg), 'utf8');
  return Buffer.concat([Buffer.from('Content-Length: ' + body.length + HEADER_END, 'latin1'), body]);
}

class ResponseError extends Error {
  constructor(code, message, data) {
    super(message);
    this.code = code;
    this.data = data;
  }
}

const METHOD_NOT_FOUND = -32601;

// handlers: onNotification(method, params), onRequest(method, params) ->
// result or a promise of it (throw a ResponseError to fail), onError(err).
class Connection {
  constructor(input, output, handlers) {
    this.output = output;
    this.handlers = handlers;
    this.nextId = 1;
    this.pending = new Map(); // id -> {resolve, reject, method, cancel}
    this.closed = false;
    this.reader = new MessageReader((m) => this.dispatch(m), (e) => handlers.onError(e));
    input.on('data', (chunk) => this.reader.push(chunk));
  }

  write(msg) {
    if (this.closed) return false;
    try {
      this.output.write(encodeMessage(msg));
      return true;
    } catch (e) {
      this.handlers.onError(e);
      return false;
    }
  }

  // A request; the promise resolves to the result, or to null when TOKEN
  // (a vscode CancellationToken) is cancelled first.
  request(method, params, token) {
    if (this.closed) return Promise.reject(new Error('the server is not running'));
    const id = this.nextId++;
    return new Promise((resolve, reject) => {
      const entry = { resolve, reject, method, cancel: null };
      this.pending.set(id, entry);
      if (token) {
        if (token.isCancellationRequested) {
          this.pending.delete(id);
          resolve(null);
          return;
        }
        entry.cancel = token.onCancellationRequested(() => {
          if (!this.pending.has(id)) return;
          this.settle(id);
          this.notify('$/cancelRequest', { id });
          resolve(null);
        });
      }
      if (!this.write({ jsonrpc: '2.0', id, method, params })) {
        this.settle(id);
        reject(new Error('cannot write to the server'));
      }
    });
  }

  notify(method, params) {
    this.write({ jsonrpc: '2.0', method, params });
  }

  settle(id) {
    const entry = this.pending.get(id);
    this.pending.delete(id);
    if (entry && entry.cancel) entry.cancel.dispose();
    return entry;
  }

  dispatch(msg) {
    if (!msg || typeof msg !== 'object') return;
    if (typeof msg.method === 'string') {
      if (msg.id === undefined || msg.id === null) {
        this.handlers.onNotification(msg.method, msg.params);
      } else {
        this.answer(msg.id, msg.method, msg.params);
      }
      return;
    }
    const entry = this.settle(msg.id);
    if (!entry) return; // cancelled, or not ours
    if (msg.error) {
      const e = msg.error;
      entry.reject(new ResponseError(e.code, entry.method + ': ' + e.message, e.data));
    } else {
      entry.resolve(msg.result === undefined ? null : msg.result);
    }
  }

  answer(id, method, params) {
    let p;
    try {
      p = Promise.resolve(this.handlers.onRequest(method, params));
    } catch (e) {
      p = Promise.reject(e);
    }
    p.then(
      (result) => this.write({ jsonrpc: '2.0', id, result: result === undefined ? null : result }),
      (e) => this.write({
        jsonrpc: '2.0', id,
        error: { code: typeof e.code === 'number' ? e.code : -32603, message: String(e.message || e) },
      }));
  }

  // Fail every outstanding request (the server has gone).
  close(reason) {
    this.closed = true;
    for (const id of Array.from(this.pending.keys())) {
      const entry = this.settle(id);
      entry.reject(new Error(reason || 'the server stopped'));
    }
  }
}

module.exports = { MessageReader, Connection, ResponseError, encodeMessage, METHOD_NOT_FOUND };
