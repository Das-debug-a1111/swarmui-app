/**
 * Defer heavy tab scripts until first open — cuts resident JS/decode cost at idle.
 */
const LazyTabs = (() => {
  const loaded = new Set();
  const pending = new Map();

  const GROUPS = {
    comic: ['src/jszip.min.js', 'src/jspdf.umd.min.js', 'src/comic.js'],
    twitter: ['src/watermark.js', 'src/twitter.js'],
    models: ['src/models.js'],
    xyz: ['src/xyzgrid.js'],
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
    const group = tab === 'comic' ? 'comic'
      : tab === 'twitter' ? 'twitter'
      : tab === 'models' ? 'models'
      : null;
    // XYZ grid is used from Txt2Img — warm it after first txt2img interaction via ensure('xyz')
    const list = group ? GROUPS[group] : null;
    if (!list) return;
    for (const src of list) await loadScript(src);
  }

  async function ensureXyz() {
    for (const src of GROUPS.xyz) await loadScript(src);
  }

  return { ensure, ensureXyz, loadScript };
})();
