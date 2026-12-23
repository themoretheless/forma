// @ts-check
import {
  designStatesSummary,
  stateCreateEdit,
  stateDeleteEdit,
  statePropertyEdit,
  stateRenameEdit,
} from '../compiler/design-states.js';
import {
  copyElement,
  insertElement,
  moveAmongSiblings,
  removeElement,
} from '../compiler/element-edit.js';
import { componentDeclarationEdit, readDeclarations } from '../compiler/component-declarations.js';
import { insertableControls } from '../compiler/control-catalog.js';
import { snapshotArtboard } from '../preview/artboard-snapshot.js';

export function createDesignCommands(studio, helpers) {
  const { $ } = studio;
  const { snapshot, requireFile, findNode } = helpers;

  function spliceComponent(command, args) {
    // All four splice the entry file the compiled tree came from, against its live text. The
    // splice reports the offset the new, moved or duplicated node takes — for a delete, the
    // parent that keeps the selection — and that is what the preview is asked to select:
    // without it the agent would have to re-read `component_tree` to find its own work.
    const { entry, error } = studio;
    const source = studio.liveSource(entry);
    if (error || source !== args.expectedContent)
      throw Error('Stale or invalid source. Read the entry file first.');
    findNode(args.start);
    const change =
      command === 'component_insert'
        ? insertElement(source, args.start, args.markup, false, args.side ?? 'auto')
        : command === 'component_move'
          ? moveAmongSiblings(source, args.start, args.target, args.side)
          : // A duplicate is the node's own text spliced back after itself, so the key uniquifying
            // the paste path does covers a copied `key:` too. The copy keeps the source's
            // coordinates: the bridge also runs on the HTML preview, where no scene measured an
            // offset to take, and `component_property` can move it from there.
            command === 'component_delete'
            ? removeElement(source, args.start)
            : insertElement(source, args.start, copyElement(source, args.start), false, 'after');
    // A move onto the slot the node already holds is a no-op the primitive reports as null.
    // The caller still gets the file text back, because that is the content its next write
    // has to quote as `expectedContent`.
    if (!change) return { start: args.start, content: source, changed: false };
    studio.commitSource({ file: entry, source, ...change, reselect: change.start });
    return {
      start: change.start,
      content: source.slice(0, change.from) + change.insert + source.slice(change.to),
      changed: true,
    };
  }

  return {
    designer_tree() {
      return studio.controlTree.snapshot();
    },
    designer_tree_view(args) {
      studio.controlTree.setView(args);
      return studio.controlTree.snapshot();
    },
    designer_tree_select(args) {
      studio.controlTree.selectId(args.id);
      return studio.controlTree.snapshot();
    },
    designer_tree_fold(args) {
      studio.controlTree.fold(args.id, args.collapsed);
      return studio.controlTree.snapshot();
    },
    preview_renderer(args) {
      studio.rendererPicker.value = args.renderer;
      studio.rendererPicker.onchange();
      return snapshot();
    },
    // A frame of the artboard for review: a browser cannot screenshot itself, so the page rasterizes
    // the frame it already paints and the MCP server writes the PNG when `outputPath` names one.
    async preview_snapshot(args) {
      const { dataUrl, width, height, scale } = await snapshotArtboard({ scale: args.scale });
      return { dataUrl, width, height, scale, renderer: studio.renderer, entry: studio.entry };
    },
    vector_status() {
      return studio.vectorPreview?.snapshot() ?? { ready: false };
    },
    preview_open(args) {
      requireFile(args.path);
      studio.entry = args.path;
      studio.scenario = 0;
      studio.compile(true);
      return snapshot();
    },
    preview_split(args) {
      if (args.path === null || args.path === undefined) {
        studio.splitTabs = [];
        studio.splitEntry = null;
        studio.splitScenario = null;
        studio.persistView?.();
        studio.renderTabs?.();
        studio.renderSplit?.();
        return snapshot();
      }
      requireFile(args.path);
      if (Array.isArray(studio.splitTabs) && !studio.splitTabs.includes(args.path)) {
        studio.splitTabs.push(args.path);
      }
      if (
        Array.isArray(studio.openTabs) &&
        studio.openTabs.length > 1 &&
        studio.openTabs.includes(args.path)
      ) {
        studio.openTabs = studio.openTabs.filter(t => t !== args.path);
        if (studio.entry === args.path) {
          studio.entry = studio.openTabs[0];
          studio.scenario = 0;
          studio.compile(true);
        }
      }
      if (studio.splitEntry !== args.path) studio.splitScenario = null;
      studio.splitEntry = args.path;
      if (args.direction === 'horizontal' || args.direction === 'vertical') {
        studio.splitDirection = args.direction;
      }
      if ('scenario' in args) studio.splitScenario = args.scenario ?? null;
      studio.persistView?.();
      studio.renderTabs?.();
      studio.renderSplit?.();
      return snapshot();
    },
    preview_scenario(args) {
      const { compiled } = studio;
      if (args.name === null) {
        if (!compiled?.states?.length) throw Error('The component has no design states');
        $('scenario').value = -1;
        $('scenario').onchange({ target: $('scenario') });
        return snapshot();
      }
      const index = (compiled?.states ?? []).findIndex(s => s.name === args.name);
      if (index < 0) throw Error('Design state not found');
      studio.scenario = index;
      $('scenario').value = index;
      $('scenario').onchange({ target: $('scenario') });
      return snapshot();
    },
    // Same target as the states panel: the file that panel authors, never an arbitrary design file
    // the entry does not use. An agent that wants another one edits it through file_write.
    design_states_read() {
      return designStatesSummary(studio.designStateFile().source);
    },
    design_state_create(args) {
      return studio.designStateEdit(
        source => stateCreateEdit(source, args.name),
        args.expectedContent,
      );
    },
    design_state_rename(args) {
      return studio.designStateEdit(
        source => stateRenameEdit(source, args.name, args.newName),
        args.expectedContent,
      );
    },
    design_state_delete(args) {
      return studio.designStateEdit(
        source => stateDeleteEdit(source, args.name),
        args.expectedContent,
      );
    },
    // The state block is named, not indexed, so a rename between the read and this call cannot land
    // a property in the wrong block; `null` is the base block, which is what the panel's own row is.
    design_state_property(args) {
      return studio.designStateEdit(
        source =>
          statePropertyEdit(
            source,
            args.state ?? null,
            args.type,
            args.key,
            args.property,
            args.value,
          ),
        args.expectedContent,
      );
    },
    preview_mode(args) {
      if (studio.mode !== args.mode) $('run').click();
      return snapshot();
    },
    preview_viewport(args) {
      $(args.device).click();
      $('preview').classList.toggle('light', args.theme === 'light');
      return snapshot();
    },
    component_tree() {
      return { entry: studio.entry, nodes: studio.compiled?.nodes ?? [], error: studio.error };
    },
    component_spacing() {
      return studio.spacingOverlay.read();
    },
    component_select(args) {
      if (studio.error) throw Error('Fix diagnostics before selecting compiled source');
      const node =
        args.stableId !== undefined ? findNode(args.start, args.stableId) : findNode(args.start);
      studio.select(node);
      return snapshot();
    },
    component_property(args) {
      const { files, entry, error } = studio;
      if (error || files[entry] !== args.expectedContent)
        throw Error('Stale or invalid source. Read entry file first.');
      const n =
        args.stableId !== undefined ? findNode(args.start, args.stableId) : findNode(args.start);
      if (!Object.hasOwn(n.props, args.property) || typeof n.props[args.property] === 'object')
        throw Error('Only existing literal properties are supported');
      if (typeof n.props[args.property] !== typeof args.value)
        throw Error('Property type mismatch');
      studio.select(n);
      const input = studio.propertyInput(args.property);
      if (!input) throw Error('Свойство недоступно для правки: включите исходный вид');
      input.value = String(args.value);
      input.onchange();
      // The row reports a refused value to a person; the caller of a command needs the same text.
      // The source is unchanged and valid, so the refusal must not block the commands after it.
      if (input.validationMessage) {
        studio.error = '';
        studio.output();
        throw Error(input.validationMessage);
      }
      studio.flushCompile?.();
      return snapshot();
    },
    // The component header had no command: `component_property` edits a control's property, so an
    // agent that needed `state`, `shortcut` or `tokens` rewrote the whole file. This splices one
    // declaration against the live text and reports the statement start for the next read. The
    // other splice commands are entry-scoped because the designer shows that tree; a declaration is
    // text next to the component, so a `path` can name any open file.
    component_declaration(args) {
      const { entry, error } = studio;
      const path = typeof args.path === 'string' && args.path.length ? args.path : entry;
      requireFile(path);
      if (path === entry && error)
        throw Error('Fix diagnostics before editing the entry component');
      const source = studio.liveSource(path);
      if (source !== args.expectedContent)
        throw Error('Stale or invalid source. Read the file first.');
      const change = componentDeclarationEdit(source, args);
      studio.commitSource({ file: path, source, ...change, reselect: change.start });
      return {
        start: change.start,
        content: source.slice(0, change.from) + change.insert + source.slice(change.to),
        changed: true,
      };
    },
    // The read side of the same surface: an agent asks what is declared instead of reading the
    // whole file, then edits by name with `component_declaration`.
    component_declarations_read(args) {
      const path = typeof args.path === 'string' && args.path.length ? args.path : studio.entry;
      requireFile(path);
      return { path, ...readDeclarations(studio.liveSource(path)) };
    },
    // The palette's own list, so an agent inserts exactly what a designer can insert.
    component_controls() {
      return insertableControls(studio.files);
    },
    component_insert(args) {
      return spliceComponent('component_insert', args);
    },
    component_move(args) {
      return spliceComponent('component_move', args);
    },
    component_delete(args) {
      return spliceComponent('component_delete', args);
    },
    component_duplicate(args) {
      return spliceComponent('component_duplicate', args);
    },
  };
}
