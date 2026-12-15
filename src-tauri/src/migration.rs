use crate::paths::electron_user_data_candidates;
use crate::state::AppState;
use serde_json::Value;
use std::fs;
use std::path::Path;

/// Copy Electron config + neo-images into the Tauri app data dir when missing.
/// Presets / queue / settings live in web storage; see `import_web_storage_dump`.
pub fn migrate_from_electron(state: &AppState) -> Result<Value, String> {
    let mut report = serde_json::Map::new();
    report.insert("migratedConfig".into(), Value::Bool(false));
    report.insert("migratedNeoImages".into(), Value::Bool(false));
    report.insert("source".into(), Value::Null);

    if state.config_path.exists() {
        report.insert("skipped".into(), Value::String("config already present".into()));
        return Ok(Value::Object(report));
    }

    for candidate in electron_user_data_candidates() {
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

    Ok(Value::Object(report))
}

use std::path::PathBuf;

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
/// survive the Electron → Tauri switch.
pub fn import_web_storage_dump(state: &AppState, dump: Value) -> Result<Value, String> {
    let path = state.user_data_dir.join("web-storage-import.json");
    fs::create_dir_all(&state.user_data_dir).map_err(|e| e.to_string())?;
    fs::write(&path, serde_json::to_string_pretty(&dump).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    Ok(serde_json::json!({ "ok": true, "path": path.display().to_string() }))
}

pub fn load_web_storage_dump(state: &AppState) -> Result<Option<Value>, String> {
    let path = state.user_data_dir.join("web-storage-import.json");
    if !path.exists() {
        return Ok(None);
    }
    let raw = fs::read_to_string(path).map_err(|e| e.to_string())?;
    let v: Value = serde_json::from_str(&raw).map_err(|e| e.to_string())?;
    Ok(Some(v))
}

#[cfg(test)]
mod tests {
    use super::*;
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
}
