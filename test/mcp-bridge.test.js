import { test } from 'node:test';
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { EventEmitter } from 'node:events';
import {
  copyFileSync,
  existsSync,
  mkdtempSync,
  readFileSync,
  rmSync,
  mkdirSync,
  writeFileSync,
  utimesSync,
} from 'node:fs';
import { createServer } from 'node:http';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { Client } from '@modelcontextprotocol/sdk/client/index.js';
import { StdioClientTransport } from '@modelcontextprotocol/sdk/client/stdio.js';
import { registerMcpBridge } from '../dev-server/mcp-bridge.js';
import { bridgeEndpoint, isBridgeUrl } from '../protocol/bridge.js';
import { ALL_MCP_TOOL_NAMES } from '../protocol/mcp-tools.js';
import { ensureMcpBinary, resolveMcpLaunch } from '../scripts/mcp-launch.mjs';

test('.mcp.json is portable and mcp-launch resolves platform binaries and staleness', () => {
  const repoRoot = fileURLToPath(new URL('..', import.meta.url));
  const raw = readFileSync(join(repoRoot, '.mcp.json'), 'utf8');
  assert.equal(raw.includes('/Users/'), false, '.mcp.json must not contain machine-local paths');
  const parsed = JSON.parse(raw).mcpServers.forma;
  assert.equal(parsed.command, 'node');
  assert.deepEqual(parsed.args, ['scripts/mcp-launch.mjs', '--code-mode']);

  const unixPlan = resolveMcpLaunch(repoRoot, {}, 'linux');
  assert.ok(unixPlan.binary.endsWith(join('target', 'release', 'forma-mcp')));
  assert.equal(unixPlan.bridge, join(repoRoot, '.forma', 'bridge.json'));

  const winPlan = resolveMcpLaunch(repoRoot, { FORMA_MCP_BRIDGE: 'custom/bridge.json' }, 'win32');
  assert.ok(winPlan.binary.endsWith(join('target', 'release', 'forma-mcp.exe')));
  assert.equal(winPlan.bridge, join(repoRoot, 'custom', 'bridge.json'));

  const missingPlan = resolveMcpLaunch(
    repoRoot,
    { FORMA_MCP_BIN: '.forma/nonexistent-forma-mcp' },
    'darwin',
  );
  assert.equal(missingPlan.stale, true);
});

test('MCP launcher checks both executables and embedded README changes', t => {
  const dir = mkdtempSync(join(tmpdir(), 'forma # mcp-'));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const bin = join(dir, 'target', 'release');
  mkdirSync(bin, { recursive: true });
  for (const platform of ['win32', 'linux']) {
    const ext = platform === 'win32' ? '.exe' : '';
    const mcp = join(bin, 'forma-mcp' + ext);
    const cli = join(bin, 'forma-cli' + ext);
    writeFileSync(mcp, '');
    assert.equal(resolveMcpLaunch(dir, {}, platform).stale, true);
    writeFileSync(cli, '');
    utimesSync(mcp, 1000, 1000);
    utimesSync(cli, 1000, 1000);
    const readme = join(dir, 'README.md');
    writeFileSync(readme, 'embedded');
    utimesSync(readme, 999, 999);
    assert.equal(resolveMcpLaunch(dir, {}, platform).stale, false);
    utimesSync(readme, 1001, 1001);
    assert.equal(resolveMcpLaunch(dir, {}, platform).stale, true);
  }
});

test('a successful launcher build marks both executables fresh even when cargo relinks one', t => {
  const dir = mkdtempSync(join(tmpdir(), 'forma-mcp-fresh-'));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const bin = join(dir, 'target', 'release');
  mkdirSync(bin, { recursive: true });
  const mcp = join(bin, 'forma-mcp'),
    cli = join(bin, 'forma-cli'),
    source = join(dir, 'README.md');
  for (const file of [mcp, cli, source]) writeFileSync(file, '');
  utimesSync(cli, 1000, 1000);
  utimesSync(source, 2000, 2000);
  utimesSync(mcp, 3000, 3000);
  assert.equal(resolveMcpLaunch(dir, {}, 'linux').stale, true);
  const builds = [];
  const plan = ensureMcpBinary(dir, {}, 'linux', (...args) => {
    builds.push(args);
    return { status: 0 };
  });
  assert.equal(builds.length, 1);
  assert.equal(plan.stale, false);
  assert.equal(resolveMcpLaunch(dir, {}, 'linux').stale, false);
});

test('the bridge is announced at the address the server actually listens on', () => {
  assert.deepEqual(bridgeEndpoint({ address: '127.0.0.1', family: 'IPv4', port: 5173 }), {
    url: 'http://127.0.0.1:5173/__forma_mcp',
    hosts: ['127.0.0.1:5173', 'localhost:5173'],
  });
  assert.deepEqual(bridgeEndpoint({ address: '::1', family: 'IPv6', port: 4000 }), {
    url: 'http://[::1]:4000/__forma_mcp',
    hosts: ['[::1]:4000', 'localhost:4000'],
  });
  assert.equal(
    bridgeEndpoint({ address: '0.0.0.0', family: 'IPv4', port: 8080 }).url,
    'http://127.0.0.1:8080/__forma_mcp',
  );
  assert.deepEqual(bridgeEndpoint({ address: '::', family: 'IPv6', port: 8080 }).hosts, [
    '127.0.0.1:8080',
    '[::1]:8080',
    'localhost:8080',
  ]);
});

test('a server that is not on loopback gets no bridge', () => {
  for (const address of [
    { address: '192.168.1.20', family: 'IPv4', port: 5173 },
    { address: 'fe80::1', family: 'IPv6', port: 5173 },
    '/tmp/forma.sock',
    null,
  ])
    assert.equal(bridgeEndpoint(address), null);
});

test('only a loopback bridge address is accepted from a descriptor', () => {
  for (const url of [
    'http://127.0.0.1:5173/__forma_mcp',
    'http://localhost:4000/__forma_mcp',
    'http://[::1]:4000/__forma_mcp',
  ])
    assert.equal(isBridgeUrl(url), true, url);
  for (const url of [
    'https://127.0.0.1:5173/__forma_mcp',
    'http://example.com:5173/__forma_mcp',
    'http://127.0.0.1.example.com:5173/__forma_mcp',
    'http://user@127.0.0.1:5173/__forma_mcp',
    'http://127.0.0.1:5173/__forma_mcp/../other',
    'http://127.0.0.1:5173/__forma_mcp?next=http://example.com',
    'http://127.0.0.1:5173/other',
    'not a url',
    undefined,
  ])
    assert.equal(isBridgeUrl(url), false, String(url));
});

/** A dev server double listening at `address`: its bridge route and its descriptor file. */
function listen(t, address) {
  const directory = mkdtempSync(join(tmpdir(), 'forma-bridge-'));
  t.after(() => rmSync(directory, { recursive: true, force: true }));
  const httpServer = new EventEmitter();
  httpServer.address = () => address;
  let handler;
  const server = {
    httpServer,
    ws: { on() {} },
    middlewares: { use: (_, registered) => (handler = registered) },
  };
  registerMcpBridge(server, directory);
  httpServer.emit('listening');
  t.after(() => httpServer.emit('close'));
  const request = async headers => {
    const response = { setHeader() {}, end: body => (response.body = JSON.parse(body)) };
    await handler({ method: 'POST', headers }, response);
    return response.statusCode;
  };
  return { request, descriptorPath: join(directory, 'bridge.json') };
}

test('requests are accepted only under the host and token the bridge announced', async t => {
  const { request, descriptorPath } = listen(t, {
    address: '127.0.0.1',
    family: 'IPv4',
    port: 4321,
  });
  const descriptor = JSON.parse(readFileSync(descriptorPath, 'utf8'));
  assert.equal(descriptor.url, 'http://127.0.0.1:4321/__forma_mcp');
  const authorization = `Bearer ${descriptor.token}`;

  // 503: past the checks, no IDE tab is connected in this test.
  assert.equal(await request({ authorization, host: '127.0.0.1:4321' }), 503);
  assert.equal(await request({ authorization, host: 'localhost:4321' }), 503);
  assert.equal(await request({ authorization, host: '127.0.0.1:5173' }), 403);
  assert.equal(await request({ authorization, host: 'example.com:4321' }), 403);
  assert.equal(await request({ authorization, host: '127.0.0.1:4321', origin: 'http://x' }), 403);
  assert.equal(await request({ authorization: 'Bearer wrong', host: '127.0.0.1:4321' }), 403);
});

test('a server off loopback announces nothing and refuses every request', async t => {
  const { request, descriptorPath } = listen(t, {
    address: '192.168.1.20',
    family: 'IPv4',
    port: 4321,
  });
  assert.equal(existsSync(descriptorPath), false);
  assert.equal(await request({ host: '192.168.1.20:4321' }), 403);
});

/** A dev server double with a connected IDE tab that records what the bridge sends it. */
function connected(t) {
  const directory = mkdtempSync(join(tmpdir(), 'forma-bridge-'));
  t.after(() => rmSync(directory, { recursive: true, force: true }));
  const httpServer = new EventEmitter();
  httpServer.address = () => ({ address: '127.0.0.1', family: 'IPv4', port: 4321 });
  const sockets = new EventEmitter();
  let handler;
  const currentClient = registerMcpBridge(
    {
      httpServer,
      ws: { on: (name, listener) => sockets.on(name, listener) },
      middlewares: { use: (_, registered) => (handler = registered) },
    },
    directory,
  );
  httpServer.emit('listening');
  const descriptorPath = join(directory, 'bridge.json');
  const { token } = JSON.parse(readFileSync(descriptorPath, 'utf8'));
  const tab = () => {
    const sent = [];
    return { sent, socket: { readyState: 1 }, send: (name, data) => sent.push([name, data]) };
  };
  /** Sends `chunks` as the body of a request and resolves with its status and JSON. */
  const post = (chunks, method = 'POST') => {
    const response = { setHeader() {} };
    const done = new Promise(resolve => {
      response.end = body => resolve({ status: response.statusCode, body: JSON.parse(body) });
    });
    const request = {
      method,
      headers: { authorization: `Bearer ${token}`, host: '127.0.0.1:4321' },
      async *[Symbol.asyncIterator]() {
        yield* chunks;
      },
    };
    handler(request, response);
    return done;
  };
  return { httpServer, sockets, post, tab, currentClient, descriptorPath };
}

/** Lets the bridge read the request body and forward the command. */
const forwarded = () => new Promise(resolve => setImmediate(resolve));

test('a letter split between two body chunks arrives intact', async t => {
  const { sockets, post, tab, httpServer } = connected(t);
  t.after(() => httpServer.emit('close'));
  const ide = tab();
  sockets.emit('forma:hello', {}, ide);
  const body = Buffer.from(JSON.stringify({ command: 'file_write', args: { text: 'Имя €' } }));
  const bytes = Array.from(body, byte => Buffer.from([byte]));
  const reply = post(bytes);
  await forwarded();
  const [, command] = ide.sent[0];
  assert.equal(command.args.text, 'Имя €');
  sockets.emit('forma:result', { id: command.id, result: 'ok' }, ide);
  assert.equal((await reply).status, 200);
});

test('a command goes to the connected tab and its result comes back', async t => {
  const { sockets, post, tab, currentClient, httpServer } = connected(t);
  t.after(() => httpServer.emit('close'));
  const ide = tab();
  sockets.emit('forma:hello', null, ide);
  assert.equal(currentClient(), ide);

  const reply = post(['{"command":"ide_', 'status","args":{}}']);
  await forwarded();
  assert.equal(ide.sent.length, 1);
  const [name, command] = ide.sent[0];
  assert.equal(name, 'forma:command');
  assert.deepEqual({ ...command, id: null }, { id: null, command: 'ide_status', args: {} });

  // A result from a tab that is not the client, or for another id, is ignored.
  sockets.emit('forma:result', { id: command.id, value: 'spoofed' }, tab());
  sockets.emit('forma:result', { id: 'unknown', value: 'stray' }, ide);
  sockets.emit('forma:result', { id: command.id, value: 'done' }, ide);
  assert.deepEqual(await reply, { status: 200, body: { id: command.id, value: 'done' } });
});

test('the first live tab stays the client until its socket closes', async t => {
  const { sockets, tab, currentClient, httpServer } = connected(t);
  t.after(() => httpServer.emit('close'));
  const first = tab(),
    second = tab();
  sockets.emit('forma:hello', null, first);
  sockets.emit('forma:hello', null, second);
  assert.equal(currentClient(), first);
  first.socket.readyState = 3;
  sockets.emit('forma:hello', null, second);
  assert.equal(currentClient(), second);
});

test('requests the bridge cannot forward are answered without reaching the tab', async t => {
  const { sockets, post, tab, httpServer } = connected(t);
  t.after(() => httpServer.emit('close'));
  assert.deepEqual(await post(['{}']), {
    status: 503,
    body: { error: 'Open the IDE browser tab first' },
  });
  const ide = tab();
  sockets.emit('forma:hello', null, ide);

  assert.deepEqual(await post(['{}'], 'GET'), { status: 405, body: { error: 'POST required' } });
  assert.equal((await post(['not json'])).status, 500);
  assert.deepEqual(await post(['x'.repeat(1_500_000), 'x'.repeat(600_000)]), {
    status: 413,
    body: { error: 'Request too large' },
  });
  assert.deepEqual(ide.sent, []);

  ide.socket.readyState = 3;
  assert.equal((await post(['{}'])).status, 503);
});

test('stopping the server fails commands in flight and removes the descriptor', async t => {
  const { sockets, post, tab, httpServer, descriptorPath } = connected(t);
  sockets.emit('forma:hello', null, tab());
  const reply = post(['{"command":"ide_status"}']);
  await forwarded();
  assert.equal(existsSync(descriptorPath), true);
  httpServer.emit('close');
  assert.deepEqual(await reply, { status: 500, body: { error: 'IDE server stopped' } });
  assert.equal(existsSync(descriptorPath), false);
});

test('a tab that never replies fails the command and a late reply is dropped', async t => {
  const { sockets, post, tab, httpServer } = connected(t);
  t.after(() => httpServer.emit('close'));
  const ide = tab();
  sockets.emit('forma:hello', null, ide);
  t.mock.timers.enable({ apis: ['setTimeout'] });
  const reply = post(['{"command":"file_write"}']);
  // The body is read on microtasks; the mocked clock leaves them alone.
  for (let turn = 0; turn < 10 && !ide.sent.length; turn++) await Promise.resolve();
  assert.equal(ide.sent.length, 1);
  t.mock.timers.tick(8_000);
  const { status, body } = await reply;
  assert.equal(status, 500);
  assert.match(body.error, /IDE did not reply\. Outcome may be unknown/);
  // The late result finds no pending command and is ignored.
  sockets.emit('forma:result', { id: ide.sent[0][1].id, value: 'late' }, ide);
});

test('forma-mcp binary works end-to-end over stdio with the official MCP SDK and HTTP bridge', async () => {
  const repoRoot = fileURLToPath(new URL('..', import.meta.url));
  const directory = mkdtempSync(join(tmpdir(), 'forma # mcp-sdk-e2e-'));
  const descriptorPath = join(directory, 'bridge.json');
  const sockets = new EventEmitter();
  let handler = null;
  const httpServer = createServer((req, res) => {
    if (req.url === '/__forma_mcp' && handler) {
      return handler(req, res);
    }
    res.statusCode = 404;
    res.end();
  });

  registerMcpBridge(
    {
      httpServer,
      ws: { on: (name, listener) => sockets.on(name, listener) },
      middlewares: { use: (_, registered) => (handler = registered) },
    },
    directory,
  );

  await new Promise(resolve => httpServer.listen(0, '127.0.0.1', resolve));

  const client = new Client({ name: 'forma-sdk-test', version: '1.0.0' });
  try {
    // Exercise the repo launcher itself from a path with URL-reserved characters.
    mkdirSync(join(directory, 'scripts'));
    for (const script of ['mcp-launch.mjs', 'versions.mjs'])
      copyFileSync(join(repoRoot, 'scripts', script), join(directory, 'scripts', script));
    execFileSync('cargo', ['build', '--quiet', '--locked', '-p', 'forma-mcp', '--bins'], {
      cwd: repoRoot,
    });
    const target = resolve(repoRoot, process.env.CARGO_TARGET_DIR || 'target');
    const release = join(directory, 'target', 'release');
    mkdirSync(release, { recursive: true });
    for (const name of ['forma-mcp', 'forma-cli']) {
      const exe = process.platform === 'win32' ? name + '.exe' : name;
      copyFileSync(join(target, 'debug', exe), join(release, exe));
    }
    await client.connect(
      new StdioClientTransport({
        command: process.execPath,
        args: [join(directory, 'scripts', 'mcp-launch.mjs')],
        cwd: repoRoot,
        env: {
          ...process.env,
          CARGO_TARGET_DIR: join(directory, 'target'),
          FORMA_MCP_BIN: join(
            release,
            process.platform === 'win32' ? 'forma-mcp.exe' : 'forma-mcp',
          ),
          FORMA_MCP_BRIDGE: descriptorPath,
        },
      }),
    );

    await client.ping();

    const listed = await client.listTools();
    assert.deepEqual(listed.tools.map(tool => tool.name).sort(), ['execute', 'search']);

    const catalog = await client.callTool({
      name: 'search',
      arguments: { limit: 100, includeSchema: false },
    });
    assert.equal(Boolean(catalog.isError), false);
    const catalogJson = JSON.parse(catalog.content[0].text);
    assert.deepEqual(
      catalogJson.tools.map(tool => tool.name).sort(),
      [...ALL_MCP_TOOL_NAMES].sort(),
    );

    const pipeline = await client.callTool({
      name: 'execute',
      arguments: {
        steps: [
          { tool: 'ui_status', as: 'status' },
          { tool: 'ui_click', args: { key: 'second' }, as: 'clicked' },
        ],
        return: {
          controls: '$status.controlCount',
          clicksAfter: '$clicked.clicksAfter',
        },
      },
    });
    assert.equal(Boolean(pipeline.isError), false);
    assert.deepEqual(JSON.parse(pipeline.content[0].text).result, {
      controls: 2,
      clicksAfter: 1,
    });

    const resource = await client.readResource({ uri: 'forma://language' });
    assert.match(resource.contents[0].text, /Forma/);
    const uiSource = await client.readResource({ uri: 'forma://ui/source' });
    assert.match(uiSource.contents[0].text, /component/);
    const uiStatusRes = await client.readResource({ uri: 'forma://ui/status' });
    assert.equal(JSON.parse(uiStatusRes.contents[0].text).controlCount, 2);

    const uiStatus = await client.callTool({ name: 'ui_status', arguments: {} });
    assert.equal(Boolean(uiStatus.isError), false);
    assert.equal(JSON.parse(uiStatus.content[0].text).controlCount, 2);

    const uiClick = await client.callTool({ name: 'ui_click', arguments: { key: 'first' } });
    assert.equal(Boolean(uiClick.isError), false);
    assert.equal(JSON.parse(uiClick.content[0].text).clicksAfter, 1);

    const missingTab = await client.callTool({ name: 'ide_status', arguments: {} });
    assert.equal(missingTab.isError, true);
    assert.match(missingTab.content[0].text, /Open the IDE browser tab first/);

    const ide = {
      socket: { readyState: 1 },
      send: (name, payload) => {
        if (name === 'forma:command') {
          queueMicrotask(() => {
            sockets.emit(
              'forma:result',
              {
                id: payload.id,
                result: { entry: 'ui/App.ui', active: 'ui/App.ui', command: payload.command },
                error: '',
              },
              ide,
            );
          });
        }
      },
    };
    sockets.emit('forma:hello', null, ide);

    const ok = await client.callTool({ name: 'ide_status', arguments: {} });
    assert.equal(Boolean(ok.isError), false);
    assert.deepEqual(JSON.parse(ok.content[0].text), {
      entry: 'ui/App.ui',
      active: 'ui/App.ui',
      command: 'ide_status',
    });

    // Legacy tools mode exposes all 58 tools directly when FORMA_MCP_MODE=tools.
    const legacyClient = new Client({ name: 'forma-sdk-legacy-test', version: '1.0.0' });
    try {
      await legacyClient.connect(
        new StdioClientTransport({
          command: 'cargo',
          args: [
            'run',
            '--quiet',
            '--locked',
            '--manifest-path',
            join(repoRoot, 'crates/forma-mcp/Cargo.toml'),
          ],
          cwd: repoRoot,
          env: { ...process.env, FORMA_MCP_BRIDGE: descriptorPath, FORMA_MCP_MODE: 'tools' },
        }),
      );
      const legacyTools = await legacyClient.listTools();
      assert.equal(legacyTools.tools.length, ALL_MCP_TOOL_NAMES.length);
      assert.deepEqual(
        legacyTools.tools.map(tool => tool.name).sort(),
        [...ALL_MCP_TOOL_NAMES].sort(),
      );
    } finally {
      await legacyClient.close().catch(() => {});
    }
  } finally {
    await client.close().catch(() => {});
    httpServer.closeAllConnections?.();
    await new Promise(resolve => httpServer.close(resolve));
    rmSync(directory, { recursive: true, force: true });
  }
});
