// jqc VS Code extension: JSON/JSONC language support using `jqc-lsp` (LSP) and
// `jqc-fmt` (formatter).
//
// No external npm dependencies: the LSP client is a small JSON-RPC
// implementation over the language server's stdio pipes, and formatting
// invokes `jqc-fmt` as an external formatter (stdin → stdout).
'use strict';

const vscode = require('vscode');
const cp = require('child_process');

const OWNER = 'jqc';

class LspClient {
  constructor(command) {
    this.command = command;
    this.nextId = 1;
    this.pending = new Map();
    this.handlers = new Map();
    this.buf = Buffer.alloc(0);
    this.proc = null;
  }

  onNotification(method, handler) {
    this.handlers.set(method, handler);
  }

  start() {
    this.proc = cp.spawn(this.command, [], { stdio: ['pipe', 'pipe', 'pipe'] });
    this.proc.stdout.on('data', (chunk) => this._onData(chunk));
    this.proc.stderr.on('data', () => {});
    this.proc.on('error', (err) => this._failAll(err));
    this.proc.on('exit', () => this._failAll(new Error('jqc-lsp exited')));
    return this;
  }

  _failAll(err) {
    for (const { reject } of this.pending.values()) {
      reject(err);
    }
    this.pending.clear();
  }

  _send(msg) {
    const body = Buffer.from(JSON.stringify(msg), 'utf8');
    const header = Buffer.from(`Content-Length: ${body.length}\r\n\r\n`, 'ascii');
    this.proc.stdin.write(Buffer.concat([header, body]));
  }

  request(method, params) {
    const id = this.nextId++;
    return new Promise((resolve, reject) => {
      this.pending.set(id, { resolve, reject });
      this._send({ jsonrpc: '2.0', id, method, params });
    });
  }

  notify(method, params) {
    this._send({ jsonrpc: '2.0', method, params });
  }

  _onData(chunk) {
    this.buf = Buffer.concat([this.buf, chunk]);
    for (;;) {
      const headerEnd = this.buf.indexOf('\r\n\r\n');
      if (headerEnd === -1) return;
      const header = this.buf.slice(0, headerEnd).toString('ascii');
      const m = /Content-Length:\s*(\d+)/i.exec(header);
      const start = headerEnd + 4;
      if (!m) {
        this.buf = this.buf.slice(start);
        continue;
      }
      const len = parseInt(m[1], 10);
      if (this.buf.length < start + len) return;
      const body = this.buf.slice(start, start + len).toString('utf8');
      this.buf = this.buf.slice(start + len);
      let msg;
      try {
        msg = JSON.parse(body);
      } catch (e) {
        continue;
      }
      this._dispatch(msg);
    }
  }

  _dispatch(msg) {
    if (msg.id !== undefined && this.pending.has(msg.id)) {
      const { resolve, reject } = this.pending.get(msg.id);
      this.pending.delete(msg.id);
      if (msg.error) {
        reject(new Error(msg.error.message || 'LSP error'));
      } else {
        resolve(msg.result);
      }
      return;
    }
    const handler = this.handlers.get(msg.method);
    if (handler) handler(msg.params);
  }

  async stop() {
    try {
      await this.request('shutdown', null);
    } catch (e) {
      // ignore
    }
    try {
      this.notify('exit', null);
    } catch (e) {
      // ignore
    }
    if (this.proc) {
      this.proc.kill();
    }
  }
}

function formatWithExternal(command, text) {
  return new Promise((resolve, reject) => {
    const proc = cp.spawn(command, [], { stdio: ['pipe', 'pipe', 'pipe'] });
    const out = [];
    const err = [];
    proc.stdout.on('data', (d) => out.push(d));
    proc.stderr.on('data', (d) => err.push(d));
    proc.on('error', reject);
    proc.on('close', (code) => {
      if (code === 0) {
        resolve(Buffer.concat(out).toString('utf8'));
      } else {
        reject(
          new Error(
            Buffer.concat(err).toString('utf8') || `jqc-fmt exited with code ${code}`
          )
        );
      }
    });
    proc.stdin.end(Buffer.from(text, 'utf8'));
  });
}

function toRange(r) {
  return new vscode.Range(r.start.line, r.start.character, r.end.line, r.end.character);
}

function toRangeJson(r) {
  return {
    start: { line: r.start.line, character: r.start.character },
    end: { line: r.end.line, character: r.end.character },
  };
}

function isSupported(doc) {
  return doc.languageId === 'json' || doc.languageId === 'jsonc';
}

function docItem(doc) {
  return {
    uri: doc.uri.toString(),
    languageId: doc.languageId,
    version: doc.version,
    text: doc.getText(),
  };
}

function toDocumentSymbol(sym) {
  const ds = new vscode.DocumentSymbol(
    sym.name,
    '',
    sym.kind || 7,
    toRange(sym.range),
    toRange(sym.selectionRange || sym.range)
  );
  ds.children = (sym.children || []).map(toDocumentSymbol);
  return ds;
}

function toSelectionRange(sr) {
  return new vscode.SelectionRange(
    toRange(sr.range),
    sr.parent ? toSelectionRange(sr.parent) : undefined
  );
}

// State kept for tests / deactivate.
const state = { client: null, diagnostics: null, providers: {}, ready: null };

function activate(context) {
  const config = vscode.workspace.getConfiguration('jqc');
  const lspCommand = config.get('lspPath') || 'jqc-lsp';
  const fmtCommand = config.get('fmtPath') || 'jqc-fmt';

  const diagnostics = vscode.languages.createDiagnosticCollection(OWNER);
  context.subscriptions.push(diagnostics);
  state.diagnostics = diagnostics;

  const client = new LspClient(lspCommand);
  client.start();
  state.client = client;

  client.onNotification('textDocument/publishDiagnostics', (params) => {
    const uri = vscode.Uri.parse(params.uri);
    const diags = (params.diagnostics || []).map((d) => {
      const severity =
        d.severity === 1
          ? vscode.DiagnosticSeverity.Error
          : d.severity === 2
          ? vscode.DiagnosticSeverity.Warning
          : vscode.DiagnosticSeverity.Information;
      const diag = new vscode.Diagnostic(toRange(d.range), d.message, severity);
      diag.source = d.source || OWNER;
      return diag;
    });
    diagnostics.set(uri, diags);
  });

  const selector = [{ language: 'json' }, { language: 'jsonc' }];

  state.ready = client
    .request('initialize', {
      processId: process.pid,
      rootUri: vscode.workspace.rootPath || null,
      capabilities: {
        textDocument: {
          synchronization: { didSave: true },
          publishDiagnostics: {},
          hover: { contentFormat: ['markdown', 'plaintext'] },
          completion: { completionItem: { snippetSupport: true } },
          documentSymbol: { hierarchicalDocumentSymbolSupport: true },
          foldingRange: {},
          selectionRange: {},
          formatting: {},
          rangeFormatting: {},
        },
      },
      clientInfo: { name: 'jqc-vscode', version: '0.1.0' },
    })
    .then(() => {
      client.notify('initialized', {});
      for (const doc of vscode.workspace.textDocuments) {
        if (isSupported(doc)) {
          client.notify('textDocument/didOpen', { textDocument: docItem(doc) });
        }
      }
    });

  context.subscriptions.push(
    vscode.workspace.onDidOpenTextDocument((doc) => {
      if (isSupported(doc)) {
        client.notify('textDocument/didOpen', { textDocument: docItem(doc) });
      }
    }),
    vscode.workspace.onDidChangeTextDocument((ev) => {
      const doc = ev.document;
      if (isSupported(doc)) {
        client.notify('textDocument/didChange', {
          textDocument: { uri: doc.uri.toString(), version: doc.version },
          contentChanges: [{ text: doc.getText() }],
        });
      }
    }),
    vscode.workspace.onDidCloseTextDocument((doc) => {
      if (isSupported(doc)) {
        client.notify('textDocument/didClose', {
          textDocument: { uri: doc.uri.toString() },
        });
        diagnostics.delete(doc.uri);
      }
    }),
    vscode.workspace.onDidSaveTextDocument((doc) => {
      if (isSupported(doc)) {
        client.notify('textDocument/didSave', {
          textDocument: { uri: doc.uri.toString() },
        });
      }
    })
  );

  // Whole-document formatting through the external `jqc-fmt` formatter.
  state.providers.formatting = vscode.languages.registerDocumentFormattingEditProvider(
    selector,
    {
      async provideDocumentFormattingEdits(document) {
        const formatted = await formatWithExternal(fmtCommand, document.getText());
        const fullRange = new vscode.Range(
          document.positionAt(0),
          document.positionAt(document.getText().length)
        );
        return [vscode.TextEdit.replace(fullRange, formatted)];
      },
    }
  );
  context.subscriptions.push(state.providers.formatting);

  // Range formatting through `jqc-lsp`.
  state.providers.rangeFormatting =
    vscode.languages.registerDocumentRangeFormattingEditProvider(selector, {
      async provideDocumentRangeFormattingEdits(document, range) {
        const result = await client.request('textDocument/rangeFormatting', {
          textDocument: { uri: document.uri.toString() },
          range: toRangeJson(range),
          options: { tabSize: 2, insertSpaces: true },
        });
        return (result || []).map((e) => vscode.TextEdit.replace(toRange(e.range), e.newText));
      },
    });
  context.subscriptions.push(state.providers.rangeFormatting);

  // Hover.
  state.providers.hover = vscode.languages.registerHoverProvider(selector, {
    async provideHover(document, position) {
      const result = await client.request('textDocument/hover', {
        textDocument: { uri: document.uri.toString() },
        position: { line: position.line, character: position.character },
      });
      if (!result || !result.contents) return null;
      const value =
        typeof result.contents === 'string'
          ? result.contents
          : result.contents.value || '';
      return new vscode.Hover(
        new vscode.MarkdownString(value),
        result.range ? toRange(result.range) : undefined
      );
    },
  });
  context.subscriptions.push(state.providers.hover);

  // Completion.
  state.providers.completion = vscode.languages.registerCompletionItemProvider(
    selector,
    {
      async provideCompletionItems(document, position) {
        const result = await client.request('textDocument/completion', {
          textDocument: { uri: document.uri.toString() },
          position: { line: position.line, character: position.character },
        });
        const items = (result && result.items) || [];
        return items.map((it) => {
          const item = new vscode.CompletionItem(it.label, it.kind || 1);
          item.detail = it.detail;
          item.insertText = it.insertText !== undefined ? it.insertText : it.label;
          return item;
        });
      },
    },
    '"',
    ':',
    '.',
    '['
  );
  context.subscriptions.push(state.providers.completion);

  // Document symbols.
  state.providers.symbols = vscode.languages.registerDocumentSymbolProvider(
    selector,
    {
      async provideDocumentSymbols(document) {
        const result = await client.request('textDocument/documentSymbol', {
          textDocument: { uri: document.uri.toString() },
        });
        return (result || []).map(toDocumentSymbol);
      },
    }
  );
  context.subscriptions.push(state.providers.symbols);

  // Folding ranges.
  state.providers.folding = vscode.languages.registerFoldingRangeProvider(
    selector,
    {
      async provideFoldingRanges(document) {
        const result = await client.request('textDocument/foldingRange', {
          textDocument: { uri: document.uri.toString() },
        });
        return (result || []).map(
          (r) => new vscode.FoldingRange(r.startLine, r.endLine, r.kind)
        );
      },
    }
  );
  context.subscriptions.push(state.providers.folding);

  // Selection ranges.
  state.providers.selection = vscode.languages.registerSelectionRangeProvider(
    selector,
    {
      async provideSelectionRanges(document, positions) {
        const result = await client.request('textDocument/selectionRange', {
          textDocument: { uri: document.uri.toString() },
          positions: positions.map((p) => ({
            line: p.line,
            character: p.character,
          })),
        });
        return (result || []).map(toSelectionRange);
      },
    }
  );
  context.subscriptions.push(state.providers.selection);

  return state.ready;
}

async function deactivate() {
  if (state.client) {
    await state.client.stop();
    state.client = null;
  }
}

module.exports = {
  activate,
  deactivate,
  formatWithExternal,
  LspClient,
  state,
};
