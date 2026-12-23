// @ts-check
import { loadVectorRuntime, createVectorPreview } from './vector-preview.js';
import { renderHtmlPreview } from './html-preview.js';
import { createPreviewDebugger } from './preview-debugger.js';
import {
  writePreviewBinding,
  executePreviewStateAction,
  matchPreviewShortcut,
} from './preview-state.js';
import { designPreset, collectionScenario } from './design-presets.js';
import { createComponentCompiler } from '../compiler/components.js';
import { evaluate } from '../compiler/component-semantics.js';
import {
  designStatePatch,
  lintDocument,
  parse,
  resolve,
  validateDesign,
} from '../compiler/language.js';
import { stampStableIds } from '../compiler/element-tree.js';
import { createLatestOnly } from '../shared/latest-only.js';
import { escapeHtml as esc } from '../shared/text.js';
import { studioEventTypes } from '../shared/studio-events.js';
import { nativeWindowOpen } from '../shared/native-window.js';

/** Resolve a state default; list/object literals are kept structured. */
const stateDefault = value => {
  if (Array.isArray(value)) return structuredClone(value);
  if (value && typeof value === 'object' && !('expression' in value) && !('expr' in value))
    return structuredClone(value);
  return resolve(value, {});
};

/**
 * Coordinates UI compilation, vector/HTML preview rendering, design presets, and debugger runtime.
 * @param {{ $: (id: string) => any, root?: Document | Element, appState: any, compileQueue?: any, studioCache: any, studioEvents: any, hot?: any, writeStorage: any, createShellRegion?: Function, onOpenFile?: (path: string) => void, onSelectNode: (node: any) => void, onRenderInspector: () => void, onRefreshControlTree: () => void, onRefreshStatesPanel: () => void, onOutput: () => void, onLog: (text: string) => void, onSyncTabs: () => void, onUpdateLayoutInspector: () => void, onUpdateCanvasTools: () => void, onUpdateOverlays: () => void, captureSelection: any, restoreSelectionById: any, documentObj?: Document, compileComponents?: any, loadRuntime?: () => Promise<any>, createVector?: (options: any) => any }} options
 */
export function createPreviewService({
  $,
  root = document,
  appState,
  compileQueue,
  studioCache,
  studioEvents,
  hot,
  writeStorage,
  createShellRegion,
  onOpenFile,
  onSelectNode,
  onRenderInspector,
  onRefreshControlTree,
  onRefreshStatesPanel,
  onOutput,
  onLog,
  onSyncTabs,
  onUpdateLayoutInspector,
  onUpdateCanvasTools,
  onUpdateOverlays,
  captureSelection,
  restoreSelectionById,
  documentObj = document,
  compileComponents = createComponentCompiler({ cache: studioCache }),
  loadRuntime = loadVectorRuntime,
  createVector = createVectorPreview,
}) {
  const vectorLoads = createLatestOnly();
  let vectorRuntime = null;
  let vectorPreview;
  let splitVectorPreview;
  let splitScale = 1;
  let splitZoomAnim = 0;
  let splitTopbarRegions = null;
  let splitCornerRegion = null;
  let splitCornerHost = null;
  let currentSplitStateNames = [];
  let previewRefreshPending = false;
  let draggedTab = null;

  const isUiEntryFile = p =>
    typeof p === 'string' && p.endsWith('.ui') && !p.endsWith('.design.ui');

  function syncOpenTabs() {
    const primary = Array.isArray(appState.openTabs)
      ? appState.openTabs.filter(p => p in appState.files && isUiEntryFile(p))
      : [];
    const secondary = Array.isArray(appState.splitTabs)
      ? appState.splitTabs.filter(p => p in appState.files && isUiEntryFile(p))
      : [];
    if (
      appState.entry &&
      isUiEntryFile(appState.entry) &&
      appState.entry in appState.files &&
      !primary.includes(appState.entry)
    ) {
      primary.push(appState.entry);
    }
    appState.openTabs = primary;
    appState.splitTabs = secondary;
    if (!secondary.length) {
      appState.splitEntry = null;
    } else if (!appState.splitEntry || !secondary.includes(appState.splitEntry)) {
      appState.splitEntry = secondary[0];
    }
  }

  function moveTabToPane(path, targetPane) {
    if (!path || !(path in appState.files) || !isUiEntryFile(path)) return;
    syncOpenTabs();
    if (targetPane === 'secondary') {
      if (!appState.splitTabs.includes(path)) appState.splitTabs.push(path);
      if (appState.splitEntry !== path) appState.splitScenario = null;
      appState.splitEntry = path;
      if (appState.openTabs.length > 1 && appState.openTabs.includes(path)) {
        appState.openTabs = appState.openTabs.filter(t => t !== path);
        if (appState.entry === path) {
          appState.entry = appState.openTabs[0];
          appState.scenario = 0;
          onOpenFile?.(appState.entry);
          compile(true);
          return;
        }
      }
      appState.persistView();
      renderTabs();
      renderSplit();
      return;
    }
    if (!appState.openTabs.includes(path)) appState.openTabs.push(path);
    appState.splitTabs = appState.splitTabs.filter(t => t !== path);
    if (appState.splitEntry === path) {
      appState.splitEntry = appState.splitTabs[0] ?? null;
      appState.splitScenario = null;
    }
    appState.entry = path;
    appState.scenario = 0;
    onOpenFile?.(path);
    compile(true);
  }

  function readSplitStates(splitPath) {
    const names = [];
    try {
      const doc = parse(appState.files[splitPath]);
      const base = splitPath.includes('/')
        ? splitPath.slice(0, splitPath.lastIndexOf('/') + 1)
        : '';
      for (const ref of doc.designs ?? []) {
        const designPath = base + String(ref).replace(/^\.\//, '');
        if (!(designPath in appState.files)) continue;
        const design = parse(appState.files[designPath]);
        for (const s of design.states ?? []) {
          if (s?.name && !names.includes(s.name)) names.push(s.name);
        }
      }
    } catch {}
    return names;
  }

  function destroySplitTopbar() {
    cancelAnimationFrame(splitZoomAnim);
    splitZoomAnim = 0;
    if (splitTopbarRegions) {
      splitTopbarRegions.title.destroy();
      splitTopbarRegions.states.destroy();
      splitTopbarRegions.run.destroy();
      splitTopbarRegions = null;
    }
    splitCornerRegion?.destroy();
    splitCornerRegion = null;
    splitCornerHost?.remove();
    splitCornerHost = null;
  }

  function updateSplitCorner() {
    const wrap = $('preview-split-wrap');
    if (!wrap || !vectorRuntime || !createShellRegion) return;
    if (!splitCornerRegion) {
      splitCornerHost = documentObj.createElement('div');
      splitCornerHost.className = 'canvas-corner';
      splitCornerRegion = createShellRegion({
        runtime: vectorRuntime,
        entry: 'ui/Corner.ui',
        className: 'forma-corner',
        onAction: (action, [target]) => {
          if (action !== 'zoom') return;
          if (target === 'out') animateSplitScale(splitScale * 0.8);
          else if (target === 'in') animateSplitScale(splitScale * 1.25);
          else if (target === 'reset') animateSplitScale(1);
          else if (target === 'fit') fitSplitCanvas();
        },
      });
      splitCornerHost.append(splitCornerRegion.element);
      wrap.append(splitCornerHost);
    }
    splitCornerRegion.update({
      zoomable: true,
      unsaved: false,
      unsavedText: '',
      unsavedWidth: 0,
      zoom: Math.round(splitScale * 100) + '%',
      problemsText: '0',
      problemsWidth: 30,
      bad: false,
    });
  }

  function setSplitScale(next) {
    const splitEl = $('preview-split');
    splitScale = Math.min(4, Math.max(0.25, next));
    if (splitEl) splitEl.style.zoom = splitScale === 1 ? '' : String(splitScale);
    updateSplitCorner();
  }

  function animateSplitScale(target) {
    cancelAnimationFrame(splitZoomAnim);
    splitZoomAnim = 0;
    const clamped = Math.min(4, Math.max(0.25, target));
    const reduced =
      typeof window !== 'undefined' &&
      window.matchMedia?.('(prefers-reduced-motion: reduce)')?.matches;
    if (reduced || Math.abs(clamped - splitScale) < 0.005) {
      setSplitScale(clamped);
      return;
    }
    const start = splitScale;
    const startedAt = performance.now();
    const duration = 160;
    const step = now => {
      const t = Math.min(1, (now - startedAt) / duration);
      const eased = 1 - (1 - t) ** 3;
      setSplitScale(start + (clamped - start) * eased);
      if (t < 1) splitZoomAnim = requestAnimationFrame(step);
      else splitZoomAnim = 0;
    };
    splitZoomAnim = requestAnimationFrame(step);
  }

  function fitSplitCanvas() {
    const canvasSplit = $('canvas-split');
    const splitEl = $('preview-split');
    if (!canvasSplit || !splitEl) return;
    const snap = splitVectorPreview?.layoutSnapshot?.();
    const prevZoom = splitScale || 1;
    const contentW = snap?.width || (splitEl.scrollWidth ? splitEl.scrollWidth / prevZoom : 0);
    const contentH = snap?.height || (splitEl.scrollHeight ? splitEl.scrollHeight / prevZoom : 0);
    if (!contentW || !contentH) {
      animateSplitScale(1);
      return;
    }
    const vw = Math.max(1, canvasSplit.clientWidth - 48);
    const vh = Math.max(1, canvasSplit.clientHeight - 48);
    animateSplitScale(Math.min(vw / contentW, vh / contentH));
  }

  function renderSplitStates(stateNames) {
    const bar = $('preview-split-states');
    if (!bar) return;
    currentSplitStateNames = stateNames;
    if (!vectorRuntime || !createShellRegion) {
      bar.replaceChildren();
      return;
    }
    bar.classList.add('forma-topbar');
    if (!splitTopbarRegions) {
      const title = createShellRegion({
        runtime: vectorRuntime,
        entry: 'ui/Title.ui',
        className: 'project-title',
        onAction: () => {},
      });
      const states = createShellRegion({
        runtime: vectorRuntime,
        entry: 'ui/States.ui',
        className: 'state-tabs',
        onAction: (action, args) => {
          if (action !== 'state') return;
          const idx = Number(args?.[0] ?? 0);
          appState.splitScenario = idx <= 0 ? null : (currentSplitStateNames[idx - 1] ?? null);
          appState.persistView();
          renderSplit();
        },
      });
      const run = createShellRegion({
        runtime: vectorRuntime,
        entry: 'ui/Run.ui',
        className: 'run-action',
        onAction: action => {
          if (action === 'mode') {
            $('run')?.click();
          } else if (action === 'launch') {
            const splitPath = appState.splitEntry;
            if (hot && splitPath && splitPath in appState.files) {
              try {
                appState.tab = 'events';
                onSyncTabs?.();
                onLog?.('Запуск нативного окна…');
                onOutput?.();
                const linked = compileComponents(
                  appState.files,
                  splitPath,
                  {},
                  {
                    ...(splitVectorPreview ? { measureText: splitVectorPreview.measureText } : {}),
                    designState: appState.splitScenario,
                  },
                );
                if (!nativeWindowOpen(appState.nativeWindow))
                  appState.nativeSource = {
                    ...nativeSourceOf(splitPath, parse(appState.files[splitPath]).nodes),
                    split: { designState: appState.splitScenario },
                  };
                const backend = appState.backend;
                const platform = appState.platform;
                hot.send('forma:vector-run', {
                  source: linked.source,
                  template: linked.template,
                  ...(backend && backend !== 'ask' ? { backend } : {}),
                  ...(platform && platform !== 'desktop' ? { platform } : {}),
                });
                return;
              } catch (e) {
                onLog?.(String(e?.message ?? e));
                onOutput?.();
                return;
              }
            }
            $('app-run')?.click();
          }
        },
      });
      splitTopbarRegions = { title, states, run };
      bar.replaceChildren(title.element, states.element, run.element);
    }
    const { title, states, run } = splitTopbarRegions;
    const projectTitle = appState.projectName || 'Forma';
    title.update({ title: projectTitle, titleWidth: title.measure(projectTitle, 13) + 24 });
    const tabs = stateNames.length
      ? [
          { label: 'Базовые значения', value: null },
          ...stateNames.map(n => ({ label: n, value: n })),
        ].map((item, i) => ({
          id: i,
          label: item.label,
          selected: appState.splitScenario === item.value,
          width: states.measure(item.label, 12) + 20,
        }))
      : [];
    states.element.hidden = tabs.length < 2;
    states.update({ tabs });
    const modeText = appState.mode === 'design' ? 'Взаимодействие' : 'Дизайн';
    const launchText = 'Запустить';
    run.update({
      showMode: true,
      modeText,
      modeWidth: run.measure(modeText, 13) + 24,
      canLaunch: true,
      launchText,
      launchWidth: run.measure(launchText, 13) + 28,
    });
  }

  function renderSplit() {
    const container = $('preview-split-container');
    const divider = $('preview-split-divider');
    const dirBtn = $('preview-split-dir');
    const wrap = $('preview-split-wrap');
    const splitEl = $('preview-split');
    if (!wrap || !splitEl) return;
    syncOpenTabs();
    const splitPath = appState.splitEntry;
    if (!splitPath || !(splitPath in appState.files)) {
      wrap.hidden = true;
      if (divider) divider.hidden = true;
      container?.classList.remove('split-vertical');
      return;
    }
    const stateNames = readSplitStates(splitPath);
    if (appState.splitScenario && !stateNames.includes(appState.splitScenario)) {
      appState.splitScenario = null;
    }
    const isVertical = appState.splitDirection === 'vertical';
    wrap.hidden = false;
    if (divider) divider.hidden = false;
    container?.classList.toggle('split-vertical', isVertical);
    if (dirBtn) {
      dirBtn.innerHTML = isVertical
        ? '<svg viewBox="0 0 16 16" aria-hidden="true"><rect x="2.5" y="2.5" width="11" height="11" rx="2" fill="none" stroke="currentColor" stroke-width="1.4"/><line x1="8" y1="2.5" x2="8" y2="13.5" stroke="currentColor" stroke-width="1.4"/></svg>'
        : '<svg viewBox="0 0 16 16" aria-hidden="true"><rect x="2.5" y="2.5" width="11" height="11" rx="2" fill="none" stroke="currentColor" stroke-width="1.4"/><line x1="2.5" y1="8" x2="13.5" y2="8" stroke="currentColor" stroke-width="1.4"/></svg>';
      const dirTitle = isVertical
        ? 'Разделить горизонтально (слева / справа)'
        : 'Разделить вертикально (сверху / снизу)';
      dirBtn.title = dirTitle;
      dirBtn.setAttribute('aria-label', dirTitle);
      dirBtn.setAttribute('aria-pressed', String(isVertical));
      dirBtn.onclick = () => {
        appState.splitDirection = isVertical ? 'horizontal' : 'vertical';
        appState.persistView();
        renderTabs();
        renderSplit();
      };
    }
    splitEl.style.zoom = splitScale === 1 ? '' : String(splitScale);
    renderSplitStates(stateNames);
    updateSplitCorner();
    try {
      if (appState.renderer === 'vector') {
        if (!vectorRuntime || !appState.files['components/Button.ui']) return;
        splitVectorPreview ??= createVector({ runtime: vectorRuntime, onError: () => {} });
        const linked = compileComponents(
          appState.files,
          splitPath,
          {},
          {
            measureText: splitVectorPreview.measureText,
            designMode: true,
            designState: appState.splitScenario,
          },
        );
        splitVectorPreview.render({
          container: splitEl,
          ...linked,
          designMode: true,
          nodes: linked.previewNodes ?? [],
          selectedStart: null,
        });
        const snap = splitVectorPreview.layoutSnapshot?.();
        if (snap?.width) splitEl.style.width = `${snap.width}px`;
      } else {
        const parsed = parse(appState.files[splitPath]);
        renderHtmlPreview({
          preview: splitEl,
          compiled: parsed,
          state: {},
          files: appState.files,
          interactive: false,
          design: appState.splitScenario ? designStatePatch(parsed, appState.splitScenario) : null,
          onSelect: () => {},
          onEvent: () => {},
          onLog: () => {},
          onChange: () => {},
        });
      }
    } catch (e) {
      splitEl.textContent = String(e?.message ?? e);
    }
  }

  function renderPaneTabBar(tabBar, pane, tabs, activePath) {
    if (!tabBar) return;
    const isPrimary = pane === 'primary';
    if (!tabs.length) {
      tabBar.hidden = true;
      tabBar.replaceChildren();
      return;
    }
    tabBar.hidden = false;
    tabBar.replaceChildren();
    tabBar.ondragover = e => {
      if (!draggedTab) return;
      e.preventDefault();
      tabBar.classList.add('drop-active');
    };
    tabBar.ondragleave = () => tabBar.classList.remove('drop-active');
    tabBar.ondrop = e => {
      e.preventDefault();
      tabBar.classList.remove('drop-active');
      const payload = draggedTab;
      draggedTab = null;
      if (!payload || payload.pane === pane) return;
      moveTabToPane(payload.path, pane);
    };

    for (const path of tabs) {
      const item = documentObj.createElement('div');
      item.className = 'preview-tab';
      item.draggable = true;
      if (path === activePath) item.classList.add('active');
      item.ondragstart = e => {
        draggedTab = { path, pane };
        e.dataTransfer?.setData('text/plain', path);
      };
      item.ondragend = () => {
        draggedTab = null;
        $('preview-tabs')?.classList.remove('drop-active');
        $('preview-split-tabs')?.classList.remove('drop-active');
        const overlay = $('preview-drop-overlay');
        if (overlay) {
          overlay.hidden = true;
          delete overlay.dataset.zone;
        }
      };

      const mainBtn = documentObj.createElement('button');
      mainBtn.type = 'button';
      mainBtn.className = 'preview-tab-main';
      mainBtn.setAttribute('role', 'tab');
      mainBtn.setAttribute('aria-selected', String(path === activePath));
      mainBtn.title = path;
      mainBtn.textContent = path.split('/').pop() ?? path;
      mainBtn.onclick = () => {
        if (isPrimary) {
          if (appState.entry === path) {
            onOpenFile?.(path);
            return;
          }
          appState.entry = path;
          appState.scenario = 0;
          onOpenFile?.(path);
          compile(true);
        } else {
          if (appState.splitEntry !== path) appState.splitScenario = null;
          appState.splitEntry = path;
          appState.persistView();
          renderTabs();
          renderSplit();
        }
      };

      item.append(mainBtn);
      if (!isPrimary || tabs.length > 1) {
        const closeBtn = documentObj.createElement('button');
        closeBtn.type = 'button';
        closeBtn.className = 'preview-tab-close';
        closeBtn.title = 'Закрыть вкладку';
        closeBtn.textContent = '✕';
        closeBtn.onclick = () => {
          if (isPrimary) {
            appState.openTabs = tabs.filter(t => t !== path);
            if (appState.entry === path) {
              appState.entry = appState.openTabs[0];
              appState.scenario = 0;
              onOpenFile?.(appState.entry);
              compile(true);
              return;
            }
          } else {
            appState.splitTabs = tabs.filter(t => t !== path);
            if (appState.splitEntry === path) {
              appState.splitEntry = appState.splitTabs[0] ?? null;
              appState.splitScenario = null;
            }
          }
          appState.persistView();
          renderTabs();
          renderSplit();
        };
        item.append(closeBtn);
      }
      tabBar.append(item);
    }
  }

  function renderTabs() {
    syncOpenTabs();
    renderPaneTabBar($('preview-tabs'), 'primary', appState.openTabs, appState.entry);
    renderPaneTabBar($('preview-split-tabs'), 'secondary', appState.splitTabs, appState.splitEntry);
  }

  const previewDebugger = createPreviewDebugger({
    argumentsOf: (n, event) =>
      (n.eventArgExpressions?.[event] ?? n.eventArgs?.[event] ?? []).map(value =>
        evaluate(value, appState.compiled.defaults, appState.state, [], false, n.environment),
      ),
    execute: (action, args) => execute(action, args),
    log: onLog,
    paused(action) {
      $('continue').disabled = false;
      $('debug-status').textContent = `Пауза перед ${action}`;
      appState.tab = 'state';
      onSyncTabs();
      onOutput();
    },
    resumed() {
      $('continue').disabled = true;
      $('debug-status').textContent = 'Готов';
    },
  });
  const dispatch = previewDebugger.dispatch;

  function schedulePreviewRefresh() {
    if (previewRefreshPending) return;
    previewRefreshPending = true;
    queueMicrotask(() => {
      previewRefreshPending = false;
      try {
        render();
        appState.error = '';
      } catch (e) {
        appState.error = e.message;
        appState.sourceDiagnostic = e.diagnostic ?? null;
      }
      onOutput();
    });
  }

  const nativeSourceOf = (entry, nodes) => ({
    entry,
    source: appState.files[entry],
    nodes: structuredClone(nodes ?? []),
  });
  const activeStateName = () =>
    appState.scenario < 0 ? null : (appState.compiled?.states[appState.scenario]?.name ?? null);

  // The scene a native window shows: the entry as the project declares it, or the split pane's
  // component when the window was started from there.
  function linkNativeScene(shared) {
    const split = appState.nativeSource?.split;
    const path = appState.nativeSource?.entry;
    if (split && path in appState.files) {
      // The state may have been renamed or deleted since the launch; the pane drops it the same way.
      if (split.designState && !readSplitStates(path).includes(split.designState))
        split.designState = null;
      const measureText = (splitVectorPreview ?? vectorPreview)?.measureText;
      const linked = compileComponents(
        appState.files,
        path,
        {},
        { ...(measureText ? { measureText } : {}), designState: split.designState },
      );
      appState.nativeSource = {
        ...nativeSourceOf(path, parse(appState.files[path]).nodes),
        split,
      };
      return linked;
    }
    const linked =
      shared ??
      compileComponents(appState.files, appState.entry, appState.state, {
        ...(vectorPreview ? { measureText: vectorPreview.measureText } : {}),
        designState: activeStateName(),
      });
    appState.nativeSource = nativeSourceOf(appState.entry, appState.compiled?.nodes);
    return linked;
  }

  /** @param {any} [shared] the scene `render` just linked, when the native window shows the same */
  function syncHotRunningApp(shared = null) {
    if (!hot || appState.error || !appState.compiled) return;
    if (appState.compiled.defaults?.contextType) {
      if (appState.trust?.granted()) {
        hot.send('forma:form-update', {
          files: appState.files,
          state: appState.state,
          sessionTrust: true,
        });
      }
    }
    syncVectorWindow(shared);
  }

  function syncVectorWindow(shared = null) {
    if (!hot || appState.error || !appState.compiled) return;
    // A typed form runs as a generated application; only the split pane may have opened a window.
    if (appState.compiled.defaults?.contextType && !appState.nativeSource?.split) return;
    // A starting window asks for the current scene once its files exist; an unknown one may be open.
    if (appState.nativeWindow === 'stopped' || appState.nativeWindow === 'starting') return;
    try {
      const { source, template } = linkNativeScene(shared);
      hot.send('forma:vector-update', { source, template });
    } catch {}
  }

  function nativeStatus(status) {
    appState.nativeWindow = status;
    if (status === 'running') syncVectorWindow();
  }

  function linkEntry(files, designMode) {
    return compileComponents(files, appState.entry, appState.state, {
      measureText: vectorPreview.measureText,
      designMode,
      designState: activeStateName(),
      instanceProps: designMode ? n => designPreset(appState.designPresetName, n) : undefined,
      transformScene: designMode
        ? scene => collectionScenario(appState.designPresetName, scene, appState.files)
        : undefined,
    });
  }

  /** What a linked scene depends on besides the files, to tell whether `render` may show it. */
  const sceneInputs = designMode => ({
    entry: appState.entry,
    source: appState.files[appState.entry],
    state: appState.state,
    stateName: activeStateName(),
    preset: appState.designPresetName,
    designMode,
  });

  /** Links the entry with `source` in place of its text; throws when the scene is invalid. */
  function prepareEntry(source) {
    if (appState.renderer !== 'vector' || !vectorPreview) return null;
    const designMode = appState.mode === 'design';
    return {
      inputs: { ...sceneInputs(designMode), source },
      linked: linkEntry({ ...appState.files, [appState.entry]: source }, designMode),
    };
  }

  /**
   * Paints the entry. Returns the linked scene when a native window would show the very same one:
   * presets are designer-only, and the interactive preview leaves design files out.
   */
  function render(designMode = appState.mode === 'design', prepared = null) {
    if (!appState.compiled) return null;
    if (appState.renderer === 'vector') {
      if (!vectorPreview) throw Error('Загрузка векторного Rust/WASM…');
      if (!appState.files['components/Button.ui'])
        throw Error('Добавьте components/Button.ui с примитивами кнопки');
      const inputs = sceneInputs(designMode);
      const linked =
        prepared && Object.keys(inputs).every(key => inputs[key] === prepared.inputs[key])
          ? prepared.linked
          : linkEntry(appState.files, designMode);
      appState.lastVisuals = linked.visualNodes ?? [];
      appState.lastPreviewControls = linked.previewControls ?? [];
      const ok = vectorPreview.render({
        container: $('preview'),
        ...linked,
        designMode,
        nodes:
          designMode && appState.designPresetName !== 'original'
            ? linked.previewNodes
            : appState.compiled.nodes,
        selectedStart: appState.selectedPath === appState.entry ? appState.selected?.start : null,
      });
      if (!ok) {
        const err = Error(appState.error || 'Ошибка векторного компонента');
        if (appState.sourceDiagnostic) err.diagnostic = appState.sourceDiagnostic;
        throw err;
      }
      $('preview').style.width = `${vectorPreview.layoutSnapshot().width}px`;
      $('preview').style.minHeight = '0';
      $('preview').style.overflow = 'visible';
      $('caption').textContent = designMode
        ? 'Rust/WASM · компонент из примитивов · щёлкните для выбора'
        : 'Rust/WASM · hover / pressed + transitions · события в журнале';
      if (designMode && appState.designPresetName !== 'original')
        $('caption').textContent =
          'Дизайнерский сценарий · исходник не изменён · редактирование частей отключено';
      $('canvas').classList.toggle('interacting', !designMode);
      onUpdateCanvasTools();
      onUpdateLayoutInspector();
      renderTabs();
      renderSplit();
      const native = designMode
        ? appState.designPresetName === 'original'
        : !appState.compiled.designs?.length;
      return native ? linked : null;
    }
    renderHtmlPreview({
      preview: $('preview'),
      compiled: appState.compiled,
      state: appState.state,
      files: appState.files,
      interactive: appState.mode !== 'design',
      design: designMode
        ? designStatePatch(appState.compiled, appState.compiled.states[appState.scenario]?.name)
        : null,
      onSelect: onSelectNode,
      onEvent: dispatch,
      onLog,
      onChange: schedulePreviewRefresh,
    });
    $('canvas').classList.toggle('interacting', appState.mode !== 'design');
    onUpdateOverlays();
    renderTabs();
    renderSplit();
    return null;
  }

  function compile(reset = false) {
    const owed = compileQueue?.take();
    reset ||= owed?.reset ?? false;
    let painted = false;
    appState.persistView();
    try {
      if (!appState.entry || !appState.files[appState.entry])
        throw Error('Откройте .ui компонент и нажмите «Показать UI»');
      const next = parse(appState.files[appState.entry]);
      try {
        appState.lintWarnings = lintDocument(appState.files[appState.entry]) ?? [];
      } catch {
        appState.lintWarnings = [];
      }
      const states = [];
      appState.designFiles = [];
      for (const ref of next.designs) {
        const base = appState.entry.includes('/')
          ? appState.entry.slice(0, appState.entry.lastIndexOf('/') + 1)
          : '';
        const path = base + ref.replace(/^\.\//, '');
        if (!(path in appState.files)) throw Error(`Дизайн-файл не найден: ${path}`);
        appState.designFiles.push(path);
        const design = parse(appState.files[path]);
        if (Object.keys(design.overrides).length || design.states.length) {
          validateDesign(next, design);
          for (const key of Object.keys(design.overrides)) {
            if (Object.hasOwn(next.overrides, key)) throw Error(`Повторный дизайн-key ${key}`);
            Object.defineProperty(next.overrides, key, {
              value: design.overrides[key],
              enumerable: true,
            });
          }
          for (const state of design.states) {
            if (states.some(other => other.name === state.name))
              throw Error(`Повторное состояние ${state.name}`);
            states.push({ ...state, file: path });
          }
        }
      }
      const prevIdentities =
        !reset &&
        appState.selected &&
        appState.selectedPath === appState.entry &&
        appState.compiled?.nodes?.[0]
          ? captureSelection(appState.compiled.nodes[0], appState.selected.start)
          : null;
      stampStableIds(next.nodes, appState.entry);
      appState.compiled = next;
      appState.compiled.states = states;
      if (prevIdentities?.length && appState.compiled.nodes?.[0]) {
        appState.selected = restoreSelectionById(appState.compiled.nodes[0], prevIdentities);
        if (!appState.selected) appState.selectedPath = null;
      }
      appState.scenario = Math.min(appState.scenario, Math.max(0, states.length - 1));
      if (reset) {
        const defState = Object.fromEntries(
          Object.entries(next.stateDefinitions ?? {})
            .filter(([, d]) => d.default !== undefined)
            .map(([k, d]) => [k, stateDefault(d.default)]),
        );
        appState.state = {
          ...defState,
          ...structuredClone(states[appState.scenario]?.state ?? {}),
        };
      }
      $('scenario').innerHTML =
        (states.length ? '<option value="-1">Базовые значения</option>' : '') +
          states.map((s, i) => `<option value="${i}">${esc(s.name)}</option>`).join('') ||
        '<option>Без состояний</option>';
      $('scenario').value = String(appState.scenario);
      $('preview-name').textContent = next.name;
      appState.error = '';
      const linked = render(undefined, owed?.prepared);
      painted = true;
      if (prevIdentities?.length) onRenderInspector();
      syncHotRunningApp(linked);
      $('status').textContent = 'Live preview обновлён';
    } catch (e) {
      appState.error = e.message;
      appState.sourceDiagnostic = e.diagnostic ?? null;
      $('status').textContent = 'Ошибка · сохранён последний предпросмотр';
    }
    onRefreshControlTree();
    onRefreshStatesPanel();
    onOutput();
    if (!painted) {
      renderTabs();
      renderSplit();
    }
    for (const run of owed?.after ?? []) run();
  }

  function execute(action, args = []) {
    if (action === 'actions.search') {
      appState.state.status = `Дизайн-обработчик: запрос «${appState.state.query || 'пусто'}»`;
      onLog('Выполнен дизайн-обработчик search (без Rust/backend)');
    } else {
      const defState = Object.fromEntries(
        Object.entries(appState.compiled?.stateDefinitions ?? {})
          .filter(([, d]) => d.default !== undefined)
          .map(([k, d]) => [k, stateDefault(d.default)]),
      );
      const res = executePreviewStateAction(appState.state, action, args, defState);
      if (res.handled) onLog(res.log);
      else onLog(`Обработчик ${action} не подключён`);
    }
    render();
    onOutput();
  }

  function initVector() {
    const current = vectorLoads.begin();
    loadRuntime()
      .then(runtime => {
        if (appState.shellDisposed || !current() || vectorPreview) return;
        vectorRuntime = runtime;
        vectorPreview = createVector({
          runtime,
          onSelect: n => {
            if (appState.designPresetName === 'original') onSelectNode(n);
          },
          onError: err => {
            appState.error = String(err?.message ?? err);
            appState.sourceDiagnostic = err?.diagnostic ?? null;
            onOutput();
          },
          onAction: (action, n, event = 'clicked') => {
            if (n) dispatch(action, n, event);
          },
          onControlKey: e => {
            if (!appState.compiled?.shortcuts?.length) return false;
            for (const s of appState.compiled.shortcuts)
              if (matchPreviewShortcut(e, s.key)) {
                const stateDefaults = Object.fromEntries(
                  Object.entries(appState.compiled.stateDefinitions ?? {})
                    .filter(([, d]) => d.default !== undefined)
                    .map(([k, d]) => [k, d.default]),
                );
                const previewEnv = {
                  enums: { ...appState.compiled.enums, ...appState.compiled.structs },
                  tokens: appState.compiled.tokens,
                  i18n: appState.compiled.i18n,
                  styles: appState.compiled.styles,
                  stateDefaults,
                  allowMissingState: true,
                };
                const syntheticNode = {
                  type: 'Shortcut',
                  start: s.from ?? 0,
                  props: {},
                  events: { shortcut: s.action },
                  eventArgs: { shortcut: (s.args ?? []).map(a => resolve(a, appState.state)) },
                  eventArgExpressions: { shortcut: s.args ?? [] },
                  environment: previewEnv,
                };
                dispatch(s.action, syntheticNode, 'shortcut');
                return true;
              }
            return false;
          },
          onBindingChange: changes => {
            for (const { node, path, value } of changes)
              if (writePreviewBinding(appState.state, node, path, value)) {
                onLog(`${path} = ${JSON.stringify(value)}`);
                if (node.events.changed) dispatch(node.events.changed, node, 'changed');
              }
            schedulePreviewRefresh();
          },
        });
        if (appState.renderer === 'vector') compile();
      })
      .catch(e => {
        if (appState.renderer === 'vector') {
          appState.error = `Векторный WASM не собран: ${e.message}`;
          onOutput();
        }
      });
  }

  const rendererPicker = documentObj.createElement('select');
  rendererPicker.id = 'renderer';
  rendererPicker.setAttribute('aria-label', 'Рендерер предпросмотра');
  rendererPicker.innerHTML =
    '<option value="html">HTML · прежний</option><option value="vector">Вектор · Rust/WASM</option>';
  $('scenario').before(rendererPicker);
  rendererPicker.value = appState.renderer;

  const presetPicker = documentObj.createElement('select');
  presetPicker.className = 'design-preset';
  presetPicker.setAttribute('aria-label', 'Проверка дизайна');
  for (const [value, label] of [
    ['original', 'Исходный вид'],
    ['long', 'Длинный текст'],
    ['empty', 'Пустой текст'],
    ['disabled', 'Недоступные контролы'],
    ['list-empty', 'Список: пусто'],
    ['list-12', 'Список: 12 строк'],
    ['list-100', 'Список: 100 строк'],
    ['loading', 'Список: загрузка'],
    ['error', 'Список: ошибка'],
  ])
    presetPicker.add(new Option(label, value));
  root.querySelector('.canvas-tools')?.append(presetPicker);
  presetPicker.title = 'Только предпросмотр: исходники и нативное приложение не меняются';

  function setRenderer(nextRenderer) {
    appState.renderer = nextRenderer;
    rendererPicker.value = nextRenderer;
    writeStorage('localStorage', appState.storageKey('forma-renderer'), nextRenderer);
    appState.selected = null;
    vectorPreview?.destroy();
    vectorPreview = undefined;
    splitVectorPreview?.destroy();
    splitVectorPreview = undefined;
    destroySplitTopbar();
    initVector();
    compile();
  }

  function setBackend(nextBackend) {
    appState.backend = nextBackend;
    writeStorage('localStorage', appState.storageKey('forma-backend'), nextBackend);
    hot?.send('forma:backend', { backend: nextBackend });
  }

  function setPlatform(nextPlatform) {
    appState.platform = nextPlatform;
    writeStorage('localStorage', appState.storageKey('forma-platform'), nextPlatform);
    hot?.send('forma:platform', { platform: nextPlatform });
  }

  function toggleMode() {
    appState.mode = appState.mode === 'design' ? 'interact' : 'design';
    writeStorage('sessionStorage', appState.storageKey('forma-canvas-mode'), appState.mode);
    studioEvents.emit(studioEventTypes.mode, { mode: appState.mode });
    $('run').textContent = appState.mode === 'design' ? 'Взаимодействие' : 'Дизайн';
    $('caption').textContent =
      appState.mode === 'design'
        ? 'Выберите элемент, чтобы найти его в разметке'
        : 'События выполняются в дизайн-runtime · Rust не подключён';
    render();
  }

  function activateCurrentAsEntry() {
    if (appState.renderer === 'vector' && appState.active === 'components/Button.ui') {
      compile();
      return;
    }
    appState.entry = appState.active;
    appState.scenario = 0;
    compile(true);
  }

  function bindEvents() {
    rendererPicker.onchange = () => setRenderer(rendererPicker.value);
    presetPicker.onchange = () => {
      appState.designPresetName = presetPicker.value;
      try {
        if (appState.mode !== 'design') toggleMode();
        else render();
        appState.error = '';
      } catch (e) {
        appState.error = e.message;
        appState.sourceDiagnostic = e.diagnostic ?? null;
      }
      onRenderInspector();
      onRefreshControlTree();
      onRefreshStatesPanel();
      onOutput();
    };
    $('scenario').onchange = e => {
      appState.scenario = Number(e.target.value);
      compile(true);
    };
    $('entry').onclick = activateCurrentAsEntry;
    const splitContainer = $('preview-split-container');
    const canvasSplit = $('canvas-split');
    const splitEl = $('preview-split');
    if (canvasSplit && splitEl) {
      canvasSplit.addEventListener(
        'wheel',
        wheelEvent => {
          if (!wheelEvent.ctrlKey && !wheelEvent.metaKey) return;
          wheelEvent.preventDefault();
          wheelEvent.stopImmediatePropagation();
          cancelAnimationFrame(splitZoomAnim);
          splitZoomAnim = 0;
          const next = Math.min(
            4,
            Math.max(0.25, splitScale * Math.exp(-wheelEvent.deltaY * 0.005)),
          );
          const r = canvasSplit.getBoundingClientRect();
          const ax = wheelEvent.clientX - r.left;
          const ay = wheelEvent.clientY - r.top;
          const factor = next / splitScale;
          splitScale = next;
          splitEl.style.zoom = splitScale === 1 ? '' : String(splitScale);
          canvasSplit.scrollLeft = Math.max(0, (canvasSplit.scrollLeft + ax) * factor - ax);
          canvasSplit.scrollTop = Math.max(0, (canvasSplit.scrollTop + ay) * factor - ay);
          updateSplitCorner();
        },
        { passive: false, capture: true },
      );
    }
    const dropOverlay = $('preview-drop-overlay');
    if (splitContainer && dropOverlay) {
      const hideDropOverlay = () => {
        dropOverlay.hidden = true;
        delete dropOverlay.dataset.zone;
      };
      splitContainer.ondragover = e => {
        if (!draggedTab) return;
        if (e.target instanceof Element && e.target.closest('.preview-tabs')) {
          hideDropOverlay();
          return;
        }
        e.preventDefault();
        const rect = splitContainer.getBoundingClientRect();
        if (!rect.width || !rect.height) return;
        const rx = (e.clientX - rect.left) / rect.width;
        const ry = (e.clientY - rect.top) / rect.height;
        const zone = ry > 0.6 ? 'bottom' : rx > 0.5 ? 'right' : '';
        if (zone) {
          dropOverlay.dataset.zone = zone;
          dropOverlay.hidden = false;
        } else {
          hideDropOverlay();
        }
      };
      splitContainer.ondragleave = e => {
        if (!(e.relatedTarget instanceof Node) || !splitContainer.contains(e.relatedTarget)) {
          hideDropOverlay();
        }
      };
      splitContainer.ondrop = e => {
        const zone = dropOverlay.dataset.zone;
        hideDropOverlay();
        if (!draggedTab || (zone !== 'right' && zone !== 'bottom')) return;
        e.preventDefault();
        const { path } = draggedTab;
        draggedTab = null;
        appState.splitDirection = zone === 'bottom' ? 'vertical' : 'horizontal';
        moveTabToPane(path, 'secondary');
      };
    }
    $('run').onclick = toggleMode;
    $('desktop').onclick = () => {
      $('preview').style.width = '520px';
      $('desktop').classList.add('chosen');
      $('mobile').classList.remove('chosen');
    };
    $('mobile').onclick = () => {
      $('preview').style.width = '320px';
      $('mobile').classList.add('chosen');
      $('desktop').classList.remove('chosen');
    };
    $('theme').onclick = () => $('preview').classList.toggle('light');
    $('break').onchange = e => previewDebugger.setBreak(e.target.checked);
    $('continue').onclick = () => previewDebugger.resume();
    $('reset').onclick = () => {
      previewDebugger.reset();
      compile(true);
      onLog('Состояние предпросмотра восстановлено');
    };
  }

  function destroy() {
    vectorLoads.cancel();
    vectorPreview?.destroy();
    vectorPreview = undefined;
    splitVectorPreview?.destroy();
    splitVectorPreview = undefined;
    destroySplitTopbar();
  }

  function mountCanvasToolbar() {
    root.querySelector('.canvas-tools')?.append(presetPicker);
  }

  return {
    compileComponents,
    compile,
    prepareEntry,
    nativeStatus,
    render,
    renderTabs,
    renderSplit,
    execute,
    dispatch,
    initVector,
    bindEvents,
    mountCanvasToolbar,
    destroy,
    toggleMode,
    activateCurrentAsEntry,
    setRenderer,
    setBackend,
    setPlatform,
    rendererPicker,
    get vectorPreview() {
      return vectorPreview;
    },
    get breakOn() {
      return previewDebugger.breakOn;
    },
    get pending() {
      return previewDebugger.pending;
    },
  };
}
