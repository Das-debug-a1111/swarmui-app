#!/usr/bin/env node
/**
 * Copy the Electron renderer assets into ui-dist/ for the Tauri webview.
 * Keeps the existing frontend layout so parity stays high.
 */
import { cpSync, mkdirSync, rmSync, existsSync, writeFileSync, readFileSync } from 'node:fs';
import { join, dirname } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const out = join(root, 'ui-dist');

rmSync(out, { recursive: true, force: true });
mkdirSync(out, { recursive: true });

for (const name of ['index.html', 'src', 'styles']) {
  cpSync(join(root, name), join(out, name), { recursive: true });
}

// Optional private/ renderer hook (same as Electron): missing is fine.
const privateRenderer = join(root, 'private', 'renderer.js');
if (existsSync(privateRenderer)) {
  mkdirSync(join(out, 'private'), { recursive: true });
  cpSync(privateRenderer, join(out, 'private', 'renderer.js'));
}

// Inject the Tauri↔Electron bridge before app scripts if not already present.
const htmlPath = join(out, 'index.html');
let html = readFileSync(htmlPath, 'utf8');
if (!html.includes('src/tauri-bridge.js')) {
  html = html.replace(
    '<script src="src/ext.js"></script>',
    '<script src="src/tauri-bridge.js"></script>\n<script src="src/ext.js"></script>',
  );
  writeFileSync(htmlPath, html);
}

writeFileSync(join(out, '.tauri-ui-ready'), new Date().toISOString());
console.log('Prepared ui-dist for Tauri');
