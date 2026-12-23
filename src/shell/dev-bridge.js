// @ts-check
// The dev-server half of Studio: buttons that run local Rust (design data, the app window,
// a Cargo project) and the MCP command transport. It only exists while Vite serves the page,
// so the editor mounts it with `import.meta.hot` and a small facade instead of letting the
// websocket protocol live inside the editor module.
//
// studio: {anchor, log, showEvents, compiled, files, designReferences, setDesignData, compile,
//          setError, persist, ideCommand, showNativeInspection, nativeStatus}
// env:    browser services, injectable so the request lifecycle is testable without a browser.
import { createProjectTrust } from '../shared/project-trust.js';

export function mountDevBridge(hot, studio, env = globalThis) {
  const { document, confirm, crypto, setTimeout, clearTimeout } = env;
  // Shared with the MCP commands when the Studio passes it; a bridge on its own keeps one.
  const trust = studio.trust ?? createProjectTrust(message => confirm(message));
  const button = (text, title) => {
    const b = document.createElement('button');
    b.textContent = text;
    b.title = title;
    return b;
  };

  // Design data: one request at a time; a timeout, a lost socket or a reload all release the button,
  // and a late reply for an older request is ignored.
  let designRequest, designTimer;
  const refreshDesign = button(
    '↻ Данные дизайна',
    'Выполнить локальный src/design.rs (с проверкой ограничений и песочницей ОС) для получения дизайн-данных',
  );
  const finishDesignRequest = () => {
    const request = designRequest;
    designRequest = undefined;
    clearTimeout(designTimer);
    designTimer = undefined;
    refreshDesign.disabled = false;
    return request;
  };
  const cancelDesignRequest = () => {
    if (finishDesignRequest())
      studio.log(
        'Соединение потеряно: результат дизайн-данных неизвестен. Обновите их после подключения.',
      );
  };
  const onRefreshDesign = () => {
    if (!studio.compiled || designRequest) return;
    const refs = studio.designReferences(studio.compiled);
    if (!refs.length) {
      studio.log('Нет ссылок design в дизайне');
      return;
    }
    if (!trust.request()) return;
    designRequest = { id: crypto.randomUUID(), source: JSON.stringify(studio.files) };
    refreshDesign.disabled = true;
    designTimer = setTimeout(() => {
      if (finishDesignRequest())
        studio.log(
          'Ответ дизайн-данных не получен. Исполнение могло завершиться; автоматического повтора нет.',
        );
    }, 45000);
    try {
      hot.send('forma:design-data', {
        id: designRequest.id,
        files: studio.files,
        refs,
        sessionTrust: true,
      });
    } catch (e) {
      finishDesignRequest();
      studio.log('Не удалось отправить запрос дизайн-данных: ' + e.message);
    }
  };
  refreshDesign.onclick = onRefreshDesign;
  const receiveDesignData = data => {
    if (!designRequest || data?.id !== designRequest.id) return;
    const request = finishDesignRequest();
    if (request.source !== JSON.stringify(studio.files)) {
      studio.log('Проект изменился: обновите дизайн-данные ещё раз');
      return;
    }
    if (data.error) {
      studio.setError(data.error);
      return;
    }
    studio.setDesignData(data.values);
    studio.compile();
    studio.log('Дизайн-данные обновлены из Rust');
  };

  // Native runs: the app window and a plain Cargo project; the window reports inspection lines.
  const runApp = button('▶ Приложение', 'Запустить текущее приложение (⌘↵)');
  runApp.id = 'app-run';
  runApp.className = 'accent';
  const onRunApp = () => {
    // A typed form runs the project's own Rust; the plain preview window does not, but asking
    // here keeps one rule for the button.
    if (!trust.request()) return;
    studio.showEvents();
    try {
      studio.ideCommand('app_run');
    } catch (e) {
      studio.log(e.message);
    }
  };
  runApp.onclick = onRunApp;
  const runRust = button('Cargo · диагностика', 'Собрать и запустить Cargo-проект без native-окна');
  const stopRust = button('■', 'Остановить Cargo-диагностику');
  stopRust.disabled = true;
  const onRunRust = () => {
    if (!trust.request()) return;
    studio.persist();
    studio.showEvents();
    studio.log('Запуск Cargo-диагностики (offline)…');
    runRust.disabled = true;
    stopRust.disabled = false;
    hot.send('forma:rust-run', { files: studio.files, sessionTrust: true });
  };
  runRust.onclick = onRunRust;
  const onStopRust = () => hot.send('forma:rust-stop', {});
  stopRust.onclick = onStopRust;
  let buffer = '';
  const rustOutput = data => {
    buffer += data.text;
    let lineEnd;
    while ((lineEnd = buffer.indexOf('\n')) >= 0) {
      const line = buffer.slice(0, lineEnd);
      buffer = buffer.slice(lineEnd + 1);
      if (line.startsWith('FORMA_INSPECT ')) {
        try {
          studio.showNativeInspection(JSON.parse(line.slice(14)));
        } catch (e) {
          studio.log('Ошибка данных инспекции: ' + e.message);
        }
      }
    }
    if (buffer.length > 200000) buffer = '';
    if (!data.text.startsWith('FORMA_INSPECT ')) studio.log('[Rust] ' + data.text);
    if (data.kind === 'finished' || data.kind === 'error') {
      runRust.disabled = false;
      stopRust.disabled = true;
    }
  };

  // MCP transport: the server forwards a command, the editor answers through the same facade.
  const hello = () => hot.send('forma:hello', {});
  // A command may answer with a promise — a snapshot has to rasterize the artboard first — so the
  // transport waits for it and reports a rejection the same way as a synchronous throw.
  const handle = ({ id, command, args }) => {
    // A reload can close the socket between the command and its answer; the caller times out on its
    // own side, so a throw here would only become an unhandled rejection in the page.
    const send = payload => {
      try {
        hot.send('forma:result', payload);
      } catch {
        // The channel is gone; nothing left to answer into.
      }
    };
    const answer = result => send({ id, result });
    const fail = error => send({ id, error: error?.message ?? String(error) });
    try {
      const value = studio.ideCommand(command, args);
      if (value && typeof value.then === 'function') value.then(answer, fail);
      else answer(value);
    } catch (e) {
      fail(e);
    }
  };

  const disconnected = () => {
    cancelDesignRequest();
    // Until the server answers the next hello, the window may be open or not.
    studio.nativeStatus?.(null);
  };

  const registered = [
    studio.registerCommand?.('design:refresh', {
      label: 'Данные дизайна',
      enabled: () => Boolean(studio.compiled && !designRequest),
      run: onRefreshDesign,
    }),
    studio.registerCommand?.('app:run', {
      label: 'Запустить приложение',
      key: '⌘↵',
      run: onRunApp,
    }),
    studio.registerCommand?.('cargo:run', {
      label: 'Cargo · диагностика',
      enabled: () => !runRust.disabled,
      run: onRunRust,
    }),
    studio.registerCommand?.('cargo:stop', {
      label: 'Остановить Cargo',
      enabled: () => !stopRust.disabled,
      run: onStopRust,
    }),
  ].filter(Boolean);

  studio.anchor.before(refreshDesign, runApp, runRust, stopRust);
  const subscriptions = [
    ['vite:ws:disconnect', disconnected],
    ['forma:vector-status', data => studio.nativeStatus?.(data?.status ?? null)],
    ['forma:design-data-result', receiveDesignData],
    ['forma:rust-output', rustOutput],
    ['forma:command', handle],
    ['vite:ws:connect', hello],
  ];
  for (const [event, listener] of subscriptions) hot.on(event, listener);
  hello();
  hot.dispose(() => {
    finishDesignRequest();
    trust.revoke();
    for (const unregister of registered) unregister?.();
    for (const [event, listener] of subscriptions) hot.off(event, listener);
    buffer = '';
  });

  return {
    revokeTrust() {
      trust.revoke();
    },
  };
}
