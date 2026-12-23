import { test } from 'node:test';
import assert from 'node:assert/strict';
import { fileTreeHtml, groupTreePaths, visibleTreePaths } from '../src/tree/file-tree-model.js';

const project = {
  'Cargo.toml': '',
  'ui/Search.ui': '',
  'components/Button.ui': '',
  'assets/icon.svg': '',
  'src/main.rs': '',
  'ui/Search.design.ui': '',
  'README.md': '',
};

test('a project with application forms hides its library and its images', () => {
  assert.deepEqual(visibleTreePaths(project), [
    'Cargo.toml',
    'ui/Search.ui',
    'src/main.rs',
    'ui/Search.design.ui',
    'README.md',
  ]);
  // A component library has no ui/ folder, so everything is listed.
  const library = { 'components/Button.ui': '', 'assets/icon.svg': '', 'README.md': '' };
  assert.deepEqual(visibleTreePaths(library), Object.keys(library));
});

test('the filter matches any part of the path, ignoring case', () => {
  assert.deepEqual(visibleTreePaths(project, 'SEARCH'), ['ui/Search.ui', 'ui/Search.design.ui']);
  assert.deepEqual(visibleTreePaths(project, 'src/'), ['src/main.rs']);
  assert.deepEqual(visibleTreePaths(project, 'button'), [], 'a hidden file is not found either');
  assert.deepEqual(visibleTreePaths(project, 'nothing'), []);
});

test('paths are grouped by folder in the order folders first appear', () => {
  assert.deepEqual(groupTreePaths(visibleTreePaths(project)), {
    folders: [
      ['ui', ['ui/Search.ui', 'ui/Search.design.ui']],
      ['src', ['src/main.rs']],
    ],
    rootFiles: ['Cargo.toml', 'README.md'],
  });
  assert.deepEqual(groupTreePaths(['a/b/c.ui', 'a/d.ui']), {
    folders: [
      ['a/b', ['a/b/c.ui']],
      ['a', ['a/d.ui']],
    ],
    rootFiles: [],
  });
  // A folder named like a property of every object is still a folder.
  assert.deepEqual(groupTreePaths(['constructor/x.ui']).folders, [
    ['constructor', ['constructor/x.ui']],
  ]);
});

test('rows mark the selected file, the kind of file and escape names', () => {
  const html = fileTreeHtml(['ui/Search.ui', 'src/main.rs', 'Cargo.toml'], 'src/main.rs');
  assert.match(html, /class="file active"[^>]*data-path="src\/main.rs"><span class="rust">R/);
  assert.match(html, /class="file root-file "[^>]*data-path="Cargo.toml"/);
  assert.ok(html.includes('<span class="ui">◇</span>Search.ui'));
  const hostile = fileTreeHtml(['<img src=x onerror=1>/"a".ui'], null);
  assert.ok(!hostile.includes('<img'), hostile);
  assert.ok(hostile.includes('&lt;img'), hostile);
  assert.ok(!/data-path="[^"]*"a"/.test(hostile), 'a quote does not end the attribute');
  assert.equal(fileTreeHtml([], null), '');
});

test('nested folders share prefixes and collapse independently by full path', () => {
  const html = fileTreeHtml(
    ['a/icons/x.ui', 'a/icons/y.ui', 'b/icons/x.ui'],
    null,
    new Set(['a/icons']),
  );
  assert.deepEqual(
    [...html.matchAll(/data-folder="([^"]+)"/g)].map(m => m[1]),
    ['a', 'a/icons', 'b', 'b/icons'],
  );
  assert.match(html, /data-folder="a\/icons" aria-expanded="false"[\s\S]*?role="group"[^>]*hidden/);
  assert.match(html, /data-folder="b\/icons" aria-expanded="true"/);
  assert.match(html, /aria-level="3"[^>]*data-path="b\/icons\/x.ui"/);
});
