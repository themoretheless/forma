import { test } from 'node:test';
import assert from 'node:assert/strict';
import { createCompileQueue } from '../src/shared/compile-queue.js';

/** A queue with a manual clock, whose compile takes the record like the preview does. */
function harness() {
  const timers = new Map();
  let id = 0;
  const queue = createCompileQueue({
    host: {
      setTimeout: run => (timers.set(++id, run), id),
      clearTimeout: key => timers.delete(key),
    },
  });
  const compiles = [];
  const compile = () => {
    const owed = queue.take();
    compiles.push({ reset: owed?.reset ?? false, prepared: owed?.prepared ?? null });
    for (const run of owed?.after ?? []) run();
  };
  queue.bind(compile);
  const tick = () => {
    for (const [key, run] of [...timers]) {
      timers.delete(key);
      run();
    }
  };
  return { queue, compiles, compile, tick, timers };
}

test('typing waits for the pause and compiles once', () => {
  const { queue, compiles, tick, timers } = harness();
  queue.typed();
  queue.typed(true);
  assert.equal(timers.size, 1);
  assert.deepEqual(compiles, []);
  tick();
  assert.deepEqual(compiles, [{ reset: true, prepared: null }]);
  assert.equal(queue.flush(), false, 'a timer that fired leaves nothing owed');
});

test('a finished edit compiles in a microtask, keeps the state and runs its follow-up after', async () => {
  const { queue, compiles, timers } = harness();
  const order = [];
  queue.typed(true);
  queue.soon({ after: () => order.push(compiles.length), prepared: 'scene' });
  assert.equal(timers.size, 0);
  assert.deepEqual(compiles, []);
  await null;
  assert.deepEqual(compiles, [{ reset: false, prepared: 'scene' }]);
  assert.deepEqual(order, [1]);
});

test('a flush pays the debt once and the microtask finds nothing left', async () => {
  const { queue, compiles } = harness();
  let ran = 0;
  queue.soon({ after: () => ran++ });
  assert.equal(queue.flush(), true);
  await null;
  assert.equal(compiles.length, 1);
  assert.equal(ran, 1);
});

test('typing after a finished edit drops the scene prepared for the older text', () => {
  const { queue, compiles } = harness();
  let ran = 0;
  queue.soon({ after: () => ran++, prepared: 'old' });
  queue.typed();
  queue.flush();
  assert.deepEqual(compiles, [{ reset: false, prepared: null }]);
  assert.equal(ran, 1, 'the follow-up is still owed');
});

test('a direct compile takes the owed one with it, and cancel forgets it', async () => {
  const { queue, compiles, compile, tick } = harness();
  queue.typed();
  compile();
  tick();
  assert.equal(compiles.length, 1);
  queue.soon();
  queue.cancel();
  await null;
  assert.equal(compiles.length, 1);
});
