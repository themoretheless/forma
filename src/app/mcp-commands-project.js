// @ts-check
import { validateProject } from '../workspace/browser-storage.js';
import { buildNativeRustExport } from '../workspace/native-export.js';

// Files are reachable from other files by attribute only — `#[design('./Name.design.ui')]` for a
// design file and `#[use('./theme.ui')]` for a shared component — so deleting one that is still
// referenced would leave a project that no longer compiles: the reference has to go first.
const FILE_ATTRIBUTE = /#\[(design|use)\(\s*'([^']+)'\s*\)\]/g;
function resolveProjectPath(componentPath, reference) {
  const parts = componentPath.split('/').slice(0, -1);
  for (const piece of reference.split('/')) {
    if (!piece || piece === '.') continue;
    if (piece === '..') parts.pop();
    else parts.push(piece);
  }
  return parts.join('/');
}
function fileConsumers(files, target) {
  const consumers = [];
  for (const [path, source] of Object.entries(files)) {
    if (path === target || !path.endsWith('.ui') || typeof source !== 'string') continue;
    FILE_ATTRIBUTE.lastIndex = 0;
    for (let found; (found = FILE_ATTRIBUTE.exec(source));) {
      if (resolveProjectPath(path, found[2]) === target) {
        consumers.push({ path, attribute: found[1] });
        break;
      }
    }
  }
  return consumers;
}
const referenceLabel = attribute => (attribute === 'design' ? 'назначен дизайном' : 'используется');

export function createProjectCommands(studio, helpers) {
  const { snapshot, requireFile, applyFiles } = helpers;
  return {
    ide_status() {
      return snapshot();
    },
    project_read() {
      return { ...studio.files };
    },
    project_export_native(args) {
      return buildNativeRustExport(studio.files, studio.entry, args);
    },
    file_read(args) {
      requireFile(args.path);
      return { path: args.path, content: studio.files[args.path] };
    },
    file_open(args) {
      requireFile(args.path);
      studio.open(args.path);
      return snapshot();
    },
    editor_fold(args) {
      studio.codeEditor.fold(args);
      return snapshot();
    },
    file_write(args) {
      const { files } = studio;
      if (typeof args.path !== 'string' || !args.path) throw Error('Invalid project path');
      validateProject({ [args.path]: args.content });
      if (Object.hasOwn(files, args.path) && args.expectedContent !== files[args.path])
        throw Error('File changed or expectedContent missing. Read it first.');
      files[args.path] = args.content;
      applyFiles();
      return snapshot();
    },
    // A file that is no longer part of the project: the write path's counterpart, so an agent does
    // not have to replace the whole project to drop one temporary file it created.
    file_delete(args) {
      const { files } = studio;
      if (typeof args.path !== 'string' || !args.path) throw Error('Invalid project path');
      requireFile(args.path);
      if (args.expectedContent !== undefined && args.expectedContent !== files[args.path])
        throw Error('File changed or expectedContent mismatch. Read it first.');
      const consumers = fileConsumers(files, args.path);
      if (consumers.length) {
        const label = referenceLabel(consumers[0].attribute);
        throw Error(
          `Нельзя удалить ${args.path}: он ${label} для ${consumers.map(item => item.path).join(', ')}`,
        );
      }
      const remaining = Object.keys(files).filter(path => path !== args.path);
      if (!remaining.length) throw Error('Нельзя удалить последний файл проекта');
      const isComponent = path => path.endsWith('.ui') && !path.endsWith('.design.ui');
      const fallback = remaining.find(isComponent) ?? remaining[0];
      // The preview needs a component: deleting the only one would leave the canvas without an entry.
      if (isComponent(args.path) && !remaining.some(isComponent))
        throw Error(`Нельзя удалить ${args.path}: в проекте не останется ни одного компонента`);
      delete files[args.path];
      // An open or split tab cannot outlive its file, and the preview entry has to move to a real
      // component: the first remaining .ui file is the one the project would open on reload.
      if (Array.isArray(studio.openTabs))
        studio.openTabs = studio.openTabs.filter(path => path !== args.path);
      if (Array.isArray(studio.splitTabs))
        studio.splitTabs = studio.splitTabs.filter(path => path !== args.path);
      if (studio.splitEntry === args.path) {
        studio.splitEntry = null;
        studio.splitScenario = null;
      }
      if (studio.entry === args.path) {
        studio.entry = fallback;
        studio.scenario = 0;
      }
      if (studio.active === args.path) studio.active = fallback;
      applyFiles();
      studio.renderTabs?.();
      studio.renderSplit?.();
      return snapshot();
    },
    project_replace(args) {
      const { files } = studio;
      if (
        JSON.stringify(Object.entries(files).sort()) !==
        JSON.stringify(Object.entries(args.expectedFiles).sort())
      )
        throw Error('Project changed. Read it first.');
      validateProject(args.files);
      studio.resetProjectEditing();
      const next = Object.fromEntries(Object.entries(args.files));
      studio.files = next;
      studio.active = Object.keys(next)[0];
      studio.entry = Object.keys(next).find(p => p.endsWith('.ui') && !p.endsWith('.design.ui'));
      studio.openTabs = studio.entry ? [studio.entry] : [];
      studio.splitTabs = [];
      studio.splitEntry = null;
      studio.splitScenario = null;
      studio.scenario = 0;
      applyFiles();
      return snapshot();
    },
  };
}
