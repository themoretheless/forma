// @ts-check
// What the file tree shows for a project: which files, in which folders, and the markup of the
// rows. Pure: it reads the file set and returns data or text, and touches no DOM.
import { escapeHtml } from '../shared/text.js';

/**
 * The files the tree lists. A project that has application forms under `ui/` keeps its library
 * (`components/`) and its images (`assets/`) out of the tree; `filter` narrows the rest by a
 * case-insensitive substring of the path.
 */
export function visibleTreePaths(files, filter = '') {
  const all = Object.keys(files),
    hasAppUi = all.some(path => path.startsWith('ui/')),
    shown = hasAppUi
      ? all.filter(path => !path.startsWith('components/') && !path.startsWith('assets/'))
      : all,
    needle = filter.toLowerCase();
  return needle ? shown.filter(path => path.toLowerCase().includes(needle)) : shown;
}

/** Splits paths into folders, in first-seen order, and the files at the project root. */
export function groupTreePaths(paths) {
  const folders = new Map(),
    rootFiles = [];
  for (const path of paths) {
    const slash = path.lastIndexOf('/');
    if (slash < 0) {
      rootFiles.push(path);
      continue;
    }
    const folder = path.slice(0, slash);
    if (!folders.has(folder)) folders.set(folder, []);
    folders.get(folder).push(path);
  }
  return { folders: [...folders], rootFiles };
}

function rowAttributes(level) {
  const indent = (level - 1) * 16;
  return `role="treeitem" aria-level="${level}" style="--indent:${indent}px;padding-left:${22 + indent}px!important"`;
}

function fileRow(path, selected, level) {
  const rust = path.endsWith('.rs'),
    config = path.endsWith('.toml');
  return `<button class="file ${level === 1 ? 'root-file ' : ''}${path === selected ? 'active' : ''}" ${rowAttributes(level)} draggable="true" data-path="${escapeHtml(path)}"><span class="${rust || config ? 'rust' : 'ui'}">${rust ? 'R' : config ? '⚙' : '◇'}</span>${escapeHtml(path.split('/').at(-1))}</button>`;
}

/** Render one branch per path prefix, keeping full paths for file operations. */
export function fileTreeHtml(paths, selected, collapsed = new Set()) {
  const branch = () => ({ folders: new Map(), files: [] });
  const root = branch();
  for (const path of paths) {
    let node = root;
    for (const part of path.split('/').slice(0, -1)) {
      if (!node.folders.has(part)) node.folders.set(part, branch());
      node = node.folders.get(part);
    }
    node.files.push(path);
  }
  function render(node, prefix, level) {
    let html = '';
    for (const [name, child] of node.folders) {
      const path = prefix + name;
      const expanded = !collapsed.has(path);
      html += `<button type="button" class="file folder-item" ${rowAttributes(level)} data-folder="${escapeHtml(path)}" aria-expanded="${expanded}">
        <svg aria-hidden="true" class="tree-chevron" viewBox="0 0 12 12" fill="none" stroke="currentColor"><path d="M4 2l4 4-4 4"/></svg>
        <svg aria-hidden="true" width="14" height="14" viewBox="0 0 16 16" fill="none" stroke="currentColor"><path d="M1 3h5l2 2h7v9H1zM1 7h14"/></svg>${escapeHtml(name)}</button>
        <div role="group" class="folder-children ${expanded ? 'expanded' : ''}" style="--guide-indent:${(level - 1) * 16}px" ${expanded ? '' : 'hidden'}><div class="folder-children-inner">${render(child, path + '/', level + 1)}</div></div>`;
    }
    return html + node.files.map(path => fileRow(path, selected, level)).join('');
  }
  return render(root, '', 1);
}
