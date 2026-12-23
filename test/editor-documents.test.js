import { test } from 'node:test';
import assert from 'node:assert/strict';
import { rememberDocument } from '../src/editor/editor.js';
import { createEditorService } from '../src/editor/editor-service.js';
import { createCompileQueue } from '../src/shared/compile-queue.js';
import { sharedEdit } from '../src/inspector/bulk-edit.js';

test('remembered editor states are capped, evicting the least recently left file', () => {
  const documents = new Map();
  for (const path of ['a', 'b', 'c']) rememberDocument(documents, path, path.toUpperCase(), 2);
  assert.deepEqual([...documents.keys()], ['b', 'c']);
  rememberDocument(documents, 'b', 'B2', 2);
  rememberDocument(documents, 'd', 'D', 2);
  assert.deepEqual(
    [...documents.entries()],
    [
      ['b', 'B2'],
      ['d', 'D'],
    ],
    'leaving a file again refreshes it',
  );
});

/** The few browser globals the editor touches while its pane is closed. */
function closedPane(t) {
  // Keep the editor pane closed so the real CodeMirror state runs without a browser view.
  const saved = ['document', 'ResizeObserver', 'requestIdleCallback'].map(key => [
    key,
    Object.getOwnPropertyDescriptor(globalThis, key),
  ]);
  t.after(() => {
    for (const [key, descriptor] of saved) {
      if (descriptor) Object.defineProperty(globalThis, key, descriptor);
      else delete globalThis[key];
    }
  });
  globalThis.document = { createElement: () => ({}), getElementById: () => ({}) };
  globalThis.ResizeObserver = class {
    observe() {}
  };
  globalThis.requestIdleCallback = () => 0;
}

test('ten finished edits in a row are compiled with their own text, without a pause', async t => {
  closedPane(t);
  const file = 'Test.ui';
  const source = "component Test { Frame { Text { text: ''; } } }";
  const code = Object.assign(new EventTarget(), { value: source, before() {} });
  code.addEventListener('input', event => code.oninput(event));
  const appState = { active: file, files: { [file]: source }, liveSource: () => code.value };
  t.after(() => clearTimeout(appState.saveTimer));
  const timers = new Set();
  const queue = createCompileQueue({
    host: {
      setTimeout: () => timers.add(timers.size) && timers.size,
      clearTimeout: () => timers.clear(),
    },
  });
  const compiled = [];
  queue.bind(() => {
    queue.take();
    compiled.push(appState.files[file]);
  });
  const { codeEditor, commitSource, bindEvents } = createEditorService({
    $: () => code,
    appState,
    compileQueue: queue,
    onSaveStatus() {},
    onPersist() {},
  });
  bindEvents({ listen() {} });
  const expected = [];
  for (let i = 0; i < 10; i++) {
    const current = appState.files[file];
    const from = current.indexOf("'") + 1;
    commitSource({ file, source: current, from, to: from, insert: 'я'.repeat(i + 1) });
    expected.push(code.value);
    // A command answers right after the commit; an inspector field waits for the microtask.
    if (i % 2) queue.flush();
    else await null;
    await null;
  }
  assert.deepEqual(compiled, expected);
  // The canvas undoes the same way, one step per edit.
  for (const action of ['undo', 'redo']) {
    assert.ok(codeEditor[action]());
    queue.soon();
    await null;
    await null;
  }
  assert.deepEqual(compiled.slice(10), [expected[8], expected[9]]);
  assert.equal(timers.size, 0, 'nothing is left waiting for a pause');
});

test('committing a batch validates the exact text and preserves a single undo step', t => {
  closedPane(t);
  const file = 'Test.ui';
  const source = 'component Test { Frame { Button { x:9; } Button { x:8; } } }';
  const code = Object.assign(new EventTarget(), { value: source, before() {} });
  const { codeEditor, commitSource } = createEditorService({
    $: () => code,
    appState: { active: file, liveSource: () => code.value },
    compileQueue: createCompileQueue(),
  });
  const starts = [source.indexOf('Button'), source.lastIndexOf('Button')];
  const change = sharedEdit(source, starts, 'x', 100);
  const spec = { file, source, ...change };
  assert.throws(() => commitSource({ ...spec, insert: '{' }));
  assert.equal(code.value, source);
  commitSource(spec);
  assert.equal(code.value, source.replace(/x:\d/g, 'x:100'));
  assert.throws(() => commitSource(spec), /изменился/);
  assert.ok(codeEditor.undo());
  assert.equal(code.value, source);
  assert.ok(codeEditor.redo());
  assert.equal(code.value, source.replace(/x:\d/g, 'x:100'));
});
