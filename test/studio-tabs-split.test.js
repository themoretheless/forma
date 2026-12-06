import { test } from 'node:test';
import assert from 'node:assert/strict';
import { createStudioState } from '../src/app/state.js';

function createMemoryHost(initial = {}) {
  const store = { ...initial };
  const makeStorage = prefix => ({
    getItem: key => (Object.hasOwn(store, prefix + key) ? store[prefix + key] : null),
    setItem: (key, val) => {
      store[prefix + key] = String(val);
    },
  });
  return {
    localStorage: makeStorage('local:'),
    sessionStorage: makeStorage('session:'),
    store,
  };
}

test('createStudioState initializes and persists openTabs and splitEntry', () => {
  const host = createMemoryHost();
  const state = createStudioState({
    host,
    getInitialProject: () => ({
      'ui/Before.ui': 'component Before { Frame {} }',
      'ui/After.ui': 'component After { Frame {} }',
      'ui/After.design.ui': 'design After {}',
    }),
  });

  assert.equal(state.entry, 'ui/Before.ui');
  assert.deepEqual(state.openTabs, ['ui/Before.ui']);
  assert.deepEqual(state.splitTabs, []);
  assert.equal(state.splitEntry, null);
  assert.equal(state.splitDirection, 'horizontal');

  state.splitTabs.push('ui/After.ui');
  state.splitEntry = 'ui/After.ui';
  state.splitDirection = 'vertical';
  state.persistView();

  const restored = createStudioState({
    host,
    getInitialProject: () => ({
      'ui/Before.ui': 'component Before { Frame {} }',
      'ui/After.ui': 'component After { Frame {} }',
      'ui/After.design.ui': 'design After {}',
    }),
  });

  assert.deepEqual(restored.openTabs, ['ui/Before.ui']);
  assert.deepEqual(restored.splitTabs, ['ui/After.ui']);
  assert.equal(restored.splitEntry, 'ui/After.ui');
  assert.equal(restored.splitDirection, 'vertical');
});

test('createStudioState filters missing or design files from restored openTabs and splitTabs', () => {
  const host = createMemoryHost({
    'local:forma-view': JSON.stringify({
      active: 'ui/Before.ui',
      entry: 'ui/Before.ui',
      openTabs: ['ui/Before.ui', 'ui/Missing.ui', 'ui/After.design.ui'],
      splitTabs: ['ui/Missing.ui', 'ui/After.design.ui'],
      splitEntry: 'ui/Missing.ui',
    }),
  });
  const state = createStudioState({
    host,
    getInitialProject: () => ({
      'ui/Before.ui': 'component Before { Frame {} }',
      'ui/After.ui': 'component After { Frame {} }',
      'ui/After.design.ui': 'design After {}',
    }),
  });

  assert.deepEqual(state.openTabs, ['ui/Before.ui']);
  assert.deepEqual(state.splitTabs, []);
  assert.equal(state.splitEntry, null);
});
