/**
 * Defer heavy tab scripts until first open — cuts resident JS/decode cost at idle.
 */
const LazyTabs = (() => {
  const loaded = new Set();
  const pending = new Map();

  const GROUPS = {
    flux: ['src/flux.js'],
    inpaint: ['src/inpaint.js', 'src/inpaintScheduler.js'],
    scheduler: ['src/scheduler.js', 'src/inpaintScheduler.js'],
    comic: ['src/jszip.min.js', 'src/jspdf.umd.min.js', 'src/comic.js'],
    twitter: ['src/watermark.js', 'src/twitter.js'],
    models: ['src/models.js'],
    xyz: ['src/xyzgrid.js'],
    bd: [], // BD loaded via Ext.tag already when present
  };

  function loadScript(src) {
    if (loaded.has(src)) return Promise.resolve();
    if (pending.has(src)) return pending.get(src);
    const p = new Promise((resolve, reject) => {
      const s = document.createElement('script');
      s.src = src;
      s.async = false;
      s.onload = () => { loaded.add(src); pending.delete(src); resolve(); };
      s.onerror = () => { pending.delete(src); reject(new Error('Failed to load ' + src)); };
      document.head.appendChild(s);
    });
    pending.set(src, p);
    return p;
  }

  async function ensure(tab) {
    const list = GROUPS[tab];
    if (!list) return;
    for (const src of list) await loadScript(src);
  }

  async function ensureXyz() {
    for (const src of GROUPS.xyz) await loadScript(src);
  }

  return { ensure, ensureXyz, loadScript };
})();
