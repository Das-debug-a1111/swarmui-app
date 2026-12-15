//! Optional `private/` extensions (same contract spirit as Electron's private/main.js).
//!
//! Without the folder, nothing changes. When present next to the repo / resources:
//! - `private/renderer.js` is copied into ui-dist by prepare-tauri-ui.mjs
//! - `private/tauri-commands.json` may list extra allowlisted invoke aliases (metadata only)
//! - `privateInvoke` / `privateOn` bridge through a generic event bus for renderer-side private UI
//!
//! Full Node `require(private/main.js)` native handlers are not executable inside the Rust
//! process; private authors should migrate those to Rust commands or keep using Electron on main.

use serde_json::{json, Value};
use std::fs;
use std::path::PathBuf;
use std::sync::Mutex;
use tauri::{AppHandle, Emitter, State};

pub struct PrivateBus {
    pub meta: Mutex<Value>,
}

impl Default for PrivateBus {
    fn default() -> Self {
        Self {
            meta: Mutex::new(Value::Null),
        }
    }
}

pub fn discover_private_root(cwd: &std::path::Path, resource_dir: Option<PathBuf>) -> Option<PathBuf> {
    let candidates = [
        cwd.join("private"),
        cwd.join("../private"),
        resource_dir.map(|r| r.join("private")).unwrap_or_default(),
    ];
    candidates.into_iter().find(|p| p.is_dir() && *p != PathBuf::new())
}

pub fn load_meta(root: &std::path::Path) -> Value {
    let path = root.join("tauri-commands.json");
    fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or(json!({ "present": true, "nativeCommands": [] }))
}

#[tauri::command]
pub fn private_status(bus: State<'_, PrivateBus>) -> Value {
    bus.meta.lock().unwrap().clone()
}

/// Generic private invoke: emits `private:<channel>` for renderer listeners and returns ack.
/// Real privileged work must be registered as first-party Rust commands.
#[tauri::command]
pub fn private_invoke(
    app: AppHandle,
    channel: String,
    payload: Option<Value>,
) -> Value {
    if channel.is_empty() || channel.len() > 120 || channel.contains("..") {
        return json!({ "error": "invalid_channel" });
    }
    let _ = app.emit(&format!("private:{channel}"), payload.unwrap_or(Value::Null));
    json!({ "ok": true, "note": "renderer_bus_only" })
}
