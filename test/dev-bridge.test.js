// The MCP transport through the dev bridge: a command may answer synchronously or with a promise.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { mountDevBridge } from '../src/shell/dev-bridge.js';

function harness(ideCommand) {
  const sent = [];
  const handlers = new Map();
  const hot = {
    send: (event, payload) => sent.push([event, payload]),
    on: (event, listener) => handlers.set(event, listener),
    off: () => {},
    dispose: () => {},
  };
  const element = () => ({
    textContent: '',
    title: '',
    disabled: false,
    id: '',
    className: '',
    onclick: null,
    append() {},
    appendChild() {},
    addEventListener() {},
    setAttribute() {},
    style: {},
    classList: { add() {}, remove() {}, toggle() {} },
    remove() {},
    replaceWith() {},
    before() {},
  });
  const document = { createElement: element };
  const studio = {
    anchor: { before() {} },
    log() {},
    compile() {},
    persist() {},
    setError() {},
    showEvents() {},
    showNativeInspection() {},
    setDesignData() {},
    designReferences: () => [],
    files: {},
    ideCommand,
    trust: { revoke() {}, request: () => false },
  };
  mountDevBridge(hot, studio, {
    document,
    confirm: () => true,
    crypto: { randomUUID: () => 'fixed-id' },
    setTimeout,
    clearTimeout,
  });
  const command = handlers.get('forma:command');
  assert.equal(typeof command, 'function', 'the command transport is registered');
  const results = () => sent.filter(([event]) => event === 'forma:result');
  return { command, results };
}

test('a synchronous command answers through the bridge', () => {
  const { command, results } = harness((name, args) => ({ name, args }));
  command({ id: 'a', command: 'ide_status', args: {} });
  assert.deepEqual(results(), [
    ['forma:result', { id: 'a', result: { name: 'ide_status', args: {} } }],
  ]);
});

test('a promise answer is awaited, and a rejection becomes an error reply', async () => {
  const { command, results } = harness((name, args) => {
    if (name === 'slow') return new Promise(resolve => setTimeout(() => resolve(args), 5));
    throw Error('boom');
  });
  command({ id: 'b', command: 'slow', args: { width: 1440 } });
  command({ id: 'c', command: 'fails', args: {} });
  assert.deepEqual(results(), [['forma:result', { id: 'c', error: 'boom' }]]);
  await new Promise(resolve => setTimeout(resolve, 20));
  assert.deepEqual(results(), [
    ['forma:result', { id: 'c', error: 'boom' }],
    ['forma:result', { id: 'b', result: { width: 1440 } }],
  ]);
});

test('an answer into a closed socket does not throw in the page', () => {
  const handlers = new Map();
  const hot = {
    send: (event, payload) => {
      if (event === 'forma:result') throw Error('socket closed');
      void payload;
    },
    on: (event, listener) => handlers.set(event, listener),
    off: () => {},
    dispose: () => {},
  };
  const element = () => ({
    textContent: '',
    title: '',
    disabled: false,
    onclick: null,
    append() {},
    appendChild() {},
    addEventListener() {},
    setAttribute() {},
    style: {},
    classList: { add() {}, remove() {}, toggle() {} },
    remove() {},
    replaceWith() {},
    before() {},
  });
  const studio = {
    anchor: { before() {} },
    log() {},
    compile() {},
    persist() {},
    setError() {},
    showEvents() {},
    showNativeInspection() {},
    setDesignData() {},
    designReferences: () => [],
    files: {},
    ideCommand: name => (name === 'boom' ? Promise.reject(Error('nope')) : 'ok'),
    trust: { revoke() {}, request: () => false },
  };
  mountDevBridge(hot, studio, {
    document: { createElement: element },
    confirm: () => true,
    crypto: { randomUUID: () => 'fixed' },
    setTimeout,
    clearTimeout,
  });
  const command = handlers.get('forma:command');
  assert.doesNotThrow(() => command({ id: 'a', command: 'sync', args: {} }));
  assert.doesNotThrow(() => command({ id: 'b', command: 'boom', args: {} }));
});
