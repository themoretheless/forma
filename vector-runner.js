// @ts-check
import { spawn } from 'node:child_process';
import { mkdir, mkdtemp, readdir, rename, rm, writeFile } from 'node:fs/promises';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const projectRoot = fileURLToPath(new URL('./', import.meta.url));
const maxSourceLength = 100_000;
// Linked templates expand every control and its visual parts.
const maxTemplateLength = 2_000_000;
const maxSnapshots = 16;

export function createVectorRunner(send, dependencies = {}) {
  const {
    spawn: spawnProcess = spawn,
    mkdir: makeDirectory = mkdir,
    mkdtemp: makeTemporaryDirectory = mkdtemp,
    readdir: readDirectory = readdir,
    rename: renameFile = dependencies.writeFile ? null : rename,
    rm: removeDirectory = rm,
    writeFile: writeSnapshot = writeFile,
    kill: signalProcess = process.kill.bind(process),
    platform = process.platform,
    root = projectRoot,
    onStatus = () => {},
  } = dependencies;
  const grouped = platform !== 'win32';
  let active = null;
  let status = 'stopped';
  function setStatus(next) {
    status = next;
    onStatus(next);
  }

  function finish(job, code, signal) {
    if (job.finished) return;
    job.finished = true;
    clearTimeout(job.killTimer);
    if (active !== job) return;
    active = null;
    setStatus('stopped');
    send({
      kind: 'finished',
      code,
      signal,
      text: `Векторное окно закрыто: ${signal ?? code ?? 'ошибка запуска'}`,
    });
  }

  function kill(job, signal) {
    if (!job.child || job.finished) return;
    try {
      if (grouped && job.child.pid) {
        // Cargo and the native window share this isolated process group.
        signalProcess(-job.child.pid, signal);
      } else {
        job.child.kill(signal);
      }
    } catch (error) {
      if (error.code !== 'ESRCH')
        send({ kind: 'error', text: `Не удалось остановить векторное окно: ${error.message}` });
    }
  }

  async function replaceFile(file, text) {
    if (!renameFile) return void (await writeSnapshot(file, text, 'utf8'));
    await writeSnapshot(`${file}.tmp`, text, 'utf8');
    await renameFile(`${file}.tmp`, file);
  }

  function pruneSnapshots(snapshotsRoot, keepDirectory) {
    Promise.resolve(readDirectory(snapshotsRoot))
      .then(entries => {
        const existing = (entries ?? [])
          .filter(
            name => name.startsWith('vector-') && path.join(snapshotsRoot, name) !== keepDirectory,
          )
          .sort();
        while (existing.length >= maxSnapshots) {
          const stale = existing.shift();
          Promise.resolve(
            removeDirectory(path.join(snapshotsRoot, stale), { recursive: true, force: true }),
          ).catch(() => {});
        }
      })
      .catch(() => {});
  }

  return {
    status: () => status,
    /** @param {{ source?: string, template?: string, backend?: string, platform?: string }} [options] */
    async run({ source, template, backend, platform: targetPlatform } = {}) {
      if (active) {
        send({
          kind: 'error',
          text: 'Векторное окно уже запускается или запущено. Сначала остановите его.',
        });
        return;
      }
      if (typeof source !== 'string' || !source.trim() || source.length > maxSourceLength) {
        send({
          kind: 'error',
          text: `Нужна непустая разметка .ui размером не больше ${maxSourceLength} символов`,
        });
        return;
      }
      if (template !== undefined && (typeof template !== 'string' || !template.trim())) {
        send({ kind: 'error', text: 'Нужен непустой шаблон компонентов Forma' });
        return;
      }
      if (template !== undefined && template.length > maxTemplateLength) {
        send({
          kind: 'error',
          text: `Шаблон компонентов превышает лимит ${maxTemplateLength} символов (${template.length})`,
        });
        return;
      }

      const job = {
        child: null,
        stopped: false,
        finished: false,
        killTimer: null,
        snapshot: null,
        component: null,
        latest: null,
        writes: Promise.resolve(),
      };
      active = job;
      setStatus('starting');
      try {
        const snapshotsRoot = path.join(root, '.forma');
        await makeDirectory(snapshotsRoot, { recursive: true });
        const directory = await makeTemporaryDirectory(path.join(snapshotsRoot, 'vector-'));
        const snapshot = path.join(directory, 'snapshot.ui');
        job.snapshot = snapshot;
        // Keep snapshots: subsequent launches use their own directory, while `update()` hot-reloads this active window.
        await writeSnapshot(snapshot, source, 'utf8');
        const component = path.join(directory, 'Button.ui');
        job.component = component;
        if (template !== undefined) await writeSnapshot(component, template, 'utf8');
        pruneSnapshots(snapshotsRoot, directory);
        if (job.stopped) {
          finish(job, null, 'SIGTERM');
          return;
        }

        setStatus('running');
        send({ kind: 'started', text: 'Сборка векторного окна из разметки Forma Studio…' });
        const backendArgs = backend === 'egui' || backend === 'svet' ? ['--backend', backend] : [];
        const platformArgs =
          targetPlatform === 'ios' || targetPlatform === 'android'
            ? ['--platform', targetPlatform]
            : [];
        const child = spawnProcess(
          'cargo',
          [
            'run',
            '--release',
            '--offline',
            '--manifest-path',
            path.join(root, 'crates/forma/Cargo.toml'),
            '--features',
            'native',
            '--',
            ...backendArgs,
            ...platformArgs,
            snapshot,
            ...(template === undefined ? [] : [component]),
          ],
          { cwd: root, detached: grouped, stdio: ['ignore', 'pipe', 'pipe'] },
        );
        job.child = child;
        for (const channel of ['stdout', 'stderr']) {
          child[channel].on('data', data => {
            if (active === job && !job.finished) send({ kind: channel, text: data.toString() });
          });
        }
        child.once('error', error => {
          if (active !== job || job.finished) return;
          send({ kind: 'error', text: error.message });
          // A failed spawn has no process to wait for. Its later close event is stale.
          if (!child.pid) finish(job, null, null);
        });
        child.once('close', (code, signal) => finish(job, code, signal));
      } catch (error) {
        if (active === job && !job.finished) {
          send({ kind: 'error', text: error.message });
          finish(job, null, null);
        }
      }
    },

    /** @param {{ source?: string, template?: string }} [options] */
    async update({ source, template } = {}) {
      const job = active;
      if (!job || job.stopped || job.finished || !job.snapshot) return false;
      if (typeof source !== 'string' || !source.trim() || source.length > maxSourceLength)
        return false;
      if (
        template !== undefined &&
        (typeof template !== 'string' || !template.trim() || template.length > maxTemplateLength)
      )
        return false;
      // Every write goes through the same temporary files, so they run one at a time; an update
      // that a newer one overtook in the queue has nothing left to show.
      const request = { source, template };
      job.latest = request;
      const written = job.writes.then(async () => {
        if (job.latest !== request) return true;
        try {
          if (template !== undefined && job.component) await replaceFile(job.component, template);
          await replaceFile(job.snapshot, source);
          return true;
        } catch {
          return false;
        }
      });
      job.writes = written;
      return written;
    },

    stop() {
      const job = active;
      if (!job || job.stopped) return;
      job.stopped = true;
      if (!job.child) return;
      kill(job, 'SIGTERM');
      // Also cover a hung build/window; keep the busy guard until its streams close.
      job.killTimer = setTimeout(() => kill(job, 'SIGKILL'), 1500);
      job.killTimer.unref();
    },
  };
}
