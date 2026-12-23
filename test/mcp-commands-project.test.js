// Behaviour of the MCP project commands against a stand-in for the Studio.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { createProjectCommands } from '../src/app/mcp-commands-project.js';

const DEMO = "component Demo { Frame { Text { text: 'a'; } } }";

function studioWith(files = { 'ui/Demo.ui': DEMO, 'assets/icon.svg': '<svg/>' }) {
  const calls = [];
  const studio = {
    files: { ...files },
    entry: 'ui/Demo.ui',
    active: 'ui/Demo.ui',
    scenario: 3,
    open: path => calls.push(['open', path]),
    codeEditor: { fold: args => calls.push(['fold', args]) },
    resetProjectEditing: () => calls.push(['resetProjectEditing']),
  };
  const commands = createProjectCommands(studio, {
    snapshot: () => 'snapshot',
    requireFile: path => {
      if (!Object.hasOwn(studio.files, path)) throw Error(`No file ${path}`);
    },
    applyFiles: () => calls.push(['applyFiles']),
  });
  return { studio, commands, calls };
}

test('reading commands return copies and refuse unknown files', () => {
  const { commands, studio, calls } = studioWith();
  assert.equal(commands.ide_status(), 'snapshot');
  const project = commands.project_read();
  project['ui/Demo.ui'] = 'changed';
  assert.equal(studio.files['ui/Demo.ui'], DEMO, 'project_read returns a copy');

  assert.deepEqual(commands.file_read({ path: 'ui/Demo.ui' }), {
    path: 'ui/Demo.ui',
    content: DEMO,
  });
  assert.throws(() => commands.file_read({ path: 'ui/None.ui' }), /No file/);

  assert.equal(commands.file_open({ path: 'assets/icon.svg' }), 'snapshot');
  assert.throws(() => commands.file_open({ path: 'ui/None.ui' }), /No file/);
  assert.equal(commands.editor_fold({ line: 2 }), 'snapshot');
  assert.deepEqual(calls, [
    ['open', 'assets/icon.svg'],
    ['fold', { line: 2 }],
  ]);
});

test('file_write needs the current content of a file it replaces', () => {
  const { commands, studio, calls } = studioWith();
  const next = DEMO.replace("'a'", "'b'");

  assert.throws(
    () => commands.file_write({ path: 'ui/Demo.ui', content: next }),
    /expectedContent missing/,
  );
  assert.throws(
    () => commands.file_write({ path: 'ui/Demo.ui', content: next, expectedContent: 'stale' }),
    /File changed/,
  );
  assert.equal(studio.files['ui/Demo.ui'], DEMO);
  assert.deepEqual(calls, []);

  assert.equal(
    commands.file_write({ path: 'ui/Demo.ui', content: next, expectedContent: DEMO }),
    'snapshot',
  );
  assert.equal(studio.files['ui/Demo.ui'], next);
  // A new file needs no expected content.
  assert.equal(commands.file_write({ path: 'ui/Other.ui', content: DEMO }), 'snapshot');
  assert.equal(studio.files['ui/Other.ui'], DEMO);
  assert.deepEqual(calls, [['applyFiles'], ['applyFiles']]);

  for (const path of ['', 5, undefined])
    assert.throws(() => commands.file_write({ path, content: DEMO }), /Invalid project path/);
  for (const path of [
    '../outside.ui',
    'ui//Double.ui',
    'ui/./Dot.ui',
    '__proto__/x.ui',
    'ui\\Back.ui',
  ])
    assert.throws(() => commands.file_write({ path, content: DEMO }), /Недопустимый путь проекта/);
  assert.throws(
    () => commands.file_write({ path: 'ui/Number.ui', content: 5 }),
    /Ожидается JSON проекта/,
  );
  assert.equal(Object.keys(studio.files).length, 3, 'a refused write adds nothing');
});

test('project_replace swaps the whole project only against the project it was read from', () => {
  const { commands, studio, calls } = studioWith();
  const replacement = {
    'ui/Main.design.ui': "design Main { Text { key: 't'; text: 'x'; } }",
    'ui/Main.ui': "component Main { Frame { Text { key: 't'; text: 'm'; } } }",
  };

  assert.throws(
    () => commands.project_replace({ files: replacement, expectedFiles: { 'ui/Demo.ui': DEMO } }),
    /Project changed/,
  );
  assert.deepEqual(calls, []);

  // The comparison ignores the order of the files.
  const expectedFiles = { 'assets/icon.svg': '<svg/>', 'ui/Demo.ui': DEMO };
  assert.equal(commands.project_replace({ files: replacement, expectedFiles }), 'snapshot');
  assert.deepEqual(studio.files, replacement);
  assert.notEqual(studio.files, replacement, 'the project is copied, not adopted');
  assert.equal(studio.active, 'ui/Main.design.ui', 'the first file becomes active');
  assert.equal(studio.entry, 'ui/Main.ui', 'a design file is never the entry');
  assert.equal(studio.scenario, 0);
  assert.deepEqual(calls, [['resetProjectEditing'], ['applyFiles']]);
});

test('project_export_native builds the export from the entry file', () => {
  const { commands } = studioWith();
  const exported = commands.project_export_native({});
  assert.equal(typeof exported, 'object');
  assert.ok(Object.keys(exported).length > 0);
});

// A deleter drives the tab and entry state the real Studio hands over, so the harness owns those
// fields too; the shared `studioWith` above keeps the read/write cases minimal.
function deleteHarness(files, { entry = 'ui/A.ui', active = entry } = {}) {
  const calls = [];
  const studio = {
    files: { ...files },
    entry,
    active,
    selected: 'node',
    scenario: 2,
    openTabs: Object.keys(files),
    splitTabs: [Object.keys(files)[1] ?? Object.keys(files)[0]],
    splitEntry: Object.keys(files)[1] ?? Object.keys(files)[0],
    splitScenario: 1,
    open: path => {
      calls.push(['open', path]);
      studio.active = path;
    },
    persist: () => calls.push(['persist']),
    compile: force => calls.push(['compile', force]),
    renderTabs: () => calls.push(['tabs']),
    renderSplit: () => calls.push(['split']),
  };
  const commands = createProjectCommands(studio, {
    snapshot: () => ({ active: studio.active, entry: studio.entry }),
    requireFile: path => {
      if (!Object.hasOwn(studio.files, path)) throw Error(`No file ${path}`);
    },
    applyFiles: () => {
      studio.selected = null;
      studio.open(studio.active);
      studio.persist();
      studio.compile(true);
    },
  });
  return { studio, commands, calls };
}

test('file_delete drops the file, its tabs, and moves the entry to a real component', () => {
  const { studio, commands, calls } = deleteHarness(
    {
      'ui/A.ui': 'component A { }',
      'ui/B.ui': 'component B { }',
      'Cargo.toml': '[package]',
    },
    { entry: 'ui/B.ui', active: 'ui/B.ui' },
  );
  const status = commands.file_delete({ path: 'ui/B.ui' });
  assert.equal(Object.hasOwn(studio.files, 'ui/B.ui'), false);
  assert.deepEqual(studio.openTabs, ['ui/A.ui', 'Cargo.toml']);
  assert.deepEqual(studio.splitTabs, []);
  assert.equal(studio.splitEntry, null);
  assert.equal(studio.entry, 'ui/A.ui');
  assert.equal(studio.active, 'ui/A.ui');
  assert.equal(status.entry, 'ui/A.ui');
  assert.deepEqual(calls, [
    ['open', 'ui/A.ui'],
    ['persist'],
    ['compile', true],
    ['tabs'],
    ['split'],
  ]);
});

test('file_delete keeps the entry when another file goes away', () => {
  const { studio, commands } = deleteHarness({
    'ui/A.ui': 'component A { }',
    'ui/B.ui': 'component B { }',
  });
  commands.file_delete({ path: 'ui/B.ui' });
  assert.equal(studio.entry, 'ui/A.ui');
  assert.deepEqual(Object.keys(studio.files), ['ui/A.ui']);
});

test('file_delete refuses stale content, an unknown path, and the last file', () => {
  const { commands } = deleteHarness({
    'ui/A.ui': 'component A { }',
    'ui/B.ui': 'component B { }',
  });
  assert.throws(
    () => commands.file_delete({ path: 'ui/A.ui', expectedContent: 'stale' }),
    /expectedContent/,
  );
  assert.throws(() => commands.file_delete({ path: 'ui/Nope.ui' }), /No file/);
  const only = deleteHarness({ 'ui/A.ui': 'component A { }' });
  assert.throws(() => only.commands.file_delete({ path: 'ui/A.ui' }), /последний файл/);
  assert.ok(Object.hasOwn(only.studio.files, 'ui/A.ui'), 'the last file stays');
});

test('file_delete refuses a design file a component still references', () => {
  const { studio, commands } = deleteHarness({
    'ui/Panel.ui': "#[design('./Panel.design.ui')]\ncomponent Panel { Frame { width: 10; } }",
    'ui/Panel.design.ui': 'design Panel { }',
    'ui/Other.design.ui': 'design Other { }',
  });
  assert.throws(
    () => commands.file_delete({ path: 'ui/Panel.design.ui' }),
    /назначен дизайном для ui\/Panel\.ui/,
  );
  assert.ok(Object.hasOwn(studio.files, 'ui/Panel.design.ui'), 'the referenced file stays');
  // A design file nobody points at is a normal file.
  commands.file_delete({ path: 'ui/Other.design.ui' });
  assert.equal(Object.hasOwn(studio.files, 'ui/Other.design.ui'), false);
});

test('the design reference is resolved relative to the component that declares it', () => {
  const { commands } = deleteHarness({
    'ui/nested/Panel.ui':
      "#[design('../Panel.design.ui')]\ncomponent Panel { Frame { width: 10; } }",
    'ui/Panel.design.ui': 'design Panel { }',
  });
  assert.throws(
    () => commands.file_delete({ path: 'ui/Panel.design.ui' }),
    /назначен дизайном для ui\/nested\/Panel\.ui/,
  );
});

test('file_delete refuses a shared component that another file still uses', () => {
  const { studio, commands } = deleteHarness({
    'ui/Theme.ui': 'component Theme { }',
    'ui/Main.ui': "#[use('./Theme.ui')]\ncomponent Main { Frame { width: 10; } }",
  });
  assert.throws(
    () => commands.file_delete({ path: 'ui/Theme.ui' }),
    /используется для ui\/Main\.ui/,
  );
  assert.ok(Object.hasOwn(studio.files, 'ui/Theme.ui'));
});

test('file_delete keeps the last component even when other files remain', () => {
  const { studio, commands } = deleteHarness({
    'ui/Main.ui': 'component Main { }',
    'Cargo.toml': '[package]',
  });
  assert.throws(
    () => commands.file_delete({ path: 'ui/Main.ui' }),
    /не останется ни одного компонента/,
  );
  assert.ok(Object.hasOwn(studio.files, 'ui/Main.ui'));
  // A non-component file may still go: the entry stays where it is.
  commands.file_delete({ path: 'Cargo.toml' });
  assert.deepEqual(Object.keys(studio.files), ['ui/Main.ui']);
});
