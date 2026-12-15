#!/usr/bin/env node
/**
 * Collect footprint numbers for docs/rust-migration.md.
 * Works without a display for binary size; RAM/startup need a runnable binary.
 */
import { spawnSync, spawn } from 'node:child_process';
import { existsSync, statSync, writeFileSync, readdirSync } from 'node:fs';
import { join, dirname } from 'node:path';
import { fileURLToPath } from 'node:url';
import { performance } from 'node:perf_hooks';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const out = {
  measuredAt: new Date().toISOString(),
  host: {
    platform: process.platform,
    arch: process.arch,
    node: process.version,
  },
  electron: {},
  tauri: {},
  notes: [],
};

function fileSizeMb(p) {
  if (!existsSync(p)) return null;
  return +(statSync(p).size / (1024 * 1024)).toFixed(2);
}

function dirSizeMb(p) {
  if (!existsSync(p)) return null;
  let total = 0;
  const walk = (d) => {
    for (const name of readdirSync(d, { withFileTypes: true })) {
      const fp = join(d, name.name);
      if (name.isDirectory()) walk(fp);
      else total += statSync(fp).size;
    }
  };
  try { walk(p); } catch { return null; }
  return +(total / (1024 * 1024)).toFixed(2);
}

// Electron package weight (installed chromium)
out.electron.nodeModulesElectronMb = dirSizeMb(join(root, 'node_modules', 'electron', 'dist'));
out.electron.packageJsonVersion = JSON.parse(
  await import('node:fs').then((fs) => fs.readFileSync(join(root, 'package.json'), 'utf8')),
).version;

const tauriBinCandidates = [
  join(root, 'src-tauri', 'target', 'release', 'swarm-app'),
  join(root, 'src-tauri', 'target', 'debug', 'swarm-app'),
];
for (const bin of tauriBinCandidates) {
  const mb = fileSizeMb(bin);
  if (mb != null) {
    out.tauri.binaryPath = bin;
    out.tauri.binaryMb = mb;
    out.tauri.profile = bin.includes(`${join('target', 'release')}`) || bin.includes('target/release')
      ? 'release'
      : 'debug';
    break;
  }
}

const bundleDir = join(root, 'src-tauri', 'target', 'release', 'bundle');
out.tauri.bundleDirMb = dirSizeMb(bundleDir);

async function sampleRssMb(pid, samples = 5, gapMs = 400) {
  const values = [];
  for (let i = 0; i < samples; i++) {
    try {
      const status = await import('node:fs').then((fs) =>
        fs.readFileSync(`/proc/${pid}/status`, 'utf8'),
      );
      const m = status.match(/^VmRSS:\s+(\d+)\s+kB/m);
      if (m) values.push(+m[1] / 1024);
    } catch {}
    await new Promise((r) => setTimeout(r, gapMs));
  }
  if (!values.length) return null;
  values.sort((a, b) => a - b);
  return +values[Math.floor(values.length / 2)].toFixed(1);
}

async function measureStartup(cmd, args, env = {}) {
  if (process.env.DISPLAY == null && process.platform === 'linux') {
    out.notes.push(`Skipped runtime measure for ${cmd}: no DISPLAY`);
    return null;
  }
  const t0 = performance.now();
  const child = spawn(cmd, args, {
    cwd: root,
    env: { ...process.env, ...env },
    stdio: 'ignore',
  });
  // Wait briefly for process to settle
  await new Promise((r) => setTimeout(r, 3500));
  const startupMs = Math.round(performance.now() - t0);
  const rss = child.pid ? await sampleRssMb(child.pid) : null;
  try { child.kill('SIGTERM'); } catch {}
  return { startupMs, rssMbIdleApprox: rss, pid: child.pid };
}

// Optional: measure Electron if binary present
const electronBin = join(root, 'node_modules', 'electron', 'dist', 'electron');
if (existsSync(electronBin)) {
  out.electron.distMb = fileSizeMb(electronBin) ?? dirSizeMb(join(root, 'node_modules', 'electron', 'dist'));
  const m = await measureStartup(electronBin, [root]);
  if (m) out.electron.runtime = m;
} else {
  out.notes.push('Electron dist not found for runtime measure');
}

if (out.tauri.binaryPath && existsSync(out.tauri.binaryPath)) {
  const m = await measureStartup(out.tauri.binaryPath, []);
  if (m) out.tauri.runtime = m;
} else {
  out.notes.push('Tauri binary not found — run npm run tauri:build first for after numbers');
}

const dest = join(root, '.tauri-measurements.json');
writeFileSync(dest, JSON.stringify(out, null, 2));
console.log(JSON.stringify(out, null, 2));
console.log(`Wrote ${dest}`);
