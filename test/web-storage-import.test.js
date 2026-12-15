/**
 * Mirrors the fill-missing rule used by src/tauri-bridge.js when applying
 * Electron → Tauri localStorage dumps (never overwrite existing keys).
 */
const { describe, it } = require('node:test');
const assert = require('node:assert/strict');

function applyFillMissing(target, dumpLocalStorage) {
  const out = { ...target };
  let n = 0;
  for (const [k, v] of Object.entries(dumpLocalStorage || {})) {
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
});
