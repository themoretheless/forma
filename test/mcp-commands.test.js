import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { BACKENDS, PLATFORMS } from '../protocol/enums.js';
import {
  ALL_MCP_TOOL_NAMES,
  MCP_RUNTIME_TOOL_NAMES,
  MCP_TOOLS,
  MCP_TOOL_NAMES,
} from '../protocol/mcp-tools.js';
import { createIdeCommands } from '../src/app/mcp-commands.js';
import { squash } from './support/source-text.js';

const root = new URL('..', import.meta.url);
const read = path => readFileSync(new URL(path, root), 'utf8');

test('the shared protocol table, MCP server, and IDE bridge name the exact same commands', () => {
  const ide = createIdeCommands({});
  const commands = ide.commandNames();
  assert.ok(MCP_TOOL_NAMES.length >= 46, 'expected the full MCP tool catalog');
  assert.equal(new Set(MCP_TOOL_NAMES).size, MCP_TOOL_NAMES.length, 'a tool is registered twice');
  assert.deepEqual(
    MCP_TOOL_NAMES.filter(name => !commands.includes(name)),
    [],
    'registered with no handler',
  );
  assert.deepEqual(
    commands.filter(name => !MCP_TOOL_NAMES.includes(name)),
    [],
    'handled with no tool',
  );
  for (const tool of MCP_TOOLS) {
    assert.ok(tool.description.length > 0, `missing description on ${tool.name}`);
    assert.equal(typeof tool.readOnly, 'boolean', `missing readOnly flag on ${tool.name}`);
    assert.ok(
      ['project', 'design', 'runtime'].includes(tool.domain),
      `unexpected domain ${tool.domain} on ${tool.name}`,
    );
  }
  const rustProtocol = read('crates/forma-mcp/src/protocol.rs');
  assert.match(rustProtocol, /include_str!\("\.\.\/\.\.\/\.\.\/protocol\/mcp-tools\.json"\)/);
  assert.equal(
    new Set(ALL_MCP_TOOL_NAMES).size,
    ALL_MCP_TOOL_NAMES.length,
    'Studio and Runtime MCP tools must not overlap',
  );
  const runtimeMcpSource = read('crates/forma/src/mcp.rs');
  const runtimeBlock = /pub const RUNTIME_TOOL_NAMES:[^=]*=\s*&\[([^\]]+)\]/.exec(
    runtimeMcpSource,
  )?.[1];
  assert.ok(runtimeBlock, 'missing RUNTIME_TOOL_NAMES in crates/forma/src/mcp.rs');
  const rustRuntimeNames = [...runtimeBlock.matchAll(/"([^"]+)"/g)].map(m => m[1]);
  assert.deepEqual(rustRuntimeNames, MCP_RUNTIME_TOOL_NAMES);
  const appRun = MCP_TOOLS.find(tool => tool.name === 'app_run');
  assert.deepEqual(appRun.schema.backend.values, BACKENDS);
  assert.deepEqual(appRun.schema.platform.values, PLATFORMS);
});

test('every design state an agent can reach has a tool of its own', () => {
  assert.deepEqual(
    MCP_TOOL_NAMES.filter(name => name.startsWith('design_state')),
    [
      'design_states_read',
      'design_state_create',
      'design_state_rename',
      'design_state_delete',
      'design_state_property',
    ],
  );
});

test('typed app_run starts the Rust ViewModel without designer preview state', () => {
  const runtimeBridge = squash(read('src/app/mcp-commands-runtime.js'));
  assert.match(
    runtimeBridge,
    /if\(parse\(files\[entry\]\)\.defaults\.contextType\)\{.*?hot\.send\('forma:form-run',\{files,state,backend,platform,sessionTrust:true\}\)/,
  );
  assert.doesNotMatch(runtimeBridge, /hot\.send\('forma:form-run',\{files,state\}\)/);
});

/** A Studio with just enough state for the helpers every command shares. */
function facadeStudio(overrides = {}) {
  const calls = [];
  return {
    calls,
    files: { 'ui/Demo.ui': 'component Demo { }' },
    active: 'ui/Demo.ui',
    entry: 'ui/Demo.ui',
    scenario: -1,
    mode: 'design',
    error: null,
    selected: null,
    pending: null,
    breakOn: false,
    renderer: 'dom',
    compiled: { nodes: [{ start: 17, type: 'Frame', children: [] }], states: [{ name: 'empty' }] },
    open: path => calls.push(['open', path]),
    persist: () => calls.push(['persist']),
    compile: force => calls.push(['compile', force]),
    select: node => calls.push(['select', node.start]),
    ...overrides,
  };
}

test('the snapshot every command returns describes the Studio without leaking its objects', () => {
  const idle = createIdeCommands(facadeStudio())('ide_status');
  assert.deepEqual(idle, {
    active: 'ui/Demo.ui',
    entry: 'ui/Demo.ui',
    scenario: null,
    mode: 'design',
    error: null,
    selected: null,
    debug: { breakOn: false, paused: false, action: null },
    renderer: 'dom',
    backend: 'ask',
    platform: 'desktop',
    capabilities: { vectorRenderer: false, rustExecution: false, rustDap: false },
  });

  const busy = createIdeCommands(
    facadeStudio({
      scenario: 0,
      selected: { start: 17 },
      pending: { action: 'actions.go' },
      breakOn: true,
      backend: 'metal',
      platform: 'ios',
      vectorPreview: {},
      hot: { send() {} },
    }),
  )('ide_status');
  assert.equal(busy.scenario, 'empty');
  assert.equal(busy.selected, 17);
  assert.deepEqual(busy.debug, { breakOn: true, paused: true, action: 'actions.go' });
  assert.deepEqual([busy.backend, busy.platform], ['metal', 'ios']);
  assert.deepEqual(busy.capabilities, {
    vectorRenderer: true,
    rustExecution: true,
    rustDap: false,
  });
  // A scenario index past the compiled states reads as no scenario.
  assert.equal(createIdeCommands(facadeStudio({ scenario: 5 }))('ide_status').scenario, null);
});

test('shared lookups name what is missing and unknown commands are refused', () => {
  const studio = facadeStudio();
  const ide = createIdeCommands(studio);
  assert.throws(() => ide('no_such_command'), /Unknown IDE command: no_such_command/);
  assert.throws(() => ide('toString'), /Unknown IDE command/);
  assert.throws(() => ide('file_read', { path: 'ui/None.ui' }), /File not found: ui\/None.ui/);
  assert.throws(() => ide('file_read', { path: 'toString' }), /File not found/);
  assert.throws(
    () => ide('component_select', { start: 999 }),
    /Component not found; refresh component_tree/,
  );
  assert.equal(ide('component_select', { start: 17 }).selected, null);
  assert.deepEqual(studio.calls, [['select', 17]]);
});

test('a written file drops the selection, reopens the active file, saves and recompiles', () => {
  const studio = facadeStudio({ selected: { start: 17 } });
  const ide = createIdeCommands(studio);
  const result = ide('file_write', { path: 'ui/New.ui', content: 'component New { }' });
  assert.equal(studio.selected, null);
  assert.equal(result.selected, null);
  assert.deepEqual(studio.calls, [['open', 'ui/Demo.ui'], ['persist'], ['compile', true]]);
});

test('opencli.json exposes OpenCLI 0.1 metadata for every Studio and Runtime command', () => {
  const opencli = JSON.parse(read('protocol/opencli.json'));
  assert.equal(opencli.opencli, '0.1');
  assert.ok(opencli.info?.title);
  assert.ok(Array.isArray(opencli.commands));
  const names = opencli.commands.map(cmd => cmd.name);
  for (const required of ['opencli', 'list', 'search', 'execute', 'mcp', ...ALL_MCP_TOOL_NAMES]) {
    assert.ok(names.includes(required), `missing OpenCLI command ${required}`);
  }
});

test('a command that reads the view pays the owed compile first; a file write does not', () => {
  const studio = facadeStudio();
  let owed = true;
  studio.flushCompile = () => {
    if (owed) studio.compiled.nodes = [{ start: 40, type: 'Frame', children: [] }];
    owed = false;
  };
  const run = createIdeCommands(studio);
  run('file_read', { path: 'ui/Demo.ui' });
  assert.equal(owed, true);
  assert.equal(run('component_tree').nodes[0].start, 40);
  assert.equal(owed, false);
});

test('events_clear answers with the state after the owed compile', () => {
  const studio = facadeStudio();
  studio.output = () => {};
  studio.flushCompile = () => (studio.error = 'Parse error');
  assert.equal(createIdeCommands(studio)('events_clear').error, 'Parse error');
});
