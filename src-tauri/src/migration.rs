use crate::chromium_ls::{
    electron_local_storage_leveldb_candidates, merge_electron_leveldb_into_dump,
};
use crate::paths::electron_user_data_candidates;
use crate::state::AppState;
use serde_json::{Map, Value};
use std::fs;
use std::path::{Path, PathBuf};

fn web_storage_import_path(state: &AppState) -> PathBuf {
    state.user_data_dir.join("web-storage-import.json")
}

/// Copy Electron config + neo-images into the Tauri app data dir when missing,
/// and non-destructively import Chromium localStorage (presets, host, theme, …)
/// from Electron's `Local Storage/leveldb` into `web-storage-import.json`.
pub fn migrate_from_electron(state: &AppState) -> Result<Value, String> {
    let mut report = serde_json::Map::new();
    report.insert("migratedConfig".into(), Value::Bool(false));
    report.insert("migratedNeoImages".into(), Value::Bool(false));
    report.insert("source".into(), Value::Null);

    let candidates = electron_user_data_candidates();

    if !state.config_path.exists() {
        for candidate in &candidates {
            let electron_cfg = candidate.join("config.json");
            if !electron_cfg.exists() {
                continue;
            }
            report.insert(
                "source".into(),
                Value::String(candidate.display().to_string()),
            );

            fs::create_dir_all(&state.user_data_dir).map_err(|e| e.to_string())?;
            fs::copy(&electron_cfg, &state.config_path).map_err(|e| e.to_string())?;
            report.insert("migratedConfig".into(), Value::Bool(true));

            let src_neo = candidate.join("neo-images");
            let dst_neo = state.neo_image_dir();
            if src_neo.is_dir() {
                copy_dir_recursive(&src_neo, &dst_neo)?;
                report.insert("migratedNeoImages".into(), Value::Bool(true));
            }

            // Reload config into memory
            if let Ok(raw) = fs::read_to_string(&state.config_path) {
                if let Ok(cfg) = serde_json::from_str::<crate::state::AppConfig>(&raw) {
                    if let Some(ref p) = cfg.data_path {
                        *state.data_path.lock().unwrap() = PathBuf::from(p);
                    }
                    *state.config.lock().unwrap() = cfg;
                    state.invalidate_cache();
                }
            }
            break;
        }
    } else {
        report.insert(
            "skippedConfig".into(),
            Value::String("config already present".into()),
        );
    }

    // Always attempt localStorage LevelDB import (fill-missing only).
    let ls_report = import_electron_local_storage(state)?;
    report.insert("localStorage".into(), ls_report);

    Ok(Value::Object(report))
}

/// Scan Electron Chromium Local Storage LevelDB and merge into
/// `web-storage-import.json` without overwriting keys already in that dump.
pub fn import_electron_local_storage(state: &AppState) -> Result<Value, String> {
    let leveldb_dirs =
        electron_local_storage_leveldb_candidates(&electron_user_data_candidates());
    import_electron_local_storage_from(state, &leveldb_dirs)
}

pub fn import_electron_local_storage_from(
    state: &AppState,
    leveldb_dirs: &[PathBuf],
) -> Result<Value, String> {
    fs::create_dir_all(&state.user_data_dir).map_err(|e| e.to_string())?;
    let path = web_storage_import_path(state);

    let mut dump = if path.exists() {
        let raw = fs::read_to_string(&path).map_err(|e| e.to_string())?;
        serde_json::from_str::<Value>(&raw).unwrap_or_else(|_| {
            Value::Object({
                let mut m = Map::new();
                m.insert("localStorage".into(), Value::Object(Map::new()));
                m
            })
        })
    } else {
        Value::Object({
            let mut m = Map::new();
            m.insert("localStorage".into(), Value::Object(Map::new()));
            m
        })
    };

    let merge_report = merge_electron_leveldb_into_dump(&mut dump, leveldb_dirs)?;

    let added = merge_report
        .get("addedKeys")
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    let has_source = merge_report
        .get("source")
        .map(|s| !s.is_null())
        .unwrap_or(false);
    if added > 0 || has_source {
        if let Some(o) = dump.as_object_mut() {
            o.insert("importedAt".into(), Value::String(chrono_like_now()));
        }
        fs::write(
            &path,
            serde_json::to_string_pretty(&dump).map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;
    }

    Ok(merge_report)
}

fn chrono_like_now() -> String {
    // Avoid pulling chrono just for a stamp; RFC3339-ish UTC from system time.
    use std::time::{SystemTime, UNIX_EPOCH};
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    format!("{secs}Z")
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> Result<(), String> {
    fs::create_dir_all(dst).map_err(|e| e.to_string())?;
    for entry in fs::read_dir(src).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let ty = entry.file_type().map_err(|e| e.to_string())?;
        let to = dst.join(entry.file_name());
        if ty.is_dir() {
            copy_dir_recursive(&entry.path(), &to)?;
        } else if ty.is_file() {
            fs::copy(entry.path(), to).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

/// Import a JSON dump `{ "localStorage": { key: value, ... } }` produced by
/// `scripts/export-electron-storage.html` / the bridge helper so presets/settings/queue
/// survive the Electron → Tauri switch. Existing keys in the on-disk dump are kept
/// (incoming fills gaps only).
pub fn import_web_storage_dump(state: &AppState, dump: Value) -> Result<Value, String> {
    let path = web_storage_import_path(state);
    fs::create_dir_all(&state.user_data_dir).map_err(|e| e.to_string())?;

    let mut existing = if path.exists() {
        let raw = fs::read_to_string(&path).map_err(|e| e.to_string())?;
        serde_json::from_str::<Value>(&raw).unwrap_or(Value::Object(Map::new()))
    } else {
        Value::Object(Map::new())
    };

    let mut added = 0u64;
    if let Some(incoming_ls) = dump.get("localStorage").and_then(|v| v.as_object()) {
        let ls = existing
            .as_object_mut()
            .unwrap()
            .entry("localStorage")
            .or_insert_with(|| Value::Object(Map::new()));
        let ls_map = ls.as_object_mut().unwrap();
        for (k, v) in incoming_ls {
            if ls_map.contains_key(k) {
                continue;
            }
            if let Some(s) = v.as_str() {
                ls_map.insert(k.clone(), Value::String(s.to_string()));
                added += 1;
            }
        }
    }

    for (k, v) in dump.as_object().into_iter().flatten() {
        if k == "localStorage" {
            continue;
        }
        existing
            .as_object_mut()
            .unwrap()
            .entry(k.clone())
            .or_insert_with(|| v.clone());
    }

    fs::write(
        &path,
        serde_json::to_string_pretty(&existing).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    Ok(serde_json::json!({
        "ok": true,
        "path": path.display().to_string(),
        "addedKeys": added,
    }))
}

pub fn load_web_storage_dump(state: &AppState) -> Result<Option<Value>, String> {
    let path = web_storage_import_path(state);
    if !path.exists() {
        return Ok(None);
    }
    let raw = fs::read_to_string(path).map_err(|e| e.to_string())?;
    let v: Value = serde_json::from_str(&raw).map_err(|e| e.to_string())?;
    Ok(Some(v))
}

/// Per-value size cap when shipping the dump across Tauri IPC into WKWebView
/// `localStorage`. Electron can store multi‑MB keys (e.g. `tc-extra` ~12 MB) that
/// blow IPC / quota; presets (`swarmapp-presets`) are only a few KB.
pub const MAX_WEBVIEW_IMPORT_VALUE_BYTES: usize = 256_000;

/// Like [`load_web_storage_dump`], but drops oversize localStorage values so the
/// bridge can actually apply presets on `tauri://localhost` (and stay under quota).
pub fn load_web_storage_dump_for_webview(state: &AppState) -> Result<Option<Value>, String> {
    let Some(mut dump) = load_web_storage_dump(state)? else {
        return Ok(None);
    };
    let skipped = filter_oversize_local_storage(&mut dump, MAX_WEBVIEW_IMPORT_VALUE_BYTES);
    if let Some(obj) = dump.as_object_mut() {
        obj.insert(
            "skippedOversizeKeys".into(),
            Value::Array(skipped.into_iter().map(Value::String).collect()),
        );
    }
    Ok(Some(dump))
}

/// Remove localStorage string values larger than `max_bytes`. Returns dropped keys.
pub fn filter_oversize_local_storage(dump: &mut Value, max_bytes: usize) -> Vec<String> {
    let mut skipped = Vec::new();
    let Some(ls) = dump
        .as_object_mut()
        .and_then(|o| o.get_mut("localStorage"))
        .and_then(|v| v.as_object_mut())
    else {
        return skipped;
    };
    let oversize: Vec<String> = ls
        .iter()
        .filter_map(|(k, v)| {
            v.as_str()
                .filter(|s| s.len() > max_bytes)
                .map(|_| k.clone())
        })
        .collect();
    for k in oversize {
        ls.remove(&k);
        skipped.push(k);
    }
    skipped
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusty_leveldb::{Options, DB};
    use tempfile::tempdir;

    #[test]
    fn copy_dir_copies_files() {
        let dir = tempdir().unwrap();
        let src = dir.path().join("src");
        let dst = dir.path().join("dst");
        fs::create_dir_all(&src).unwrap();
        fs::write(src.join("a.png"), b"png").unwrap();
        copy_dir_recursive(&src, &dst).unwrap();
        assert_eq!(fs::read(dst.join("a.png")).unwrap(), b"png");
    }

    fn encode_latin1(s: &str) -> Vec<u8> {
        let mut out = Vec::with_capacity(1 + s.len());
        out.push(0x01);
        out.extend_from_slice(s.as_bytes());
        out
    }

    fn chromium_data_key(origin: &str, script_key: &str) -> Vec<u8> {
        let mut key = Vec::new();
        key.push(b'_');
        key.extend_from_slice(origin.as_bytes());
        key.push(0);
        key.extend_from_slice(&encode_latin1(script_key));
        key
    }

    #[test]
    fn import_dump_fill_missing_only() {
        let dir = tempdir().unwrap();
        let state = AppState {
            config: std::sync::Mutex::new(crate::state::AppConfig::default()),
            config_path: dir.path().join("config.json"),
            user_data_dir: dir.path().to_path_buf(),
            data_path: std::sync::Mutex::new(dir.path().to_path_buf()),
            char_list: std::sync::Mutex::new(None),
            char_thumbs: std::sync::Mutex::new(None),
            tag_assist: std::sync::Mutex::new(None),
            launched: std::sync::Mutex::new(std::collections::HashMap::new()),
        };

        import_web_storage_dump(
            &state,
            serde_json::json!({ "localStorage": { "a": "1", "b": "2" } }),
        )
        .unwrap();
        let r = import_web_storage_dump(
            &state,
            serde_json::json!({ "localStorage": { "a": "OVERWRITE", "c": "3" } }),
        )
        .unwrap();
        assert_eq!(r["addedKeys"], 1);
        let loaded = load_web_storage_dump(&state).unwrap().unwrap();
        assert_eq!(loaded["localStorage"]["a"], "1");
        assert_eq!(loaded["localStorage"]["c"], "3");
    }

    #[test]
    fn migrate_imports_leveldb_presets_into_dump() {
        let home = tempdir().unwrap();
        let leveldb = home
            .path()
            .join("swarm-app/Local Storage/leveldb");
        fs::create_dir_all(&leveldb).unwrap();
        {
            let mut db = DB::open(leveldb.to_str().unwrap(), Options::default()).unwrap();
            let key = chromium_data_key("file://", "swarmapp-presets");
            db.put(&key, &encode_latin1(r#"{"X":{}}"#)).unwrap();
            db.flush().unwrap();
        }

        let tauri_data = home.path().join("tauri-data");
        fs::create_dir_all(&tauri_data).unwrap();
        let state = AppState {
            config: std::sync::Mutex::new(crate::state::AppConfig::default()),
            config_path: tauri_data.join("config.json"),
            user_data_dir: tauri_data.clone(),
            data_path: std::sync::Mutex::new(tauri_data.clone()),
            char_list: std::sync::Mutex::new(None),
            char_thumbs: std::sync::Mutex::new(None),
            tag_assist: std::sync::Mutex::new(None),
            launched: std::sync::Mutex::new(std::collections::HashMap::new()),
        };

        let report = import_electron_local_storage_from(&state, &[leveldb.clone()]).unwrap();
        assert!(
            report["addedKeys"].as_u64().unwrap_or(0) >= 1,
            "expected presets imported: {report}"
        );
        let dump = load_web_storage_dump(&state).unwrap().unwrap();
        assert_eq!(dump["localStorage"]["swarmapp-presets"], r#"{"X":{}}"#);

        // Second run must not overwrite
        fs::write(
            web_storage_import_path(&state),
            serde_json::to_string_pretty(&serde_json::json!({
                "localStorage": { "swarmapp-presets": "{\"kept\":1}" }
            }))
            .unwrap(),
        )
        .unwrap();
        let report2 = import_electron_local_storage_from(&state, &[leveldb]).unwrap();
        assert_eq!(report2["addedKeys"], 0);
        let dump2 = load_web_storage_dump(&state).unwrap().unwrap();
        assert_eq!(dump2["localStorage"]["swarmapp-presets"], "{\"kept\":1}");
    }

    #[test]
    fn filter_drops_oversize_keeps_presets() {
        let mut dump = serde_json::json!({
            "localStorage": {
                "swarmapp-presets": "{\"A\":{}}",
                "tc-extra": "x".repeat(300_000),
                "swarm-host": "http://127.0.0.1:7801"
            }
        });
        let skipped = filter_oversize_local_storage(&mut dump, MAX_WEBVIEW_IMPORT_VALUE_BYTES);
        assert_eq!(skipped, vec!["tc-extra".to_string()]);
        assert_eq!(dump["localStorage"]["swarmapp-presets"], "{\"A\":{}}");
        assert!(dump["localStorage"].get("tc-extra").is_none());
        assert_eq!(dump["localStorage"]["swarm-host"], "http://127.0.0.1:7801");
    }
}
