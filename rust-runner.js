// @ts-check
import { prepareFormProject, mapFormDiagnostic } from './form-project.js';
import { spawn } from 'node:child_process';
import { mkdtemp, writeFile, mkdir, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const maxFileCount = 64,
  maxTotalLength = 1_000_000,
  defaultTargetDir = path.resolve(
    fileURLToPath(new URL('.', import.meta.url)),
    '.forma',
    'rust-runner-target',
  );

function stageRustEntries(rawFiles, options) {
  if (!rawFiles || typeof rawFiles !== 'object' || Array.isArray(rawFiles))
    throw Error('Ожидаются файлы проекта');
  let files = rawFiles,
    sourceMap = {},
    generatedCount = null;
  if (options.generated) {
    const prepared = prepareFormProject(files, options.state, { nativeApp: options.native });
    files = prepared.files;
    sourceMap = prepared.sourceMap;
    generatedCount = prepared.count;
  }
  if (typeof files['Cargo.toml'] !== 'string' || typeof files['src/main.rs'] !== 'string')
    throw Error('Нужны Cargo.toml и src/main.rs');
  const entries = Object.entries(files).filter(([file]) =>
    /^(Cargo\.(toml|lock)|src\/.+\.rs)$/.test(file),
  );
  if (entries.length > maxFileCount)
    throw Error(`Слишком много Rust-файлов (лимит ${maxFileCount})`);
  let totalLength = 0;
  for (const [file, source] of entries) {
    if (
      file.split('/').some(p => p === '..' || !p) ||
      file.includes('\\') ||
      typeof source !== 'string'
    )
      throw Error('Некорректный путь Rust-файла');
    totalLength += source.length;
    if (totalLength > maxTotalLength)
      throw Error(`Размер Rust-проекта превышает лимит ${maxTotalLength} символов`);
  }
  return { entries, sourceMap, generatedCount };
}

export function createRustRunner(send, dependencies = {}) {
  const {
    spawn: spawnProcess = spawn,
    mkdtemp: makeTemporaryDirectory = mkdtemp,
    writeFile: writeSourceFile = writeFile,
    mkdir: makeDirectory = mkdir,
    rm: removeDirectory = rm,
    kill: signalProcess = process.kill.bind(process),
    platform = process.platform,
    targetDir = defaultTargetDir,
  } = dependencies;
  const grouped = platform !== 'win32';
  let child = null,
    busy = false,
    active = null,
    pendingReload = null,
    candidate = null;

  function kill(job, signal) {
    if (!job.child || job.finished) return;
    try {
      if (grouped && job.child.pid) {
        signalProcess(-job.child.pid, signal);
      } else {
        job.child.kill(signal);
      }
    } catch (error) {
      if (error.code !== 'ESRCH')
        send({ kind: 'error', text: `Не удалось остановить Rust: ${error.message}` });
    }
  }

  function stopJob(job) {
    if (!job || job.finished || job.stopped) return;
    job.stopped = true;
    kill(job, 'SIGTERM');
    if (job.child) job.killTimer = setTimeout(() => kill(job, 'SIGKILL'), 1500);
  }

  const discard = directory =>
    Promise.resolve(removeDirectory(directory, { recursive: true, force: true })).catch(() => {});

  async function writeProject(staged) {
    const directory = await makeTemporaryDirectory(path.join(tmpdir(), 'forma-rust-'));
    try {
      if (targetDir) await makeDirectory(targetDir, { recursive: true });
      for (const [file, source] of staged.entries) {
        const destination = path.join(directory, file);
        await makeDirectory(path.dirname(destination), { recursive: true });
        await writeSourceFile(destination, source);
      }
      return directory;
    } catch (error) {
      await discard(directory);
      throw error;
    }
  }

  function cancelCandidate() {
    if (candidate) stopJob(candidate);
    candidate = null;
  }

  async function prepareReload(owner, staged, options) {
    cancelCandidate();
    const job = { child: null, stopped: false, finished: false, killTimer: null };
    candidate = job;
    let directory;
    try {
      directory = await writeProject(staged);
      if (candidate !== job || active !== owner) return;
      // Windows cannot overwrite the executable of the window that keeps running, so there the
      // candidate is only type-checked; `cargo run` links it after the old window stops.
      const verb = platform === 'win32' ? 'check' : 'build';
      const args = [verb, '--offline', ...(options.native ? ['--features', 'native'] : [])];
      const proc = spawnProcess('cargo', args, {
        cwd: directory,
        detached: grouped,
        stdio: ['ignore', 'pipe', 'pipe'],
        env: {
          ...process.env,
          ...(targetDir ? { CARGO_TARGET_DIR: targetDir } : {}),
          ...(options.backend ? { FORMA_BACKEND: options.backend } : {}),
          ...(options.platform ? { FORMA_PLATFORM: options.platform } : {}),
        },
      });
      job.child = proc;
      for (const kind of ['stdout', 'stderr']) {
        proc[kind].on('data', chunk => {
          if (candidate === job)
            send({ kind, text: mapFormDiagnostic(chunk.toString(), staged.sourceMap) });
        });
      }
      const code = await new Promise((resolve, reject) => {
        proc.once('error', reject);
        proc.once('close', resolve);
      });
      if (candidate !== job || active !== owner || code !== 0) return;
      pendingReload = {
        followup: null,
        options: { ...options, _prestaged: staged, _directory: directory },
      };
      directory = null;
      stopJob(owner);
    } catch (error) {
      if (candidate === job) send({ kind: 'stderr', text: error.message });
    } finally {
      clearTimeout(job.killTimer);
      job.finished = true;
      if (candidate === job) candidate = null;
      if (directory) await discard(directory);
    }
  }

  const api = {
    async run(files, options = {}) {
      if (busy) {
        send({ kind: 'error', text: 'Rust уже запущен' });
        return;
      }
      busy = true;
      let directory = null,
        cleaned = false;
      const cleanup = () => {
        if (cleaned || !directory) return;
        cleaned = true;
        const target = directory;
        directory = null;
        Promise.resolve(removeDirectory(target, { recursive: true, force: true })).catch(() => {});
      };
      const job = {
        child: null,
        stopped: false,
        finished: false,
        killTimer: null,
        isGenerated: Boolean(options.generated),
        options,
      };
      active = job;
      const release = () => {
        if (job.finished) return false;
        job.finished = true;
        clearTimeout(job.killTimer);
        let nextReload = null;
        if (active === job) {
          cancelCandidate();
          active = null;
          child = null;
          busy = false;
          nextReload = pendingReload;
          pendingReload = null;
        }
        cleanup();
        if (nextReload) {
          void api.run(null, nextReload.options);
          if (active && nextReload.followup)
            void prepareReload(active, nextReload.followup.staged, nextReload.followup.options);
        }
        return true;
      };
      try {
        const staged = options._prestaged ?? stageRustEntries(files, options);
        if (staged.generatedCount !== null) {
          send({ kind: 'stdout', text: `Сгенерировано форм: ${staged.generatedCount}\n` });
        }
        directory = options._directory ?? (await writeProject(staged));
        if (job.stopped) {
          if (release())
            send({ kind: 'finished', code: null, signal: 'SIGTERM', text: 'Завершено: SIGTERM' });
          return;
        }
        send({ kind: 'started', text: 'cargo run — ' + directory });
        const extraArgs = [
          ...(options.backend === 'egui' || options.backend === 'svet'
            ? ['--backend', options.backend]
            : []),
          ...(options.platform === 'ios' || options.platform === 'android'
            ? ['--platform', options.platform]
            : []),
        ];
        const args = [
          'run',
          '--offline',
          ...(options.native ? ['--features', 'native'] : []),
          '--manifest-path',
          path.join(directory, 'Cargo.toml'),
          ...(extraArgs.length ? ['--', ...extraArgs] : []),
        ];
        const env =
          targetDir || options.backend || options.platform
            ? {
                ...process.env,
                ...(targetDir ? { CARGO_TARGET_DIR: targetDir } : {}),
                ...(options.backend ? { FORMA_BACKEND: options.backend } : {}),
                ...(options.platform ? { FORMA_PLATFORM: options.platform } : {}),
              }
            : undefined;
        const proc = spawnProcess('cargo', args, {
          cwd: directory,
          detached: grouped,
          stdio: ['ignore', 'pipe', 'pipe'],
          ...(env ? { env } : {}),
        });
        child = proc;
        job.child = proc;
        proc.stdout.on('data', chunk => {
          if (!job.finished) send({ kind: 'stdout', text: chunk.toString() });
        });
        let errorBuffer = '';
        proc.stderr.on('data', chunk => {
          if (job.finished) return;
          errorBuffer += chunk.toString();
          const lines = errorBuffer.split('\n');
          errorBuffer = lines.pop() ?? '';
          if (lines.length)
            send({
              kind: 'stderr',
              text: mapFormDiagnostic(lines.join('\n') + '\n', staged.sourceMap),
            });
        });
        proc.once('error', e => {
          if (!release()) return;
          send({ kind: 'error', text: e.message });
        });
        proc.once('close', (code, signal) => {
          const restarting = Boolean(pendingReload);
          if (!release()) return;
          if (errorBuffer)
            send({ kind: 'stderr', text: mapFormDiagnostic(errorBuffer, staged.sourceMap) });
          if (!restarting)
            send({ kind: 'finished', code, signal, text: `Завершено: ${signal ?? code}` });
        });
      } catch (e) {
        if (release()) send({ kind: 'error', text: e.message });
      }
    },
    update(files, options = {}) {
      if (
        !busy ||
        !active ||
        !active.isGenerated ||
        active.finished ||
        (active.stopped && !pendingReload)
      )
        return false;
      const mergedOptions = {
        ...active.options,
        ...options,
        _prestaged: undefined,
        _directory: undefined,
      };
      try {
        const prestaged = stageRustEntries(files, mergedOptions);
        if (pendingReload) pendingReload.followup = { staged: prestaged, options: mergedOptions };
        else void prepareReload(active, prestaged, mergedOptions);
        return true;
      } catch {
        if (pendingReload) pendingReload.followup = null;
        cancelCandidate();
        // Keep the currently running window alive while an edit is incomplete.
        return false;
      }
    },
    stop() {
      cancelCandidate();
      if (pendingReload) void discard(pendingReload.options._directory);
      pendingReload = null;
      if (!active || active.finished || active.stopped) return;
      stopJob(active);
    },
    get running() {
      return busy && child !== null;
    },
  };
  return api;
}
