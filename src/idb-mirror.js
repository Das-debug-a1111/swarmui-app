/**
 * File-backed mirror of IndexedDB stores so Electron ↔ Tauri can share
 * Scheduler queue and Comic autosave across webview engines.
 *
 * Mirror format: { version: 1, db, exportedAt, kv: { key: value, ... } }
 */
const IdBMirror = (() => {
  const SAFE = /^[a-z0-9._-]{1,64}$/i;

  async function dumpStore(dbName, storeName) {
    const db = await new Promise((res, rej) => {
      const r = indexedDB.open(dbName);
      r.onsuccess = () => res(r.result);
      r.onerror = () => rej(r.error);
      r.onupgradeneeded = () => { /* don't create empty DBs */ };
    });
    try {
      if (![...db.objectStoreNames].includes(storeName)) {
        return { version: 1, db: dbName, store: storeName, exportedAt: new Date().toISOString(), kv: {} };
      }
      const kv = await new Promise((res, rej) => {
        const tx = db.transaction(storeName, 'readonly');
        const store = tx.objectStore(storeName);
        const out = {};
        const req = store.openCursor();
        req.onsuccess = () => {
          const c = req.result;
          if (c) { out[String(c.key)] = c.value; c.continue(); }
          else res(out);
        };
        req.onerror = () => rej(req.error);
      });
      return { version: 1, db: dbName, store: storeName, exportedAt: new Date().toISOString(), kv };
    } finally {
      db.close();
    }
  }

  async function importStore(dbName, storeName, dump) {
    if (!dump || typeof dump !== 'object') throw new Error('dump invalide');
    const kv = dump.kv || {};
    const db = await new Promise((res, rej) => {
      const r = indexedDB.open(dbName, 1);
      r.onupgradeneeded = () => {
        if (![...r.result.objectStoreNames].includes(storeName)) {
          r.result.createObjectStore(storeName);
        }
      };
      r.onsuccess = () => res(r.result);
      r.onerror = () => rej(r.error);
    });
    try {
      await new Promise((res, rej) => {
        const tx = db.transaction(storeName, 'readwrite');
        const store = tx.objectStore(storeName);
        store.clear();
        for (const [k, v] of Object.entries(kv)) store.put(v, k);
        tx.oncomplete = () => res();
        tx.onerror = () => rej(tx.error);
      });
    } finally {
      db.close();
    }
    return Object.keys(kv).length;
  }

  async function persist(name, dump) {
    if (!SAFE.test(name)) throw new Error('nom de miroir invalide');
    if (!window.electronAPI?.idbMirrorWrite) return false;
    await window.electronAPI.idbMirrorWrite(name, dump);
    return true;
  }

  async function load(name) {
    if (!SAFE.test(name)) return null;
    if (!window.electronAPI?.idbMirrorRead) return null;
    return window.electronAPI.idbMirrorRead(name);
  }

  /** Export live IDB → disk mirror (and optional return). */
  async function syncOut(name, dbName, storeName) {
    const dump = await dumpStore(dbName, storeName);
    await persist(name, dump);
    return dump;
  }

  /**
   * If IndexedDB store looks empty, import from disk mirror (Electron userData
   * or Tauri app data — same IPC on both shells).
   */
  async function syncInIfEmpty(name, dbName, storeName, isEmpty) {
    let empty = true;
    try { empty = await isEmpty(); } catch { empty = true; }
    if (!empty) return { imported: false, reason: 'already_populated' };
    const dump = await load(name);
    if (!dump?.kv || !Object.keys(dump.kv).length) {
      return { imported: false, reason: 'no_mirror' };
    }
    const n = await importStore(dbName, storeName, dump);
    return { imported: true, keys: n };
  }

  return { dumpStore, importStore, persist, load, syncOut, syncInIfEmpty };
})();
