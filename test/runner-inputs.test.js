import { test } from 'node:test';
import assert from 'node:assert/strict';
import { EventEmitter } from 'node:events';
import { createRustRunner } from '../rust-runner.js';

test('malformed runner requests report errors and release busy state without spawning', async () => {
  const messages = [];
  const runner = createRustRunner(message => messages.push(message));
  for (const payload of [null, undefined, [], {}, 42]) {
    await runner.run(payload);
    assert.equal(messages.at(-1).kind, 'error');
    assert.doesNotMatch(messages.at(-1).text, /уже запущен/);
  }
  assert.equal(messages.length, 5);
  runner.stop();
});

test('rust runner cleans up its temporary directory on process close and spawn error', async () => {
  const events = [],
    removed = [],
    children = [];
  const runner = createRustRunner(e => events.push(e), {
    async mkdtemp(prefix) {
      return `${prefix}${children.length + 1}`;
    },
    async mkdir() {},
    async writeFile() {},
    async rm(target, opts) {
      removed.push([target, opts]);
    },
    spawn() {
      const child = new EventEmitter();
      child.stdout = new EventEmitter();
      child.stderr = new EventEmitter();
      child.kill = () => {};
      children.push(child);
      return child;
    },
  });
  const files = {
    'Cargo.toml': '[package]\nname="a"\nversion="0.1.0"\n',
    'src/main.rs': 'fn main(){}',
  };
  await runner.run(files);
  assert.equal(removed.length, 0);
  children[0].emit('close', 0, null);
  assert.equal(removed.length, 1);
  assert.match(removed[0][0], /forma-rust-1$/);
  assert.deepEqual(removed[0][1], { recursive: true, force: true });

  await runner.run(files);
  children[1].emit('error', new Error('spawn failed'));
  assert.equal(removed.length, 2);
  assert.match(removed[1][0], /forma-rust-2$/);
});

test('rust runner enables native only for a native generated-form launch', async () => {
  const invocations = [],
    children = [];
  const runner = createRustRunner(() => {}, {
    async mkdtemp(prefix) {
      return `${prefix}${children.length + 1}`;
    },
    async mkdir() {},
    async writeFile() {},
    async rm() {},
    spawn(command, args) {
      invocations.push([command, args]);
      const child = new EventEmitter();
      child.stdout = new EventEmitter();
      child.stderr = new EventEmitter();
      child.kill = () => {};
      children.push(child);
      return child;
    },
  });
  const files = {
    'Cargo.toml':
      '[package]\nname="a"\nversion="0.1.0"\n[features]\nnative=["forma/native"]\n[dependencies]\nforma={path="../crates/forma"}\n',
    'src/main.rs': 'fn main(){}',
    'ui/Form.ui': "component Form { contextType:'crate::Vm'; Frame {} }",
  };
  await runner.run(files, { generated: true, native: true });
  assert.deepEqual(invocations[0][1].slice(0, 5), [
    'run',
    '--offline',
    '--features',
    'native',
    '--manifest-path',
  ]);
  children[0].emit('close', 0, null);
  await runner.run(files, { generated: true });
  assert.ok(!invocations[1][1].includes('--features'));
  children[1].emit('close', 0, null);
});

test('rust runner terminates the Unix process group and guards against stale close after error', async () => {
  const events = [],
    signals = [],
    spawns = [],
    children = [];
  const runner = createRustRunner(e => events.push(e), {
    platform: 'darwin',
    async mkdtemp(prefix) {
      return `${prefix}${children.length + 1}`;
    },
    async mkdir() {},
    async writeFile() {},
    async rm() {},
    kill(...args) {
      signals.push(args);
    },
    spawn(...args) {
      spawns.push(args);
      const child = new EventEmitter();
      child.pid = 200 + children.length;
      child.stdout = new EventEmitter();
      child.stderr = new EventEmitter();
      child.kill = sig => signals.push([child.pid, sig]);
      children.push(child);
      return child;
    },
  });
  const payload = {
    'Cargo.toml': '[package]\nname="a"\nversion="0.1.0"\n',
    'src/main.rs': 'fn main(){}',
  };
  await runner.run(payload);
  assert.equal(spawns[0][2].detached, true, 'rust must spawn detached on Unix');
  runner.stop();
  runner.stop();
  assert.deepEqual(signals, [[-200, 'SIGTERM']], 'rust must signal -pid once');
  children[0].emit('close', null, 'SIGTERM');

  // A spawn error followed by a stale close must not clear a newly started run.
  await runner.run(payload);
  children[1].emit('error', new Error('spawn failed'));
  await runner.run(payload);
  children[1].emit('close', -2, null);
  await runner.run(payload);
  assert.equal(spawns.length, 3, 'rust must keep third run busy despite stale close');
  assert.match(events.at(-1).text, /уже запущен/);
  children[2].emit('close', 0, null);
});

test('rust runner shares warm CARGO_TARGET_DIR and live-reloads generated forms safely', async () => {
  const spawns = [],
    signals = [],
    written = [],
    children = [];
  const runner = createRustRunner(() => {}, {
    platform: 'darwin',
    targetDir: '/tmp/forma-shared-target',
    async mkdtemp(prefix) {
      return `${prefix}${children.length + 1}`;
    },
    async mkdir() {},
    async writeFile(dest, content) {
      written.push([dest, content]);
    },
    async rm() {},
    kill(...args) {
      signals.push(args);
    },
    spawn(...args) {
      spawns.push(args);
      const child = new EventEmitter();
      child.pid = 500 + children.length;
      child.stdout = new EventEmitter();
      child.stderr = new EventEmitter();
      child.kill = sig => signals.push([child.pid, sig]);
      children.push(child);
      return child;
    },
  });

  const makeFiles = title => ({
    'Cargo.toml':
      '[package]\nname="a"\nversion="0.1.0"\n[features]\nnative=["forma/native"]\n[dependencies]\nforma={path="../crates/forma"}\n',
    'src/main.rs': 'fn main(){}',
    'ui/Form.ui': `component Form { contextType:'crate::Vm'; Frame { width: 200; height: 80; Text { text: '${title}'; } } }`,
  });

  await runner.run(makeFiles('v1'), {
    generated: true,
    native: true,
    backend: 'svet',
    platform: 'ios',
  });
  assert.equal(spawns.length, 1);
  assert.equal(spawns[0][2].env.CARGO_TARGET_DIR, '/tmp/forma-shared-target');

  // An invalid intermediate edit keeps the current window alive without signalling SIGTERM.
  assert.equal(runner.update({ ...makeFiles('broken'), 'ui/Form.ui': 'component Form {' }), false);
  assert.deepEqual(signals, []);

  // A valid update stops the old process group and launches the latest revision once it closes.
  assert.equal(runner.update(makeFiles('v2')), true);
  assert.equal(runner.update(makeFiles('v3')), true);
  const tick = () => new Promise(resolve => setImmediate(resolve));
  await tick();
  assert.deepEqual(signals, []);
  assert.equal(spawns[1][1][0], 'build');
  children[1].emit('close', 101);
  await tick();
  assert.deepEqual(signals, []);
  assert.equal(runner.running, true);
  assert.equal(runner.update(makeFiles('v4')), true);
  await tick();
  children[2].emit('close', 0);
  await tick();
  assert.deepEqual(signals, [[-500, 'SIGTERM']]);
  children[0].emit('close', null, 'SIGTERM');
  await tick();
  assert.equal(spawns[3][1][0], 'run');
  assert.deepEqual(spawns[3][1].slice(-5), ['--', '--backend', 'svet', '--platform', 'ios']);
  assert.equal(spawns[3][2].cwd, spawns[2][2].cwd);
  assert.equal(spawns[3][2].env.CARGO_TARGET_DIR, '/tmp/forma-shared-target');
  assert.ok(
    written.some(([dest, src]) => dest.endsWith('forma_generated.rs') && src.includes('v4')),
  );
  assert.equal(runner.update(makeFiles('v5')), true);
  runner.stop();
  children[3].emit('close', null, 'SIGTERM');
  await tick();
  assert.equal(spawns.length, 4);
});

test('rust runner type-checks the candidate on Windows and removes a rejected candidate directory', async () => {
  const spawns = [],
    removed = [],
    children = [];
  const runner = createRustRunner(() => {}, {
    platform: 'win32',
    targetDir: 'C:/forma-target',
    async mkdtemp(prefix) {
      return `${prefix}${children.length + 1}`;
    },
    async mkdir() {},
    async writeFile() {},
    async rm(directory) {
      removed.push(directory);
    },
    spawn(...args) {
      spawns.push(args);
      const child = new EventEmitter();
      child.pid = 700 + children.length;
      child.stdout = new EventEmitter();
      child.stderr = new EventEmitter();
      child.kill = () => {};
      children.push(child);
      return child;
    },
  });
  const files = title => ({
    'Cargo.toml':
      '[package]\nname="a"\nversion="0.1.0"\n[dependencies]\nforma={path="../crates/forma"}\n',
    'src/main.rs': 'fn main(){}',
    'ui/Form.ui': `component Form { contextType:'crate::Vm'; Frame { width: 200; height: 80; Text { text: '${title}'; } } }`,
  });
  const tick = () => new Promise(resolve => setImmediate(resolve));
  await runner.run(files('v1'), { generated: true });
  assert.equal(runner.update(files('v2')), true);
  await tick();
  assert.equal(spawns[1][1][0], 'check');
  const candidateDirectory = spawns[1][2].cwd;
  children[1].emit('close', 101);
  await tick();
  assert.deepEqual(removed, [candidateDirectory], 'a failed candidate leaves no directory behind');
  assert.equal(runner.running, true, 'the running window survives a rejected candidate');
  runner.stop();
  children[0].emit('close', null, 'SIGTERM');
  await tick();
});
