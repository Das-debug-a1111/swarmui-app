/**
 * Mirrors the fill-missing + priority + oversize filter used by
 * src/tauri-bridge.js / Rust storage_load_dump when applying Electron → Tauri
 * localStorage dumps (never overwrite existing keys).
 */
const { describe, it } = require('node:test');
const assert = require('node:assert/strict');

const IMPORT_PRIORITY = [
  'swarmapp-presets',
  'swi-inpaint-presets',
  'swi-ips-presets',
  'swarm-host',
  'swarm-theme',
  'swarm-model',
  'tw-preset',
];
const MAX_WEBVIEW_IMPORT_VALUE_BYTES = 256_000;

function filterOversize(dumpLocalStorage, maxBytes = MAX_WEBVIEW_IMPORT_VALUE_BYTES) {
  const out = {};
  const skipped = [];
  for (const [k, v] of Object.entries(dumpLocalStorage || {})) {
    if (typeof v !== 'string') continue;
    if (v.length > maxBytes) {
      skipped.push(k);
      continue;
    }
    out[k] = v;
  }
  return { out, skipped };
}

function applyFillMissing(target, dumpLocalStorage) {
  const out = { ...target };
  let n = 0;
  const entries = Object.entries(dumpLocalStorage || {}).sort((a, b) => {
    const ia = IMPORT_PRIORITY.indexOf(a[0]);
    const ib = IMPORT_PRIORITY.indexOf(b[0]);
    const pa = ia === -1 ? IMPORT_PRIORITY.length : ia;
    const pb = ib === -1 ? IMPORT_PRIORITY.length : ib;
    return pa - pb;
  });
  for (const [k, v] of entries) {
    if (typeof v !== 'string') continue;
    if (Object.prototype.hasOwnProperty.call(out, k) && out[k] !== null) continue;
    out[k] = v;
    n++;
  }
  return { out, n };
}

describe('web-storage fill-missing', () => {
  it('imports swarmapp-presets when absent', () => {
    const { out, n } = applyFillMissing({}, {
      'swarmapp-presets': '{"A":{}}',
      'swarm-host': 'http://127.0.0.1:7801',
    });
    assert.equal(n, 2);
    assert.equal(out['swarmapp-presets'], '{"A":{}}');
  });

  it('does not overwrite existing Tauri keys', () => {
    const { out, n } = applyFillMissing(
      { 'swarmapp-presets': '{"kept":1}' },
      { 'swarmapp-presets': '{"from-electron":1}', 'swarm-host': 'http://x', theme: 'dark' },
    );
    assert.equal(out['swarmapp-presets'], '{"kept":1}');
    assert.equal(out['swarm-host'], 'http://x');
    assert.equal(out.theme, 'dark');
    assert.equal(n, 2);
  });

  it('drops oversize Electron keys like tc-extra but keeps presets', () => {
    const { out, skipped } = filterOversize({
      'tc-extra': 'x'.repeat(300_000),
      'swarmapp-presets': '{"A":{}}',
      'swarm-host': 'http://127.0.0.1:7801',
    });
    assert.deepEqual(skipped, ['tc-extra']);
    assert.equal(out['swarmapp-presets'], '{"A":{}}');
    assert.equal(out['swarm-host'], 'http://127.0.0.1:7801');
    assert.equal(out['tc-extra'], undefined);
  });

  it('applies priority keys before bulky ones', () => {
    const order = [];
    const dump = {
      'bd-projects': '{}',
      'swarmapp-presets': '{"P":{}}',
      'swarm-host': 'h',
    };
    const entries = Object.entries(dump).sort((a, b) => {
      const ia = IMPORT_PRIORITY.indexOf(a[0]);
      const ib = IMPORT_PRIORITY.indexOf(b[0]);
      const pa = ia === -1 ? IMPORT_PRIORITY.length : ia;
      const pb = ib === -1 ? IMPORT_PRIORITY.length : ib;
      return pa - pb;
    });
    for (const [k] of entries) order.push(k);
    assert.deepEqual(order, ['swarmapp-presets', 'swarm-host', 'bd-projects']);
  });
});
