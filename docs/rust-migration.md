# Migration Electron → Rust (Tauri 2)

Branch: **`rust`** (never merges itself into production; review via draft PR → `main`).

## Stack choice

**Tauri 2 + system webview + Rust backend**, reusing the existing HTML/CSS/JS frontend.

| Option | Verdict |
|--------|---------|
| **Tauri 2 (chosen)** | Keeps Txt2Img / Edit / Inpaint / Scheduler / Comic / etc. with minimal UI rewrite. Native IPC becomes Rust commands. Packaging uses OS webview (WebKitGTK / WebView2 / WKWebView) instead of shipping Chromium. |
| Full native UI (egui/iced) | Would require rewriting ~20k+ lines of UI; high parity risk; postponed. |
| Stay on Electron | No memory/size relief from Chromium bundle. |

The renderer still talks to `window.electronAPI`. On Tauri, `src/tauri-bridge.js` maps that surface to `invoke` / events. Electron `preload.js` is unchanged on `main`.

## What is ported

- Config (`config.json`), character data IPC, model download + progress events
- Process launcher (SwarmUI / Forge scripts)
- Neo image store + `neoimg://` protocol
- Ollama LLM proxy (`llm:generate` / `llm:models`)
- Dialogs (folder / file pickers) via `tauri-plugin-dialog`
- Auto-migration of Electron `config.json` + `neo-images/` from the Electron userData folder when Tauri starts with an empty config
- Optional `web-storage-import.json` for presets / settings / queue keys (see below)

## User data compatibility

| Data | Strategy |
|------|----------|
| `config.json`, `neo-images/` | Copied automatically from Electron userData (`~/.config/swarm-app` on Linux, Application Support / `%APPDATA%` equivalents) on first Tauri launch |
| Presets, settings, host, theme, etc. (`localStorage`) | Export once from Electron with `scripts/export-electron-storage.html`, save as `web-storage-import.json` in the Tauri app data dir; the bridge imports on startup |
| Scheduler queue (IndexedDB) | Same-origin web storage is **not** shared with Chromium; re-import or rebuild queue after switch (IndexedDB dump tooling TBD) |
| Bundled `assets/data` | Bundled as Tauri resources (`data/`) |

Tauri app data uses identifier `com.swarmui.desktop` (avoids the macOS `.app` suffix clash). Electron paths are still probed for migration.

## Packaging & auto-update

| Platform | Status on `rust` |
|----------|------------------|
| Linux `.deb` | Built in CI / locally (`npm run tauri:build`) |
| macOS / Windows | Same Tauri targets; CI matrix can be extended |
| Auto-update | Electron `electron-updater` remains on `main`. Tauri updater plugin is prepared in docs but **not** enabled until a signing keypair is provisioned (`tauri signer generate`) and `createUpdaterArtifacts` + pubkey are set |

## Before / after measurements

Host: Linux x64 cloud VM, Xvfb display, Swarm-App **2.3.5**, measured **2026-12-15** (Europe/Paris).

| Metric | Electron (baseline) | Tauri / Rust (branch `rust`) |
|--------|---------------------|------------------------------|
| Runtime engine on disk | **~176 MB** (`node_modules/electron/dist` electron binary tree) | **~7.8 MB** release binary `src-tauri/target/release/swarm-app` |
| Linux package | AppImage via electron-builder (historically ~150–200 MB class) | **~5.5 MB** `Swarm-App_2.3.5_amd64.deb` |
| Idle RSS (Xvfb, ~10 s settle) | ~152 MB | ~176 MB |
| Idle PSS (Xvfb, ~10 s settle) | ~82 MB | ~87 MB |
| Time to RSS ≥ 30 MB | ~0.05 s | ~0.05 s |

### How to read these numbers

- **Install / download size** is the clear win: no Chromium in the package; the `.deb` is an order of magnitude smaller.
- **Idle RAM in this headless Xvfb setup is not yet a clear win.** Both stacks still host a full web UI; WebKitGTK + GTK can land in the same ballpark as a lightly loaded Electron process here. Expect more meaningful RAM gains on real desktops once Chromium’s baseline is fully in play, and after UI/asset lazy-loading work.
- Startup “to 30 MB RSS” is not “UI ready”; interactive cold-start timings should be re-measured on macOS / Windows / Linux desktops with a stopwatch or `ready-to-show` equivalent.

Reproduce:

```bash
npm ci
npm run prepare:ui
npm run tauri:build
npm run measure
# optional refined PSS sample: see scripts/measure-footprint.mjs + docs notes
```

## Dev / build commands

```bash
npm ci
npm run tauri:dev      # prepare ui-dist + run Tauri
npm run tauri:build    # release binary + bundles
npm test               # existing Node tests
npm run test:rust      # Rust unit tests
```

## Tests & CI

- Node: `npm test` (promptcore, neoengine, neoext, forgesort)
- Rust: download path validation, LLM text cleaning, migration copy helper
- GitHub Actions: `.github/workflows/rust-ci.yml` on pushes to `rust` (JS tests + `cargo test` + Tauri Linux deb build)

## Remaining work

1. Interactive parity QA on desktop (Txt2Img, Edit, Inpaint, Scheduler, Comic, Models, updates UI)
2. Enable `tauri-plugin-updater` with a real pubkey + GitHub `latest.json` artifacts
3. Expand CI to macOS / Windows bundles
4. IndexedDB queue migration helper
5. Optional: trim frontend startup cost (biggest remaining RAM lever)
6. Private extensions hook (`private/`) not ported to Tauri yet
7. Change `com.swarmui.desktop` ↔ Electron `com.swarmui.app` story if a single shared app-id is required later
