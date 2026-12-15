# Migration Electron → Rust (Tauri 2)

Branch: **`rust`** (draft PR to `main`; do not merge until parity + RAM goals verified).

## Stack choice

**Tauri 2 + system webview + Rust backend**, reusing the existing HTML/CSS/JS frontend.

| Option | Verdict |
|--------|---------|
| **Tauri 2 (chosen)** | Keeps product UI with an `electronAPI` bridge; Chromium is not shipped. |
| Full native UI (egui/iced) | Full rewrite; postponed. |
| Stay on Electron | No install-size relief. |

## What is ported

- Config, character data IPC, model download + progress, launchers, Neo images + `neoimg://`, Ollama
- **IndexedDB file mirrors** for Scheduler (`swarm-scheduler`) and Comic (`swarm-comic`) under `userData/idb-mirrors/` — written by both Electron and Tauri; Tauri seeds from Electron’s folder on first run
- **localStorage** auto-import from Electron Chromium `Local Storage/leveldb` (fill-missing only) + manual `web-storage-import.json` / export helper
- **`private/`**: `renderer.js` copied when present; `privateInvoke` / `privateOn` event bus on Tauri (Node `private/main.js` native handlers still Electron-only — migrate those to Rust if needed)
- Updater plugin + public key wired; signed artifacts when `TAURI_SIGNING_PRIVATE_KEY` is set in CI
- Packaging CI matrix: Linux / macOS / Windows

## RAM reductions (same frontend on both shells)

1. **Lazy tab scripts** — Edit/Inpaint/Scheduler/Comic/Twitter/Models/XYZ (+ jszip/jspdf) load on first open
2. **WebKit flags** at process start: `WEBKIT_DISABLE_COMPOSITING_MODE`, `WEBKIT_DISABLE_DMABUF_RENDERER` (when unset)
3. Avoid boot-time `Inpaint.init()`; WebKit-safe idle callback for XYZ warm-load

## Before / after measurements

**Method (identical both sides):** same `DISPLAY`, 12 s settle, default Txt2Img idle (heavy tabs not opened), median of 5 samples for VmRSS + Pss (`smaps_rollup`), plus process-tree sums. Script: `npm run measure` → `.tauri-measurements.json`.

**Host:** Linux x64 cloud VM, **Xvfb** (`DISPLAY=:99`), **no `/dev/dri` GPU** — software rendering. Re-measure on a real desktop GPU before calling the RAM goal done for production.

Latest matched run (**2026-12-15**, Europe/Paris):

| Metric | Electron | Tauri (release) | Delta |
|--------|----------|-----------------|-------|
| On-disk engine / binary | **176.13 MB** | **8.24 MB** | **−95%** |
| Linux `.deb` | (AppImage class ~150–200 MB) | **5.44 MB** | order-of-magnitude smaller |
| Idle **PSS tree** (primary RAM compare) | 260.9 MB | **201.6 MB** | **−23%** |
| Idle PSS main | 83.9 MB | **71.5 MB** | −15% |
| Idle RSS tree | 549.4 MB | **385.5 MB** | −30% |
| Idle RSS main | 152.0 MB | 153.0 MB | ~flat |
| Startup → RSS ≥ 30 MB | ~52 ms | ~52 ms | not “UI ready” |
| Process count | 7 | 3 | — |

**Honest reading:** on this Xvfb host, after lazy-load + WebKit tuning, **Tauri process-tree PSS is measurably under Electron**. Install size remains the largest win. GPU desktop numbers are still TODO.

## User data compatibility

| Data | Strategy |
|------|----------|
| `config.json`, `neo-images/` | Auto-copy from Electron userData on first Tauri launch |
| Scheduler queue / Comic autosave | Dual-write IndexedDB → `idb-mirrors/*.json`; import if IDB empty |
| Presets / settings (`localStorage`) | **Auto:** read Electron Chromium LevelDB (`…/swarm-app/Local Storage/leveldb`), merge into Tauri `web-storage-import.json`, apply **only missing** keys in the webview. Manual fallback: `scripts/export-electron-storage.html` |
| `private/` native Node handlers | Not executed in Tauri; renderer hooks only |

### Why presets were missing on first Tauri launch (macOS)

Electron stores presets in **Chromium DOM `localStorage`**, key `swarmapp-presets` (see `src/app.js`), not in `config.json`.

| Shell | App data directory (macOS) |
|-------|----------------------------|
| Electron (`name`: `swarm-app`) | `~/Library/Application Support/swarm-app/` |
| Tauri (`identifier`: `com.swarmui.desktop`) | `~/Library/Application Support/com.swarmui.desktop/` |

Inside Electron’s folder, Chromium keeps localStorage as LevelDB under `Local Storage/leveldb/`. Tauri’s WKWebView has a separate origin/store, so those keys do not appear until imported.

**Recovery (automatic):** relaunch `npm run tauri:dev` / the Tauri build after this fix. On startup the bridge calls `migrate_electron_data`, which reads the Electron LevelDB (read-only, non-destructive) and fills any keys still absent in Tauri’s webview — including `swarmapp-presets`. Electron’s folder is never modified.

**Dev vs packaged origin:** `tauri:dev` / the packaged app load the UI as `tauri://localhost` (WKWebView). A one-off HTTP origin (`http://127.0.0.1:1430`) may also exist if the CLI briefly served there — localStorage is **not** shared across those origins. Import must succeed on `tauri://localhost`.

**Why a 14 MB dump still left presets empty:** Electron LevelDB can contain multi‑MB keys (observed: `tc-extra` ≈ 12 MB). Shipping the whole dump through Tauri IPC into WKWebView fails or blows quota; the bridge now loads a size-filtered dump (skip values &gt; 256 KB), applies preset keys first, then fires `swarm-storage-imported` so `loadPresets()` re-runs after the async import (it used to race the first paint).

**Recovery (manual, if LevelDB is locked/corrupt):** open Electron Swarm-App → DevTools console or `scripts/export-electron-storage.html` → save `web-storage-import.json` into the Tauri app data dir above → relaunch Tauri.

## Packaging & auto-update

| Item | Status on `rust` |
|------|------------------|
| Linux deb/AppImage, macOS dmg, Windows NSIS | CI job `tauri-packaging` (matrix) |
| Updater pubkey | In `tauri.conf.json` |
| Signed updater artifacts | Enabled in CI **only if** secret `TAURI_SIGNING_PRIVATE_KEY` is set (private key must never be committed) |
| Endpoint | `…/releases/latest/download/latest.json` |

## Dev commands

```bash
npm ci
npm run tauri:dev
npm run tauri:build
npm test && npm run test:rust
npm run measure
```

## Tests & CI

- Node tests + Rust unit tests (download guards, LLM clean, IDB mirror names, migration copy, Chromium localStorage LevelDB import / fill-missing)
- `.github/workflows/rust-ci.yml`: js-tests, rust-tests, packaging on ubuntu/macOS/windows

## Parity QA (Xvfb, no SwarmUI backend)

| Surface | Electron | Tauri (after WebKit idle fix + rebuild) |
|---------|----------|----------------------------------------|
| Txt2Img chrome | PASS | PASS expected after rebuild (presets/connect/instance bar) — re-verify on next interactive pass |
| Edit | PASS | PASS (form chrome) |
| Inpaint | PASS | PASS (canvas chrome) |
| Scheduler | PASS | PASS (queue chrome) |
| Comic canvas | PASS | PASS |
| Known cosmetic | Top-bar overflow @1280px | WebKit default form controls; no native menu |

Evidence artifacts from QA agents: `/opt/cursor/artifacts/qa/`, videos under `/opt/cursor/artifacts/tauri-*.mp4`.

## Remaining (keep PR draft)

1. Re-confirm Txt2Img init on Tauri after latest rebuild (interactive)
2. Desktop **GPU** re-measure (same script) and paste numbers here
3. Add `TAURI_SIGNING_PRIVATE_KEY` repo secret; publish `latest.json` on release
4. Port any real `private/main.js` Node handlers the user relies on
5. WebKit CSS polish (select/checkbox appearance)
6. Mark PR ready **only** after (1)+(2) green and packaging CI green
