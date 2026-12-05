import { spawn, spawnSync } from 'node:child_process';
import { existsSync, readdirSync, realpathSync, statSync, utimesSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { pathToFileURL } from 'node:url';
import { root } from './versions.mjs';

const WATCHED_PATHS = [
  'Cargo.toml',
  'Cargo.lock',
  'LANGUAGE.md',
  'README.md',
  'crates/svet-graph',
  'crates/memory-budget',
  'rust-toolchain.toml',
  'protocol/mcp-tools.json',
  'crates/forma-mcp',
  'crates/forma',
];
const IGNORED_DIRS = new Set(['target', 'node_modules', '.git']);

export function newestMtimeMs(entryPath) {
  if (!existsSync(entryPath)) return 0;
  const st = statSync(entryPath);
  if (!st.isDirectory()) return st.mtimeMs;
  let newest = st.mtimeMs;
  for (const item of readdirSync(entryPath, { withFileTypes: true })) {
    if (IGNORED_DIRS.has(item.name)) continue;
    const child = newestMtimeMs(join(entryPath, item.name));
    if (child > newest) newest = child;
  }
  return newest;
}

export function newestMcpSourceMtimeMs(repoRoot = root) {
  let newest = 0;
  for (const rel of WATCHED_PATHS) {
    const mtime = newestMtimeMs(resolve(repoRoot, rel));
    if (mtime > newest) newest = mtime;
  }
  return newest;
}

export function resolveMcpLaunch(repoRoot = root, env = process.env, platform = process.platform) {
  const exe = platform === 'win32' ? 'forma-mcp.exe' : 'forma-mcp';
  const targetDir = env.CARGO_TARGET_DIR
    ? resolve(repoRoot, env.CARGO_TARGET_DIR)
    : resolve(repoRoot, 'target');
  const binary = env.FORMA_MCP_BIN
    ? resolve(repoRoot, env.FORMA_MCP_BIN)
    : join(targetDir, 'release', exe);
  const bridge = env.FORMA_MCP_BRIDGE
    ? resolve(repoRoot, env.FORMA_MCP_BRIDGE)
    : resolve(repoRoot, '.forma/bridge.json');
  const binMtime = existsSync(binary) ? statSync(binary).mtimeMs : 0;
  const cli = join(targetDir, 'release', platform === 'win32' ? 'forma-cli.exe' : 'forma-cli');
  const cliMtime = existsSync(cli) ? statSync(cli).mtimeMs : 0;
  const oldest = Math.min(binMtime, cliMtime);
  const stale = oldest === 0 || oldest < newestMcpSourceMtimeMs(repoRoot);
  const built = [join(targetDir, 'release', exe), cli];
  return { binary, bridge, stale, built };
}

export function ensureMcpBinary(
  repoRoot = root,
  env = process.env,
  platform = process.platform,
  runBuild = spawnSync,
) {
  const plan = resolveMcpLaunch(repoRoot, env, platform);
  if (!plan.stale) return plan;
  const baseArgs = [
    'build',
    '--release',
    '--quiet',
    '--locked',
    '--manifest-path',
    resolve(repoRoot, 'crates/forma-mcp/Cargo.toml'),
    '--bin',
    'forma-mcp',
    '--bin',
    'forma-cli',
  ];
  // Redirect build output to stderr (fd 2) so stdio JSON-RPC on stdout stays clean.
  let build = runBuild('cargo', [...baseArgs, '--offline'], {
    cwd: repoRoot,
    env,
    stdio: ['ignore', 2, 2],
  });
  if (build.status !== 0) {
    build = runBuild('cargo', baseArgs, {
      cwd: repoRoot,
      env,
      stdio: ['ignore', 2, 2],
    });
  }
  if (build.status !== 0) {
    process.stderr.write('forma-mcp build failed before launching MCP server\n');
    process.exit(build.status ?? 1);
  }
  // Cargo leaves an up-to-date executable untouched, so after an edit that relinks only one of
  // the two the other would look stale forever. A successful build vouches for both.
  const now = new Date();
  for (const output of plan.built) if (existsSync(output)) utimesSync(output, now, now);
  return resolveMcpLaunch(repoRoot, env, platform);
}

const invoked =
  process.argv[1] && import.meta.url === pathToFileURL(realpathSync(process.argv[1])).href;
if (invoked) {
  const { binary, bridge } = ensureMcpBinary();
  const child = spawn(binary, process.argv.slice(2), {
    cwd: root,
    env: { ...process.env, FORMA_MCP_BRIDGE: bridge },
    stdio: 'inherit',
  });
  for (const sig of ['SIGINT', 'SIGTERM']) {
    process.on(sig, () => {
      if (!child.killed) child.kill(sig);
    });
  }
  child.on('error', err => {
    process.stderr.write(`Failed to start ${binary}: ${err.message}\n`);
    process.exit(1);
  });
  child.on('exit', (code, signal) => {
    if (signal) process.kill(process.pid, signal);
    process.exit(code ?? 0);
  });
}
