// The preview service against a stand-in page: how many times one edit links the project, and
// what reaches the native window. Counts do not depend on how busy the machine is.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { registerHooks } from 'node:module';
import { createComponentCompiler } from '../src/compiler/components.js';
import { createCompileQueue } from '../src/shared/compile-queue.js';

// Vite turns `?raw` into the file's text; Node only needs the import to resolve here.
registerHooks({
  load: (url, context, next) =>
    url.endsWith('?raw')
      ? { format: 'module', source: "export default '';", shortCircuit: true }
      : next(url, context),
});
const { createPreviewService } = await import('../src/preview/preview-service.js');

const ENTRY = 'ui/Demo.ui';
const markup = text =>
  `component Demo { Frame { width: 200; height: 80; Button { key: 'go'; text: '${text}'; x: 8; y: 8; width: 90; height: 30; } } }`;
const BUTTON = 'component Button { Rectangle { Text { text: props.text; } } }';
const measureText = (text, size) => [text.length * size * 0.5, size];

function element() {
  const node = {
    style: {},
    dataset: {},
    value: '',
    classList: { add() {}, remove() {}, toggle() {} },
  };
  for (const name of ['append', 'before', 'replaceChildren', 'setAttribute', 'add'])
    node[name] = () => {};
  return node;
}

async function studio(
  t,
  { renderer = 'vector', design = null, split = null, sideDesign = null } = {},
) {
  const option = Object.getOwnPropertyDescriptor(globalThis, 'Option');
  globalThis.Option = class {};
  t.after(() => {
    if (option) Object.defineProperty(globalThis, 'Option', option);
    else delete globalThis.Option;
  });
  const source = (design ? "#[design('./Demo.design.ui')]\n" : '') + markup('One');
  const files = {
    [ENTRY]: source,
    'components/Button.ui': BUTTON,
    ...(design ? { 'ui/Demo.design.ui': design } : {}),
    ...(split
      ? {
          'ui/Side.ui':
            (sideDesign ? "#[design('./Side.design.ui')]\n" : '') +
            markup('Side').replace('Demo', 'Side'),
        }
      : {}),
    ...(sideDesign ? { 'ui/Side.design.ui': sideDesign } : {}),
  };
  const appState = {
    files,
    entry: ENTRY,
    active: ENTRY,
    openTabs: [ENTRY],
    splitTabs: split ? ['ui/Side.ui'] : [],
    splitEntry: split ? 'ui/Side.ui' : null,
    splitDirection: 'horizontal',
    splitScenario: null,
    scenario: 0,
    state: {},
    compiled: null,
    selected: null,
    selectedPath: null,
    mode: 'design',
    renderer,
    designPresetName: 'original',
    nativeSource: null,
    nativeWindow: null,
    error: '',
    storageKey: key => key,
    persistView() {},
  };
  const links = [];
  const compiler = createComponentCompiler();
  const sent = [];
  const painted = [];
  const elements = new Map();
  const queue = createCompileQueue();
  const service = createPreviewService({
    $: id => {
      if (id.startsWith('preview-split') && !split) return null;
      if (!elements.has(id)) elements.set(id, element());
      return elements.get(id);
    },
    root: { querySelector: () => null },
    documentObj: { createElement: element },
    appState,
    compileQueue: queue,
    studioEvents: { emit() {} },
    hot: { send: (name, data) => sent.push([name, data]) },
    writeStorage() {},
    onSelectNode() {},
    onRenderInspector() {},
    onRefreshControlTree() {},
    onRefreshStatesPanel() {},
    onOutput() {},
    onLog() {},
    onSyncTabs() {},
    onUpdateLayoutInspector() {},
    onUpdateCanvasTools() {},
    onUpdateOverlays() {},
    captureSelection: () => null,
    restoreSelectionById: () => null,
    compileComponents: (...args) => {
      links.push(args[1]);
      return compiler(...args);
    },
    loadRuntime: async () => ({}),
    createVector: () => ({
      measureText,
      render: scene => (painted.push(scene.template), true),
      layoutSnapshot: () => ({ width: 200 }),
      destroy() {},
    }),
  });
  queue.bind(() => service.compile());
  if (renderer === 'vector') {
    service.initVector();
    await new Promise(resolve => setImmediate(resolve));
  } else service.compile(true);
  assert.equal(appState.error, '');
  const reset = () => (links.length = sent.length = painted.length = 0);
  const edit = text => {
    appState.files[ENTRY] = source.replace(markup('One'), markup(text));
    queue.soon();
    queue.flush();
    assert.equal(appState.error, '');
  };
  const fresh = (path = ENTRY, designState = null) => {
    const { source, template } = compiler(
      appState.files,
      path,
      path === ENTRY ? appState.state : {},
      { measureText, designState },
    );
    return { source, template };
  };
  const updates = () => sent.filter(([name]) => name === 'forma:vector-update').map(([, d]) => d);
  reset();
  return { appState, service, queue, sent, links, painted, reset, edit, fresh, updates };
}

test('one vector edit links the entry once and the native window gets that scene', async t => {
  const { edit, links, updates, fresh, appState } = await studio(t);
  appState.nativeWindow = 'running';
  edit('A longer label');
  assert.deepEqual(links, [ENTRY]);
  assert.deepEqual(updates(), [fresh()]);
  assert.equal(appState.nativeSource.source, appState.files[ENTRY]);
});

test('an unknown window still gets the update, a stopped or starting one does not', async t => {
  const { edit, updates, appState } = await studio(t);
  edit('Two');
  assert.equal(updates().length, 1);
  for (const status of ['stopped', 'starting']) {
    appState.nativeWindow = status;
    edit(status);
  }
  assert.equal(updates().length, 1);
});

test('a window that starts to listen receives the current scene once', async t => {
  const { appState, service, edit, updates, fresh, reset } = await studio(t);
  service.nativeStatus('starting');
  edit('While it was starting');
  assert.deepEqual(updates(), []);
  service.nativeStatus('running');
  assert.deepEqual(updates(), [fresh()]);
  reset();
  service.nativeStatus('stopped');
  assert.deepEqual(updates(), []);
  assert.equal(appState.nativeWindow, 'stopped');
});

test('the scene is shared only when the window shows the same one', async t => {
  const design = "design Demo { state 'busy' { Button { key: 'go'; text: 'Busy'; } } }";
  const { appState, edit, links, updates, fresh, reset } = await studio(t, { design });
  appState.nativeWindow = 'running';
  edit('Designed');
  assert.deepEqual(links, [ENTRY]);
  assert.deepEqual(updates(), [fresh(ENTRY, 'busy')]);

  reset();
  appState.mode = 'interact';
  edit('Interactive');
  assert.equal(links.length, 2, 'the interactive preview leaves design files out');
  assert.deepEqual(updates(), [fresh(ENTRY, 'busy')]);

  reset();
  appState.mode = 'design';
  appState.designPresetName = 'long';
  edit('Preset');
  assert.equal(links.length, 2, 'a preset is never sent to the window');
  assert.deepEqual(updates(), [fresh(ENTRY, 'busy')]);
});

test('a canvas gesture shows the scene it was checked with', async t => {
  const { appState, service, queue, links, painted, fresh } = await studio(t);
  const next = markup('Moved');
  const prepared = service.prepareEntry(next);
  assert.throws(() => service.prepareEntry(markup('x').replace('Button', 'Nothing')));
  links.length = 0;
  appState.files[ENTRY] = next;
  queue.soon({ prepared });
  queue.flush();
  assert.deepEqual(links, []);
  assert.deepEqual(painted, [fresh().template]);

  // Another text, state or mode by the time of the compile makes the prepared scene stale.
  const stale = service.prepareEntry(markup('Stale'));
  links.length = 0;
  queue.soon({ prepared: stale });
  queue.flush();
  assert.deepEqual(links, [ENTRY]);
  assert.equal(painted.at(-1), fresh().template);
});

test('the split pane is linked once per edit and keeps the window it launched', async t => {
  const { appState, edit, links, updates, fresh, reset } = await studio(t, { split: true });
  appState.nativeWindow = 'stopped';
  edit('Two');
  assert.deepEqual(links, [ENTRY, 'ui/Side.ui']);
  reset();
  appState.nativeWindow = 'running';
  appState.nativeSource = { entry: 'ui/Side.ui', split: { designState: null } };
  edit('Three');
  assert.deepEqual(updates(), [fresh('ui/Side.ui')]);
  assert.equal(appState.nativeSource.entry, 'ui/Side.ui');
});

test('a window from the split pane survives the removal of the state it was launched in', async t => {
  const sideDesign = "design Side { state 'busy' { Button { key: 'go'; text: 'Busy'; } } }";
  const { appState, edit, updates, fresh, reset } = await studio(t, { split: true, sideDesign });
  appState.nativeWindow = 'running';
  appState.nativeSource = { entry: 'ui/Side.ui', split: { designState: 'busy' } };
  edit('Two');
  assert.deepEqual(updates(), [fresh('ui/Side.ui', 'busy')]);
  reset();
  appState.files['ui/Side.design.ui'] = sideDesign.replace('busy', 'loading');
  edit('Three');
  assert.deepEqual(updates(), [fresh('ui/Side.ui')]);
});

test('a vector window that opens beside a typed form does not restart the form', async t => {
  const { appState, service, sent, updates, fresh } = await studio(t, { split: true });
  appState.trust = { granted: () => true };
  appState.compiled.defaults = { ...appState.compiled.defaults, contextType: 'crate::Vm' };
  service.nativeStatus('running');
  assert.deepEqual(sent, [], 'the form itself has no vector window');
  service.nativeStatus('stopped');
  appState.nativeSource = { entry: 'ui/Side.ui', split: { designState: null } };
  service.nativeStatus('running');
  assert.deepEqual(
    sent.map(([name]) => name),
    ['forma:vector-update'],
  );
  assert.deepEqual(updates(), [fresh('ui/Side.ui')]);
});
