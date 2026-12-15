use crate::paths::electron_user_data_candidates;
use crate::state::AppState;
use serde_json::Value;
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use tauri::State;

fn mirror_dir(state: &AppState) -> PathBuf {
    state.user_data_dir.join("idb-mirrors")
}

fn valid_name(name: &str) -> bool {
    let re = regex::Regex::new(r"^[a-zA-Z0-9._-]{1,64}$").unwrap();
    re.is_match(name)
}

/// Seed Tauri mirrors from Electron userData/idb-mirrors when missing.
pub fn seed_from_electron(state: &AppState) -> Result<Value, String> {
    let dest_dir = mirror_dir(state);
    fs::create_dir_all(&dest_dir).map_err(|e| e.to_string())?;
    let mut copied = Vec::new();
    for candidate in electron_user_data_candidates() {
        let src = candidate.join("idb-mirrors");
        if !src.is_dir() {
            continue;
        }
        for entry in fs::read_dir(&src).map_err(|e| e.to_string())? {
            let entry = entry.map_err(|e| e.to_string())?;
            let name = entry.file_name();
            let dest = dest_dir.join(&name);
            if dest.exists() {
                continue;
            }
            if entry.path().extension().and_then(|e| e.to_str()) == Some("json") {
                fs::copy(entry.path(), &dest).map_err(|e| e.to_string())?;
                copied.push(name.to_string_lossy().into_owned());
            }
        }
        if !copied.is_empty() {
            break;
        }
    }
    Ok(serde_json::json!({ "copied": copied }))
}

#[tauri::command]
pub fn idb_mirror_write(
    state: State<'_, Arc<AppState>>,
    name: String,
    dump: Value,
) -> Result<Value, String> {
    if !valid_name(&name) {
        return Err("nom de miroir invalide".into());
    }
    let dir = mirror_dir(&state);
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let dest = dir.join(format!("{name}.json"));
    fs::write(&dest, serde_json::to_vec(&dump).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    Ok(serde_json::json!({ "ok": true, "path": dest.display().to_string() }))
}

#[tauri::command]
pub fn idb_mirror_read(state: State<'_, Arc<AppState>>, name: String) -> Result<Option<Value>, String> {
    if !valid_name(&name) {
        return Ok(None);
    }
    // Prefer Tauri mirror; fall back to Electron userData mirrors.
    let local = mirror_dir(&state).join(format!("{name}.json"));
    if local.exists() {
        let raw = fs::read_to_string(local).map_err(|e| e.to_string())?;
        return Ok(Some(serde_json::from_str(&raw).map_err(|e| e.to_string())?));
    }
    for candidate in electron_user_data_candidates() {
        let p = candidate.join("idb-mirrors").join(format!("{name}.json"));
        if p.exists() {
            let raw = fs::read_to_string(p).map_err(|e| e.to_string())?;
            return Ok(Some(serde_json::from_str(&raw).map_err(|e| e.to_string())?));
        }
    }
    Ok(None)
}

#[tauri::command]
pub fn idb_mirror_dir(state: State<'_, Arc<AppState>>) -> String {
    mirror_dir(&state).display().to_string()
}

#[tauri::command]
pub fn idb_mirror_seed(state: State<'_, Arc<AppState>>) -> Result<Value, String> {
    seed_from_electron(&state)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_bad_names() {
        assert!(!valid_name("../x"));
        assert!(valid_name("swarm-scheduler"));
    }
}
