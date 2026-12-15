/**
 * Electron API compatibility shim for the Tauri 2 shell.
 * Electron keeps using preload.js; this file is a no-op outside Tauri.
 */
(function () {
  'use strict';
  if (window.electronAPI) return;
  const t = window.__TAURI__;
  if (!t?.core?.invoke) return;

  const invoke = t.core.invoke.bind(t.core);
  const listen = t.event?.listen?.bind(t.event);

  let platform = 'linux';
  invoke('platform').then((p) => {
    platform = p === 'windows' ? 'win32' : p === 'macos' ? 'darwin' : p;
  }).catch(() => {});

  const listeners = {
    closeWarning: [],
    updateAvailable: [],
    updateProgress: [],
    updateDownloaded: [],
    updateError: [],
    modelProgress: [],
  };

  if (listen) {
    listen('window:close-warning', (ev) => listeners.closeWarning.forEach((cb) => cb(ev.payload)));
    listen('update-available', (ev) => listeners.updateAvailable.forEach((cb) => cb(ev.payload)));
    listen('update-download-progress', (ev) => listeners.updateProgress.forEach((cb) => cb(ev.payload)));
    listen('update-downloaded', (ev) => listeners.updateDownloaded.forEach((cb) => cb(ev.payload)));
    listen('update-error', (ev) => listeners.updateError.forEach((cb) => cb(ev.payload)));
    listen('models:progress', (ev) => listeners.modelProgress.forEach((cb) => cb(ev.payload)));
  }

  /** Apply these before bulky chat/UI keys so presets survive quota pressure. */
  const IMPORT_PRIORITY = [
    'swarmapp-presets',
    'swi-inpaint-presets',
    'swi-ips-presets',
    'swarm-host',
    'swarm-theme',
    'swarm-model',
    'tw-preset',
  ];

  function importEntryOrder(a, b) {
    const ia = IMPORT_PRIORITY.indexOf(a[0]);
    const ib = IMPORT_PRIORITY.indexOf(b[0]);
    const pa = ia === -1 ? IMPORT_PRIORITY.length : ia;
    const pb = ib === -1 ? IMPORT_PRIORITY.length : ib;
    return pa - pb;
  }

  /**
   * Fill missing localStorage keys only — never overwrite Tauri/WebKit values.
   * Works for both `http://127.0.0.1:1430` (tauri:dev) and `tauri://localhost`
   * (packaged / asset protocol). Rust drops multi‑MB Electron keys (tc-extra, …)
   * so IPC + WKWebView quota can still apply swarmapp-presets.
   */
  async function applyWebStorageImport() {
    try {
      await invoke('migrate_electron_data').catch(() => null);
      const dump = await invoke('storage_load_dump');
      if (!dump?.localStorage || typeof dump.localStorage !== 'object') return;
      const skipped = Array.isArray(dump.skippedOversizeKeys) ? dump.skippedOversizeKeys : [];
      if (skipped.length) {
        console.info(`[tauri-bridge] skipped ${skipped.length} oversize Electron key(s)`, skipped);
      }
      let n = 0;
      const entries = Object.entries(dump.localStorage).sort(importEntryOrder);
      for (const [k, v] of entries) {
        if (typeof v !== 'string') continue;
        if (localStorage.getItem(k) !== null) continue;
        try {
          localStorage.setItem(k, v);
          n++;
        } catch (err) {
          console.warn(`[tauri-bridge] localStorage.setItem failed for ${k}`, err);
        }
      }
      if (n) {
        console.info(`[tauri-bridge] imported ${n} missing localStorage keys @ ${location.origin}`);
      }
      // App.js re-runs loadPresets — import is async and races first paint.
      window.dispatchEvent(new CustomEvent('swarm-storage-imported', {
        detail: { imported: n, origin: location.origin, skippedOversize: skipped },
      }));
    } catch (e) {
      console.warn('[tauri-bridge] storage import skipped', e);
    }
  }

  invoke('idb_mirror_seed').catch(() => {});
  const storageReady = applyWebStorageImport();

  const privateListeners = {};

  window.electronAPI = {
    get platform() { return platform; },
    /** Resolves after Electron→webview localStorage fill-missing finishes. */
    whenStorageReady: () => storageReady,

    charList: () => invoke('char_list'),
    charThumb: (name) => invoke('char_thumb', { name }),
    charTags: () => invoke('char_tags'),
    charThumbsReady: () => invoke('char_thumbs_ready'),
    configGet: () => invoke('config_get'),
    configSet: (key, val) => invoke('config_set', { key, value: val }),
    configPickDataFolder: () => invoke('config_pick_data_folder'),

    onCloseWarning: (cb) => listeners.closeWarning.push(cb),
    onUpdateAvailable: (cb) => listeners.updateAvailable.push(cb),
    onUpdateProgress: (cb) => listeners.updateProgress.push(cb),
    onUpdateDownloaded: (cb) => listeners.updateDownloaded.push(cb),
    onUpdateError: (cb) => listeners.updateError.push(cb),

    installUpdate: async () => {
      try {
        if (t.updater?.check) {
          const update = await t.updater.check();
          if (update) {
            await update.downloadAndInstall();
            t.process?.relaunch?.();
          }
        } else {
          await invoke('install_update');
        }
      } catch (e) {
        listeners.updateError.forEach((cb) => cb(String(e)));
      }
    },

    neoSaveImage: async (bytes) => {
      const arr = bytes instanceof Uint8Array ? Array.from(bytes)
        : bytes instanceof ArrayBuffer ? Array.from(new Uint8Array(bytes))
        : Array.from(bytes);
      return invoke('neo_save_image', { bytes: arr });
    },

    privateInvoke: (channel, ...args) =>
      invoke('private_invoke', { channel, payload: args.length <= 1 ? (args[0] ?? null) : args }),
    privateOn: (channel, cb) => {
      if (!privateListeners[channel]) {
        privateListeners[channel] = [];
        if (listen) {
          listen('private:' + channel, (ev) => {
            privateListeners[channel].forEach((fn) => fn(ev.payload));
          });
        }
      }
      privateListeners[channel].push(cb);
    },

    pickLaunchScript: (key, title, message) =>
      invoke('launcher_pick_script', { key, title, message }),
    launchProcess: (key, args) => invoke('launcher_launch', { key, args: args || [] }),

    llmGenerate: (opts) => invoke('llm_generate', { opts }),
    llmModels: (url) => invoke('llm_models', { url }),

    pickModelsFolder: () => invoke('models_pick_folder'),
    downloadModel: (url, dst) => invoke('models_download', { args: { url, destPath: dst } }),
    onModelProgress: (cb) => { listeners.modelProgress.push(cb); },
    removeModelProgress: () => { listeners.modelProgress.length = 0; },

    idbMirrorWrite: (name, dump) => invoke('idb_mirror_write', { name, dump }),
    idbMirrorRead: (name) => invoke('idb_mirror_read', { name }),
    idbMirrorDir: () => invoke('idb_mirror_dir'),
  };
})();
