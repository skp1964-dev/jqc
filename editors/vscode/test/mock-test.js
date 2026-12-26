// Headless test for the jqc VS Code extension.
//
// VS Code cannot be launched in a headless sandbox (Electron needs a display),
// so this test loads `extension.js` with a mocked `vscode` API and verifies:
//   - activation spawns `jqc-lsp` and completes the LSP initialize handshake
//   - didOpen / didChange / didClose document sync + diagnostics
//   - formatting via `jqc-fmt` (external formatter)
//   - range formatting, hover, completion, document symbols, folding ranges
//     and selection ranges via `jqc-lsp`
//   - deactivate shuts the server down
//
// Run with: node editors/vscode/test/mock-test.js
'use strict';

const Module = require('module');
const path = require('path');
const assert = require('assert');

// ── Mock vscode API ────────────────────────────────────────────────────────

class Position {
  constructor(line, character) { this.line = line; this.character = character; }
}
class Range {
  constructor(a, b, c, d) {
    this.start = new Position(a, b);
    this.end = new Position(c, d);
  }
}
class Diagnostic {
  constructor(range, message, severity) {
    this.range = range; this.message = message; this.severity = severity; this.source = '';
  }
}
const DiagnosticSeverity = { Error: 0, Warning: 1, Information: 2, Hint: 3 };
class TextEdit {
  constructor(range, newText) { this.range = range; this.newText = newText; }
  static replace(range, newText) { return new TextEdit(range, newText); }
}
class MarkdownString { constructor(value) { this.value = value; } }
class Hover { constructor(contents, range) { this.contents = contents; this.range = range; } }
class CompletionItem { constructor(label, kind) { this.label = label; this.kind = kind; } }
class DocumentSymbol {
  constructor(name, detail, kind, range, selectionRange) {
    this.name = name; this.detail = detail; this.kind = kind;
    this.range = range; this.selectionRange = selectionRange; this.children = [];
  }
}
class FoldingRange { constructor(start, end, kind) { this.start = start; this.end = end; this.kind = kind; } }
class SelectionRange { constructor(range, parent) { this.range = range; this.parent = parent; } }
class Uri {
  constructor(s) { this.s = s; }
  toString() { return this.s; }
  static parse(s) { return new Uri(s); }
}

const registry = {
  providers: {},
  diagnostics: new Map(),
  openHandlers: [],
  changeHandlers: [],
  closeHandlers: [],
  saveHandlers: [],
};

const vscode = {
  Position, Range, Diagnostic, DiagnosticSeverity, TextEdit, MarkdownString, Hover,
  CompletionItem, DocumentSymbol, FoldingRange, SelectionRange, Uri,
  workspace: {
    rootPath: undefined,
    textDocuments: [],
    getConfiguration: () => ({
      get: (key) => {
        if (key === 'lspPath') return process.env.JQC_LSP || 'jqc-lsp';
        if (key === 'fmtPath') return process.env.JQC_FMT || 'jqc-fmt';
        return undefined;
      },
    }),
    onDidOpenTextDocument: (h) => { registry.openHandlers.push(h); return { dispose() {} }; },
    onDidChangeTextDocument: (h) => { registry.changeHandlers.push(h); return { dispose() {} }; },
    onDidCloseTextDocument: (h) => { registry.closeHandlers.push(h); return { dispose() {} }; },
    onDidSaveTextDocument: (h) => { registry.saveHandlers.push(h); return { dispose() {} }; },
  },
  languages: {
    createDiagnosticCollection: () => ({
      set(uri, diags) { registry.diagnostics.set(uri.toString(), diags); },
      delete(uri) { registry.diagnostics.delete(uri.toString()); },
      dispose() {},
    }),
    registerDocumentFormattingEditProvider: (sel, p) => { registry.providers.formatting = p; return { dispose() {} }; },
    registerDocumentRangeFormattingEditProvider: (sel, p) => { registry.providers.rangeFormatting = p; return { dispose() {} }; },
    registerHoverProvider: (sel, p) => { registry.providers.hover = p; return { dispose() {} }; },
    registerCompletionItemProvider: (sel, p) => { registry.providers.completion = p; return { dispose() {} }; },
    registerDocumentSymbolProvider: (sel, p) => { registry.providers.symbols = p; return { dispose() {} }; },
    registerFoldingRangeProvider: (sel, p) => { registry.providers.folding = p; return { dispose() {} }; },
    registerSelectionRangeProvider: (sel, p) => { registry.providers.selection = p; return { dispose() {} }; },
  },
};

// Intercept require('vscode') so extension.js gets the mock.
const origLoad = Module._load;
Module._load = function (request, parent, isMain) {
  if (request === 'vscode') return vscode;
  return origLoad.apply(this, arguments);
};

// ── Helpers ────────────────────────────────────────────────────────────────

function makeDocument(text, languageId = 'jsonc', uri = 'file:///tmp/test.jsonc') {
  return {
    uri: Uri.parse(uri),
    languageId,
    version: 1,
    getText: () => text,
    positionAt(offset) {
      const before = text.slice(0, offset);
      const lines = before.split('\n');
      return new Position(lines.length - 1, lines[lines.length - 1].length);
    },
    withText(newText) {
      return makeDocument(newText, languageId, uri);
    },
  };
}

function waitFor(predicate, timeoutMs = 5000, what = 'condition') {
  return new Promise((resolve, reject) => {
    const start = Date.now();
    const timer = setInterval(() => {
      if (predicate()) {
        clearInterval(timer);
        resolve();
      } else if (Date.now() - start > timeoutMs) {
        clearInterval(timer);
        reject(new Error(`timeout waiting for ${what}`));
      }
    }, 25);
  });
}

function fireChange(doc) {
  for (const h of registry.changeHandlers) h({ document: doc });
}

// ── Tests ─────────────────────────────────────────────────────────────────

async function main() {
  const ext = require(path.join(__dirname, '..', 'extension.js'));
  const context = { subscriptions: [] };

  const validText = '{"a": 1, "b": {"c": 2}}';
  const doc = makeDocument(validText);
  vscode.workspace.textDocuments.push(doc);

  // 1. activate(): spawns jqc-lsp and completes initialize.
  await ext.activate(context);
  assert.ok(ext.state.client && ext.state.client.proc, 'jqc-lsp process should be spawned');
  console.log('ok  activate: jqc-lsp spawned and initialized');

  // 2. didOpen for the already-open document -> empty diagnostics.
  await waitFor(() => registry.diagnostics.has(doc.uri.toString()),
    5000, 'didOpen diagnostics');
  assert.deepStrictEqual(registry.diagnostics.get(doc.uri.toString()), []);
  console.log('ok  didOpen: diagnostics published (empty for valid JSONC)');

  // 3. didChange with invalid JSON -> diagnostics reported.
  const broken = doc.withText('{"a": ');
  broken.version = 2;
  fireChange(broken);
  await waitFor(() => registry.diagnostics.get(doc.uri.toString()).length === 1,
    5000, 'invalid JSON diagnostics');
  const diag = registry.diagnostics.get(doc.uri.toString())[0];
  assert.ok(diag.message && diag.message.length > 0, 'diagnostic message should not be empty');
  assert.strictEqual(diag.source, 'jqc');
  console.log('ok  didChange: invalid JSON reported:', JSON.stringify(diag.message));

  // 4. didChange back to valid -> diagnostics cleared.
  fireChange(doc);
  await waitFor(() => registry.diagnostics.get(doc.uri.toString()).length === 0,
    5000, 'cleared diagnostics');
  console.log('ok  didChange: diagnostics cleared after fix');

  // 5. Formatting via jqc-fmt (external formatter).
  const unformatted = makeDocument('{"a":1,"b":[1,2]}', 'jsonc', 'file:///tmp/unformatted.jsonc');
  const edits = await registry.providers.formatting.provideDocumentFormattingEdits(unformatted);
  assert.strictEqual(edits.length, 1);
  assert.strictEqual(edits[0].newText, '{\n  "a": 1,\n  "b": [\n    1,\n    2\n  ]\n}\n');
  console.log('ok  formatting (jqc-fmt):', JSON.stringify(edits[0].newText));

  // 5b. Formatting preserves comments verbatim.
  const withComment = makeDocument('{"a":1// keep me\n}', 'jsonc', 'file:///tmp/comment.jsonc');
  const commentEdits = await registry.providers.formatting.provideDocumentFormattingEdits(withComment);
  assert.ok(commentEdits[0].newText.includes('// keep me'), 'comment must be preserved');
  console.log('ok  formatting (jqc-fmt): comment preserved');

  // 6. Range formatting via jqc-lsp.
  const rangeDoc = makeDocument('{\n  "a": {"x":1,"y":2},\n  "b": 3\n}', 'jsonc', 'file:///tmp/range.jsonc');
  fireChange(rangeDoc);
  await waitFor(() => registry.diagnostics.has(rangeDoc.uri.toString()), 5000, 'rangeDoc diagnostics');
  const rangeEdits = await registry.providers.rangeFormatting.provideDocumentRangeFormattingEdits(
    rangeDoc,
    new Range(1, 7, 1, 20)
  );
  assert.strictEqual(rangeEdits.length, 1);
  assert.ok(rangeEdits[0].newText.includes('"x": 1'), 'range should be formatted');
  console.log('ok  rangeFormatting (jqc-lsp):', JSON.stringify(rangeEdits[0].newText));

  // 7. Hover via jqc-lsp: hover over number 1 (line 0, char 7 of validText).
  const hover = await registry.providers.hover.provideHover(doc, new Position(0, 7));
  assert.strictEqual(hover.contents.value, 'Number: 1');
  console.log('ok  hover (jqc-lsp):', hover.contents.value);

  // 7b. Hover over the nested number 2 (line 0, char 20).
  const hover2 = await registry.providers.hover.provideHover(doc, new Position(0, 20));
  assert.strictEqual(hover2.contents.value, 'Number: 2');
  console.log('ok  hover (jqc-lsp) nested:', hover2.contents.value);

  // 8. Completion via jqc-lsp: after `"a": ` -> value completions.
  const compDoc = makeDocument('{"a": ', 'jsonc', 'file:///tmp/comp.jsonc');
  fireChange(compDoc);
  await waitFor(() => registry.diagnostics.has(compDoc.uri.toString()), 5000, 'compDoc diagnostics');
  const completions = await registry.providers.completion.provideCompletionItems(
    compDoc,
    new Position(0, 6)
  );
  const labels = completions.map((c) => c.label);
  assert.ok(labels.includes('null'), 'completion should include null');
  assert.ok(labels.includes('true'), 'completion should include true');
  console.log('ok  completion (jqc-lsp):', JSON.stringify(labels));

  // 9. Document symbols via jqc-lsp.
  const symbols = await registry.providers.symbols.provideDocumentSymbols(doc);
  assert.deepStrictEqual(symbols.map((s) => s.name), ['a', 'b']);
  assert.strictEqual(symbols[1].children.length, 1);
  assert.strictEqual(symbols[1].children[0].name, 'c');
  console.log('ok  documentSymbol (jqc-lsp):', JSON.stringify(symbols.map((s) => s.name)),
    'nested:', JSON.stringify(symbols[1].children.map((c) => c.name)));

  // 10. Folding ranges via jqc-lsp.
  const foldDoc = makeDocument('{\n  "a": [\n    1\n  ]\n}', 'jsonc', 'file:///tmp/fold.jsonc');
  fireChange(foldDoc);
  await waitFor(() => registry.diagnostics.has(foldDoc.uri.toString()), 5000, 'foldDoc diagnostics');
  const folds = await registry.providers.folding.provideFoldingRanges(foldDoc);
  assert.ok(folds.length >= 2, 'expected folding ranges for object and array');
  console.log('ok  foldingRange (jqc-lsp):', JSON.stringify(folds.map((f) => [f.start, f.end, f.kind])));

  // 11. Selection ranges via jqc-lsp.
  const selDoc = makeDocument('{\n  "a": {\n    "b": 1\n  }\n}', 'jsonc', 'file:///tmp/sel.jsonc');
  fireChange(selDoc);
  await waitFor(() => registry.diagnostics.has(selDoc.uri.toString()), 5000, 'selDoc diagnostics');
  const selections = await registry.providers.selection.provideSelectionRanges(
    selDoc,
    [new Position(2, 10)]
  );
  assert.strictEqual(selections.length, 1);
  let depth = 0;
  let cur = selections[0];
  while (cur) { depth++; cur = cur.parent; }
  assert.ok(depth >= 2, 'expected nested selection range chain');
  console.log('ok  selectionRange (jqc-lsp): chain depth', depth);

  // 12. didClose removes diagnostics.
  for (const h of registry.closeHandlers) h(doc);
  assert.ok(!registry.diagnostics.has(doc.uri.toString()), 'diagnostics should be cleared on close');
  console.log('ok  didClose: diagnostics removed');

  // 13. deactivate(): shutdown + exit.
  await ext.deactivate();
  assert.strictEqual(ext.state.client, null);
  console.log('ok  deactivate: jqc-lsp stopped');

  console.log('\nALL VSCODE EXTENSION TESTS PASSED');
}

main().catch((err) => {
  console.error('FAILED:', err);
  process.exit(1);
});
