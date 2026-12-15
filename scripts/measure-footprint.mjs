#!/usr/bin/env node
/**
 * Matched Electron vs Tauri footprint measurement.
 * Same DISPLAY, same settle time, same UI tab (Txt2Img idle), PSS+RSS.
 * GPU/real compositor preferred; falls back to Xvfb with an explicit note.
 */
import { spawn } from 'node:child_process';
import { existsSync, statSync, writeFileSync, readdirSync, readFileSync, mkdirSync } from 'node:fs';
import { join, dirname } from 'node:path';
import { fileURLToPath } from 'node:url';
import { performance } from 'node:perf_hooks';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const SETTLE_MS = Number(process.env.MEASURE_SETTLE_MS || 12000);
const DISPLAY = process.env.DISPLAY || ':99';

const out = {
  measuredAt: new Date().toISOString(),
  method: {
    display: DISPLAY,
    settleMs: SETTLE_MS,
    uiState: 'idle after launch (default Txt2Img tab; heavy tabs not opened)',
    metrics: ['VmRSS', 'Pss (smaps_rollup)', 'startup_to_rss_30mb_ms', 'binary_or_dist_mb'],
    gpu: existsSync('/dev/dri') ? 'present' : 'absent — software/Xvfb class environment',
  },
  host: { platform: process.platform, arch: process.arch, node: process.version },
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

function readRssMb(pid) {
  try {
    const status = readFileSync(`/proc/${pid}/status`, 'utf8');
    const m = status.match(/^VmRSS:\s+(\d+)\s+kB/m);
    return m ? +m[1] / 1024 : null;
  } catch { return null; }
}

function readPssMb(pid) {
  try {
    const rollup = readFileSync(`/proc/${pid}/smaps_rollup`, 'utf8');
    const m = rollup.match(/^Pss:\s+(\d+)\s+kB/m);
    if (m) return +m[1] / 1024;
  } catch {}
  try {
    let total = 0;
    for (const line of readFileSync(`/proc/${pid}/smaps`, 'utf8').split('\n')) {
      if (line.startsWith('Pss:')) total += parseInt(line.split(/\s+/)[1], 10) || 0;
    }
    return total / 1024;
  } catch { return null; }
}

function treePids(rootPid) {
  const kids = new Map();
  try {
    for (const name of readdirSync('/proc')) {
      if (!/^\d+$/.test(name)) continue;
      try {
        const st = readFileSync(`/proc/${name}/status`, 'utf8');
        const pp = st.match(/^PPid:\s+(\d+)/m);
        if (!pp) continue;
        const ppid = +pp[1];
        if (!kids.has(ppid)) kids.set(ppid, []);
        kids.get(ppid).push(+name);
      } catch {}
    }
  } catch {}
  const out = new Set([rootPid]);
  const stack = [rootPid];
  while (stack.length) {
    const p = stack.pop();
    for (const c of kids.get(p) || []) {
      if (!out.has(c)) { out.add(c); stack.push(c); }
    }
  }
  return [...out];
}

function sumMetric(pids, fn) {
  let sum = 0; let n = 0;
  for (const pid of pids) {
    const v = fn(pid);
    if (v != null) { sum += v; n++; }
  }
  return n ? sum : null;
}

async function measureProcess(label, cmd, args) {
  if (!process.env.DISPLAY && process.platform === 'linux') {
    out.notes.push(`Skipped ${label}: no DISPLAY`);
    return null;
  }
  const t0 = performance.now();
  const child = spawn(cmd, args, {
    cwd: root,
    env: { ...process.env, DISPLAY },
    stdio: 'ignore',
  });
  let readyMs = null;
  const deadline = Date.now() + 15000;
  while (Date.now() < deadline) {
    const rss = child.pid ? readRssMb(child.pid) : null;
    if (rss != null && rss >= 30) {
      readyMs = Math.round(performance.now() - t0);
      break;
    }
    await new Promise((r) => setTimeout(r, 50));
  }
  await new Promise((r) => setTimeout(r, SETTLE_MS));
  const pids = child.pid ? treePids(child.pid) : [];
  const samples = [];
  for (let i = 0; i < 5; i++) {
    samples.push({
      rssMain: child.pid ? readRssMb(child.pid) : null,
      pssMain: child.pid ? readPssMb(child.pid) : null,
      rssTree: sumMetric(pids, readRssMb),
      pssTree: sumMetric(pids, readPssMb),
      procs: pids.length,
    });
    await new Promise((r) => setTimeout(r, 400));
  }
  const mid = (arr) => {
    const v = arr.filter((x) => x != null).sort((a, b) => a - b);
    return v.length ? +v[Math.floor(v.length / 2)].toFixed(1) : null;
  };
  try { child.kill('SIGTERM'); } catch {}
  await new Promise((r) => setTimeout(r, 500));
  try { child.kill('SIGKILL'); } catch {}
  return {
    startupToRss30MbMs: readyMs,
    settleMs: SETTLE_MS,
    rssMainMb: mid(samples.map((s) => s.rssMain)),
    pssMainMb: mid(samples.map((s) => s.pssMain)),
    rssTreeMb: mid(samples.map((s) => s.rssTree)),
    pssTreeMb: mid(samples.map((s) => s.pssTree)),
    processCount: mid(samples.map((s) => s.procs)),
  };
}

out.electron.nodeModulesElectronMb = dirSizeMb(join(root, 'node_modules', 'electron', 'dist'));
const electronBin = join(root, 'node_modules', 'electron', 'dist', 'electron');
if (existsSync(electronBin)) {
  out.electron.distMb = fileSizeMb(electronBin) ?? out.electron.nodeModulesElectronMb;
  out.electron.runtime = await measureProcess('electron', electronBin, [root]);
} else {
  out.notes.push('Electron binary missing');
}

const tauriRelease = join(root, 'src-tauri', 'target', 'release', 'swarm-app');
const tauriDebug = join(root, 'src-tauri', 'target', 'debug', 'swarm-app');
const tauriBin = existsSync(tauriRelease) ? tauriRelease : existsSync(tauriDebug) ? tauriDebug : null;
if (tauriBin) {
  out.tauri.binaryPath = tauriBin;
  out.tauri.binaryMb = fileSizeMb(tauriBin);
  out.tauri.profile = tauriBin.includes('release') ? 'release' : 'debug';
  out.tauri.runtime = await measureProcess('tauri', tauriBin, []);
} else {
  out.notes.push('Tauri binary missing — run npm run tauri:build');
}

out.tauri.debMb = null;
const debDir = join(root, 'src-tauri', 'target', 'release', 'bundle', 'deb');
if (existsSync(debDir)) {
  for (const f of readdirSync(debDir)) {
    if (f.endsWith('.deb')) out.tauri.debMb = fileSizeMb(join(debDir, f));
  }
}

const dest = join(root, '.tauri-measurements.json');
writeFileSync(dest, JSON.stringify(out, null, 2));
console.log(JSON.stringify(out, null, 2));
console.log(`Wrote ${dest}`);
