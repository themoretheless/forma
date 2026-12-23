import { test } from 'node:test';
import assert from 'node:assert/strict';
import { rememberDocument } from '../src/editor/editor.js';
import { createEditorService } from '../src/editor/editor-service.js';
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

test('committing a batch validates the exact text and preserves a single undo step', t => {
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
  const file = 'Test.ui';
  const source = 'component Test { Frame { Button { x:9; } Button { x:8; } } }';
  const code = Object.assign(new EventTarget(), { value: source, before() {} });
  const { codeEditor, commitSource } = createEditorService({
    $: () => code,
    appState: { active: file, liveSource: () => code.value },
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
