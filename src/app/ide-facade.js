// @ts-check
import { DEFAULT_BACKEND, DEFAULT_PLATFORM, isBackend, isPlatform } from '../../protocol/enums.js';
import { designReferences, setDesignData } from '../compiler/design-data.js';
import { mountDevBridge } from '../shell/dev-bridge.js';
import { createIdeCommands } from './mcp-commands.js';
import { createProjectTrust } from '../shared/project-trust.js';

/** Connects the Studio IDE MCP command facade and dev-server HMR bridge. */
export function attachStudioBridges({
  $,
  hot,
  appState,
  commands,
  coordinator,
  compileQueue,
  services,
  liveSource,
  documentObj = document,
}) {
  const { workspace, output, editor, tree, inspector, canvas, preview } = services;
  const trust = createProjectTrust(message => globalThis.confirm?.(message) ?? false);
  appState.trust = trust;
  const ideCommand = createIdeCommands({
    $,
    hot,
    trust,
    compileComponents: preview.compileComponents,
    get files() {
      return appState.files;
    },
    set files(v) {
      appState.files = v;
    },
    get active() {
      return appState.active;
    },
    set active(v) {
      appState.active = v;
    },
    get entry() {
      return appState.entry;
    },
    set entry(v) {
      appState.entry = v;
    },
    get scenario() {
      return appState.scenario;
    },
    set scenario(v) {
      appState.scenario = v;
    },
    get openTabs() {
      return appState.openTabs;
    },
    set openTabs(v) {
      appState.openTabs = v;
    },
    get splitTabs() {
      return appState.splitTabs;
    },
    set splitTabs(v) {
      appState.splitTabs = v;
    },
    get splitEntry() {
      return appState.splitEntry;
    },
    set splitEntry(v) {
      appState.splitEntry = v;
    },
    get splitDirection() {
      return appState.splitDirection;
    },
    set splitDirection(v) {
      appState.splitDirection = v;
    },
    get splitScenario() {
      return appState.splitScenario;
    },
    set splitScenario(v) {
      appState.splitScenario = v;
    },
    get selected() {
      return appState.selected;
    },
    set selected(v) {
      appState.selected = v;
    },
    get logs() {
      return appState.logs;
    },
    set logs(v) {
      appState.logs = v;
    },
    get nativeSource() {
      return appState.nativeSource;
    },
    set nativeSource(v) {
      appState.nativeSource = v;
    },
    get nativeWindow() {
      return appState.nativeWindow;
    },
    get compiled() {
      return appState.compiled;
    },
    get state() {
      return appState.state;
    },
    get error() {
      return appState.error;
    },
    set error(message) {
      appState.error = message;
    },
    get mode() {
      return appState.mode;
    },
    get renderer() {
      return appState.renderer;
    },
    get backend() {
      return appState.backend ?? DEFAULT_BACKEND;
    },
    set backend(v) {
      if (isBackend(v)) preview.setBackend(v);
    },
    get platform() {
      return appState.platform ?? DEFAULT_PLATFORM;
    },
    set platform(v) {
      if (isPlatform(v)) preview.setPlatform(v);
    },
    get breakOn() {
      return preview.breakOn;
    },
    get pending() {
      return preview.pending;
    },
    get vectorPreview() {
      return preview.vectorPreview;
    },
    get controlTree() {
      return tree.controlTree;
    },
    get codeEditor() {
      return editor.codeEditor;
    },
    get spacingOverlay() {
      return canvas.spacingOverlay;
    },
    get rendererPicker() {
      return preview.rendererPicker;
    },
    open: coordinator.open,
    persist: workspace.persist,
    persistView: () => appState.persistView(),
    compile: preview.compile,
    flushCompile: compileQueue.flush,
    render: preview.render,
    renderTabs: preview.renderTabs,
    renderSplit: preview.renderSplit,
    output: output.output,
    select: coordinator.select,
    commitSource: coordinator.commitSource,
    designStateFile: tree.designStateFile,
    designStateEdit: tree.designStateEdit,
    resetProjectEditing: coordinator.resetProjectEditing,
    dispatch: preview.dispatch,
    liveSource,
    propertyInput: name =>
      Array.from(
        /** @type {NodeListOf<HTMLElement>} */ (documentObj.querySelectorAll('[data-prop]')),
      ).find(el => el.dataset.prop === name),
  });

  const devBridge = hot
    ? mountDevBridge(hot, {
        anchor: $('run'),
        trust,
        log: output.log,
        setDesignData,
        designReferences,
        ideCommand,
        registerCommand: (id, spec) => commands.register(id, spec),
        showNativeInspection: inspector.showNativeInspection,
        nativeStatus: preview.nativeStatus,
        get compiled() {
          return appState.compiled;
        },
        get files() {
          return appState.files;
        },
        showEvents() {
          appState.tab = 'events';
          output.syncTabs();
          output.output();
        },
        setError(message) {
          appState.error = message;
          output.output();
        },
        compile: () => preview.compile(),
        persist: workspace.persist,
      })
    : null;

  return { ideCommand, devBridge };
}
