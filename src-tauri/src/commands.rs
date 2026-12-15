use crate::migration::{import_web_storage_dump, migrate_from_electron};
use crate::state::AppState;
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use flate2::read::GzDecoder;
use md5::{Digest, Md5};
use regex::Regex;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use tauri::{AppHandle, Emitter, State};
use url::Url;

fn settable_config_keys() -> HashSet<&'static str> {
    HashSet::from(["forgeLaunchArgs"])
}

fn launch_keys() -> HashSet<&'static str> {
    HashSet::from(["swarmLaunchScript", "forgeLaunchScript"])
}

const SAFE_ARG: &str = r"^[A-Za-z0-9_@+=:,./\\-]+$";

const MODEL_EXTS: &[&str] = &[
    ".safetensors",
    ".sft",
    ".ckpt",
    ".pt",
    ".pth",
    ".bin",
    ".gguf",
    ".onnx",
    ".zip",
];

#[tauri::command]
pub fn platform() -> String {
    std::env::consts::OS.to_string()
}

#[tauri::command]
pub fn config_get(state: State<'_, Arc<AppState>>) -> Value {
    let cfg = state.config.lock().unwrap();
    let data_path = state.data_path.lock().unwrap().display().to_string();
    json!({
        "dataPath": data_path,
        "swarmLaunchScript": cfg.swarm_launch_script,
        "forgeLaunchScript": cfg.forge_launch_script,
        "forgeLaunchArgs": cfg.forge_launch_args.clone().unwrap_or_default(),
    })
}

#[tauri::command]
pub fn config_set(state: State<'_, Arc<AppState>>, key: String, value: Value) -> Value {
    if !settable_config_keys().contains(key.as_str()) {
        return json!({ "error": "not_settable" });
    }
    {
        let mut cfg = state.config.lock().unwrap();
        match key.as_str() {
            "forgeLaunchArgs" => {
                cfg.forge_launch_args = value.as_str().map(|s| s.to_string());
            }
            _ => {}
        }
    }
    if let Err(e) = state.save_config() {
        return json!({ "error": e });
    }
    json!({ "ok": true })
}

#[tauri::command]
pub async fn config_pick_data_folder(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
) -> Result<Value, String> {
    use tauri_plugin_dialog::DialogExt;
    let folder = app
        .dialog()
        .file()
        .set_title("Select character data folder")
        .blocking_pick_folder();
    let Some(folder) = folder else {
        return Ok(Value::Null);
    };
    let chosen = folder.into_path().map_err(|e| e.to_string())?;
    let csv = chosen.join("wai_characters.csv");
    if !csv.exists() {
        return Ok(json!({ "error": "wai_characters.csv not found in this folder." }));
    }
    {
        let mut cfg = state.config.lock().unwrap();
        cfg.data_path = Some(chosen.display().to_string());
        *state.data_path.lock().unwrap() = chosen.clone();
    }
    state.save_config()?;
    state.invalidate_cache();
    Ok(json!({ "path": chosen.display().to_string() }))
}

#[tauri::command]
pub fn char_list(state: State<'_, Arc<AppState>>) -> Value {
    let data_path = state.data_path.lock().unwrap().clone();
    if data_path.as_os_str().is_empty() || !data_path.exists() {
        return json!({ "error": "no_data_path" });
    }
    {
        let cache = state.char_list.lock().unwrap();
        if let Some(ref v) = *cache {
            return v.clone();
        }
    }
    match fs::read_to_string(data_path.join("wai_characters.csv")) {
        Ok(csv) => {
            let list: Vec<Value> = csv
                .lines()
                .map(str::trim)
                .filter(|l| !l.is_empty())
                .filter_map(|l| {
                    let name = l.split(',').nth(1)?.trim();
                    if name.is_empty() {
                        return None;
                    }
                    let series = Regex::new(r"\(([^)]+)\)\s*$")
                        .ok()
                        .and_then(|re| {
                            re.captures(name)
                                .and_then(|c| c.get(1).map(|m| m.as_str().to_string()))
                        })
                        .unwrap_or_default();
                    Some(json!({ "name": name, "series": series }))
                })
                .collect();
            let v = Value::Array(list);
            *state.char_list.lock().unwrap() = Some(v.clone());
            v
        }
        Err(e) => json!({ "error": e.to_string() }),
    }
}

#[tauri::command]
pub fn char_thumb(state: State<'_, Arc<AppState>>, name: String) -> Option<String> {
    let data_path = state.data_path.lock().unwrap().clone();
    if !data_path.exists() {
        return None;
    }
    {
        let mut cache = state.char_thumbs.lock().unwrap();
        if cache.is_none() {
            let raw = fs::read_to_string(data_path.join("wai_character_thumbs.json")).ok()?;
            *cache = serde_json::from_str(&raw).ok();
        }
        let thumbs = cache.as_ref()?;
        let sanitized = name.replace('(', r"\(").replace(')', r"\)");
        let mut hasher = Md5::new();
        hasher.update(sanitized.as_bytes());
        let hash = hex::encode(hasher.finalize());
        let gzip_b64 = thumbs.get(&hash)?.as_str()?;
        let compressed = B64.decode(gzip_b64).ok()?;
        let mut decoder = GzDecoder::new(&compressed[..]);
        let mut decompressed = Vec::new();
        decoder.read_to_end(&mut decompressed).ok()?;
        Some(format!("data:image/webp;base64,{}", B64.encode(decompressed)))
    }
}

#[tauri::command]
pub fn char_tags(state: State<'_, Arc<AppState>>) -> Option<Value> {
    let data_path = state.data_path.lock().unwrap().clone();
    if !data_path.exists() {
        return None;
    }
    {
        let mut cache = state.tag_assist.lock().unwrap();
        if cache.is_none() {
            let raw = fs::read_to_string(data_path.join("wai_tag_assist.json")).ok()?;
            *cache = serde_json::from_str(&raw).ok();
        }
        cache.clone()
    }
}

#[tauri::command]
pub fn char_thumbs_ready(state: State<'_, Arc<AppState>>) -> bool {
    state.char_thumbs.lock().unwrap().is_some()
}

#[tauri::command]
pub async fn models_pick_folder(app: AppHandle) -> Result<Option<String>, String> {
    use tauri_plugin_dialog::DialogExt;
    let folder = app
        .dialog()
        .file()
        .set_title("Select your ComfyUI models folder")
        .blocking_pick_folder();
    Ok(folder.and_then(|f| f.into_path().ok()).map(|p| p.display().to_string()))
}

fn check_download(url: &str, dest_path: &str) -> Option<String> {
    let u = Url::parse(url).ok()?;
    if u.scheme() != "https" {
        return Some("Seuls les téléchargements https sont autorisés".into());
    }
    let path = Path::new(dest_path);
    if !path.is_absolute() {
        return Some("Chemin de destination invalide".into());
    }
    if dest_path.split(['/', '\\']).any(|p| p == "..") {
        return Some("Chemin de destination invalide (..)".into());
    }
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| format!(".{}", e.to_lowercase()))
        .unwrap_or_default();
    if !MODEL_EXTS.contains(&ext.as_str()) {
        return Some(format!("Type de fichier refusé : {}", if ext.is_empty() { "(aucune extension)" } else { &ext }));
    }
    None
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadArgs {
    pub url: String,
    pub dest_path: String,
}

#[tauri::command]
pub async fn models_download(
    app: AppHandle,
    args: DownloadArgs,
) -> Result<String, String> {
    if let Some(err) = check_download(&args.url, &args.dest_path) {
        return Err(err);
    }
    let dest = PathBuf::from(&args.dest_path);
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let tmp = PathBuf::from(format!("{}.tmp", args.dest_path));
    let _ = fs::remove_file(&tmp);

    let client = reqwest::Client::new();
    let mut res = client
        .get(&args.url)
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !res.status().is_success() {
        return Err(format!("Server returned {} for {}", res.status(), args.url));
    }
    let total = res.content_length().unwrap_or(0);
    let mut file = File::create(&tmp).map_err(|e| e.to_string())?;
    let mut downloaded: u64 = 0;
    while let Some(chunk) = res.chunk().await.map_err(|e| e.to_string())? {
        file.write_all(&chunk).map_err(|e| e.to_string())?;
        downloaded += chunk.len() as u64;
        let pct = if total > 0 {
            ((downloaded as f64 / total as f64) * 100.0).round() as i64
        } else {
            -1
        };
        let _ = app.emit(
            "models:progress",
            json!({
                "destPath": args.dest_path,
                "downloadedBytes": downloaded,
                "totalBytes": total,
                "pct": pct,
            }),
        );
    }
    drop(file);
    fs::rename(&tmp, &dest).map_err(|e| e.to_string())?;
    Ok(args.dest_path)
}

#[tauri::command]
pub async fn launcher_pick_script(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    key: String,
    title: String,
    message: String,
) -> Result<Option<String>, String> {
    if !launch_keys().contains(key.as_str()) {
        return Ok(None);
    }
    use tauri_plugin_dialog::DialogExt;
    let file = app
        .dialog()
        .file()
        .set_title(&title)
        .add_filter("Launch script", &["bat", "cmd", "sh", "command"])
        .blocking_pick_file();
    let Some(file) = file else {
        return Ok(None);
    };
    let path = file.into_path().map_err(|e| e.to_string())?;
    let path_str = path.display().to_string();
    {
        let mut cfg = state.config.lock().unwrap();
        match key.as_str() {
            "swarmLaunchScript" => cfg.swarm_launch_script = Some(path_str.clone()),
            "forgeLaunchScript" => cfg.forge_launch_script = Some(path_str.clone()),
            _ => {}
        }
    }
    state.save_config()?;
    let _ = message; // Electron dialog message; Tauri folder picker has no message field on all platforms
    Ok(Some(path_str))
}

#[tauri::command]
pub fn launcher_launch(
    state: State<'_, Arc<AppState>>,
    key: String,
    args: Option<Vec<String>>,
) -> Value {
    if !launch_keys().contains(key.as_str()) {
        return json!({ "error": "unknown_launcher" });
    }
    let args = args.unwrap_or_default();
    let re = Regex::new(SAFE_ARG).unwrap();
    if let Some(bad) = args.iter().find(|a| !re.is_match(a)) {
        return json!({ "error": format!("Argument refusé (caractères spéciaux) : {}", &bad.chars().take(40).collect::<String>()) });
    }

    {
        let mut launched = state.launched.lock().unwrap();
        if let Some(child) = launched.get_mut(&key) {
            if child.try_wait().ok().flatten().is_none() {
                return json!({ "ok": true, "alreadyRunning": true });
            }
        }
    }

    let script_path = {
        let cfg = state.config.lock().unwrap();
        match key.as_str() {
            "swarmLaunchScript" => cfg.swarm_launch_script.clone(),
            "forgeLaunchScript" => cfg.forge_launch_script.clone(),
            _ => None,
        }
    };
    let Some(script_path) = script_path else {
        return json!({ "error": "no_script_configured" });
    };
    let script = PathBuf::from(&script_path);
    if !script.exists() {
        let mut cfg = state.config.lock().unwrap();
        match key.as_str() {
            "swarmLaunchScript" => cfg.swarm_launch_script = None,
            "forgeLaunchScript" => cfg.forge_launch_script = None,
            _ => {}
        }
        drop(cfg);
        let _ = state.save_config();
        return json!({ "error": "script_not_found" });
    }

    let cwd = script.parent().unwrap_or(Path::new("."));
    let base = if cfg!(windows) {
        script
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default()
    } else {
        format!(
            "./{}",
            script
                .file_name()
                .map(|s| s.to_string_lossy())
                .unwrap_or_default()
        )
    };
    let command_line = if args.is_empty() {
        base
    } else {
        format!("{} {}", base, args.join(" "))
    };

    let mut cmd = if cfg!(windows) {
        let mut c = Command::new("cmd");
        c.args(["/C", &command_line]);
        c
    } else {
        let mut c = Command::new("sh");
        c.args(["-c", &command_line]);
        c
    };
    cmd.current_dir(cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());

    match cmd.spawn() {
        Ok(child) => {
            state.launched.lock().unwrap().insert(key, child);
            json!({ "ok": true })
        }
        Err(e) => json!({ "error": e.to_string() }),
    }
}

#[tauri::command]
pub fn neo_save_image(state: State<'_, Arc<AppState>>, bytes: Vec<u8>) -> Value {
    if bytes.len() < 8 || bytes[0..4] != [0x89, 0x50, 0x4E, 0x47] {
        return json!({ "error": "Image PNG invalide" });
    }
    let name = format!(
        "{}-{}.png",
        chrono_like_now(),
        &uuid::Uuid::new_v4().simple().to_string()[..8]
    );
    let dir = state.neo_image_dir();
    if let Err(e) = fs::create_dir_all(&dir) {
        return json!({ "error": format!("Image non enregistrée : {e}") });
    }
    if let Err(e) = fs::write(dir.join(&name), &bytes) {
        return json!({ "error": format!("Image non enregistrée : {e}") });
    }
    json!({ "url": format!("neoimg://img/{name}") })
}

fn chrono_like_now() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

fn llm_base_url(url: &str) -> Option<String> {
    let u = Url::parse(url.trim()).ok()?;
    if u.scheme() != "http" && u.scheme() != "https" {
        return None;
    }
    Some(u.origin().ascii_serialization())
}

fn llm_clean_text(raw: &str) -> String {
    let re_think = Regex::new(r"(?is)<think>.*?</think>").unwrap();
    let mut t = re_think.replace_all(raw, "").to_string();
    let re_open = Regex::new(r"(?is)<think>.*$").unwrap();
    t = re_open.replace_all(&t, "").to_string();
    t = t.replace("</think>", "");
    t = t.trim().to_string();
    if let Some(caps) = Regex::new(r"(?is)^```[a-z]*\n?([\s\S]*?)\n?```$")
        .unwrap()
        .captures(&t)
    {
        t = caps.get(1).unwrap().as_str().trim().to_string();
    }
    for (a, b) in [('"', '"'), ('\u{201C}', '\u{201D}'), ('\u{00AB}', '\u{00BB}')] {
        if t.len() > 1 && t.starts_with(a) && t.ends_with(b) && !t[1..t.len() - 1].contains(a) {
            t = t[1..t.len() - 1].trim().to_string();
            break;
        }
    }
    t
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LlmGenerateOpts {
    pub url: Option<String>,
    pub model: Option<String>,
    pub system: Option<String>,
    pub prompt: Option<String>,
    pub temperature: Option<f64>,
    pub unload: Option<bool>,
    pub history: Option<Vec<Value>>,
    pub num_ctx: Option<i64>,
    pub images: Option<Vec<String>>,
}

#[tauri::command]
pub async fn llm_generate(opts: LlmGenerateOpts) -> Value {
    let url = opts.url.unwrap_or_default();
    let Some(base) = llm_base_url(&url) else {
        return json!({ "error": "URL d'Ollama invalide." });
    };
    let model = opts.model.unwrap_or_default();
    if model.trim().is_empty() || model.len() > 200 {
        return json!({ "error": "Nom de modèle invalide." });
    }
    let system = opts.system.unwrap_or_default();
    if system.trim().is_empty() || system.len() > 20000 {
        return json!({ "error": "Prompt système (avec les exemples) vide ou trop long (max 20000 caractères)." });
    }
    let prompt = opts.prompt.unwrap_or_default();
    if prompt.trim().is_empty() || prompt.len() > 12000 {
        return json!({ "error": "Idée invalide (vide ou trop longue)." });
    }
    let temperature = opts.temperature.unwrap_or(-1.0);
    if !(0.0..=2.0).contains(&temperature) {
        return json!({ "error": "Température invalide (0 à 2)." });
    }

    let b64_re = Regex::new(r"^[A-Za-z0-9+/=]+$").unwrap();
    let mut image_count = 0usize;
    let mut check_images = |list: &Option<Vec<String>>| -> bool {
        let Some(list) = list else { return true };
        if list.is_empty() || list.len() > 2 {
            return false;
        }
        image_count += list.len();
        list.iter()
            .all(|b| !b.is_empty() && b.len() <= 8_000_000 && b64_re.is_match(b))
    };
    if opts.images.is_some() && !check_images(&opts.images) {
        return json!({ "error": "Image invalide (1 à 2 images en base64)." });
    }

    let mut past = Vec::new();
    if let Some(history) = &opts.history {
        if history.len() > 40 {
            return json!({ "error": "Historique de conversation invalide (40 messages max)." });
        }
        let mut total = 0usize;
        for m in history {
            let role = m.get("role").and_then(|v| v.as_str()).unwrap_or("");
            let content = m.get("content").and_then(|v| v.as_str()).unwrap_or("");
            if (role != "user" && role != "assistant")
                || content.trim().is_empty()
                || content.len() > 8000
            {
                return json!({ "error": "Historique de conversation invalide." });
            }
            total += content.len();
            let mut entry = json!({ "role": role, "content": content });
            if let Some(imgs) = m.get("images") {
                if role != "user" {
                    return json!({ "error": "Historique de conversation invalide (images)." });
                }
                let list: Option<Vec<String>> = imgs
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .filter_map(|v| v.as_str().map(|s| s.to_string()))
                            .collect()
                    });
                if !check_images(&list) {
                    return json!({ "error": "Historique de conversation invalide (images)." });
                }
                entry["images"] = imgs.clone();
            }
            past.push(entry);
        }
        if image_count > 2 {
            return json!({ "error": "Trop d'images dans la requête (2 maximum)." });
        }
        if total > 60000 {
            return json!({ "error": "Historique de conversation trop long." });
        }
    }

    let mut options = json!({ "temperature": temperature });
    if let Some(num_ctx) = opts.num_ctx {
        if !(2048..=32768).contains(&num_ctx) {
            return json!({ "error": "Taille de contexte invalide (2048 à 32768)." });
        }
        options["num_ctx"] = json!(num_ctx);
    }

    let mut user_msg = json!({ "role": "user", "content": prompt });
    if let Some(images) = &opts.images {
        user_msg["images"] = json!(images);
    }
    let mut messages = vec![json!({ "role": "system", "content": system })];
    messages.extend(past);
    messages.push(user_msg);

    let mut body = json!({
        "model": model.trim(),
        "messages": messages,
        "stream": false,
        "think": false,
        "keep_alive": if opts.unload.unwrap_or(false) { json!(0) } else { json!("5m") },
        "options": options,
    });

    let client = reqwest::Client::new();
    let timeout = if image_count > 0 {
        std::time::Duration::from_secs(180)
    } else {
        std::time::Duration::from_secs(120)
    };

    let post = |body: &Value| {
        let client = client.clone();
        let url = format!("{base}/api/chat");
        let body = body.clone();
        async move {
            client
                .post(url)
                .json(&body)
                .timeout(timeout)
                .send()
                .await
        }
    };

    let mut res = match post(&body).await {
        Ok(r) => r,
        Err(_) => {
            return json!({ "error": format!("Ollama ne répond pas à {base} — est-il lancé ?") });
        }
    };
    let mut status = res.status();
    let mut data: Value = res.json().await.unwrap_or(Value::Null);
    if status.as_u16() == 400
        && data
            .get("error")
            .and_then(|e| e.as_str())
            .map(|e| e.to_lowercase().contains("think"))
            .unwrap_or(false)
    {
        if let Some(obj) = body.as_object_mut() {
            obj.remove("think");
        }
        res = match post(&body).await {
            Ok(r) => r,
            Err(_) => {
                return json!({ "error": format!("Ollama ne répond pas à {base} — est-il lancé ?") });
            }
        };
        status = res.status();
        data = res.json().await.unwrap_or(Value::Null);
    }
    if !status.is_success() {
        let err = data
            .get("error")
            .cloned()
            .unwrap_or_else(|| json!(format!("Ollama a répondu HTTP {status}.")));
        return json!({ "error": err });
    }
    let text = llm_clean_text(
        data.pointer("/message/content")
            .and_then(|v| v.as_str())
            .unwrap_or(""),
    );
    if text.is_empty() {
        return json!({ "error": "Réponse vide du modèle." });
    }
    json!({ "ok": true, "text": text })
}

#[tauri::command]
pub async fn llm_models(url: String) -> Value {
    let Some(base) = llm_base_url(&url) else {
        return json!({ "error": "URL d'Ollama invalide." });
    };
    let client = reqwest::Client::new();
    let res = match client
        .get(format!("{base}/api/tags"))
        .timeout(std::time::Duration::from_secs(10))
        .send()
        .await
    {
        Ok(r) => r,
        Err(_) => {
            return json!({ "error": format!("Ollama ne répond pas à {base} — est-il lancé ?") });
        }
    };
    if !res.status().is_success() {
        return json!({ "error": format!("Ollama a répondu HTTP {}.", res.status()) });
    }
    let data: Value = res.json().await.unwrap_or(Value::Null);
    let models: Vec<String> = data
        .get("models")
        .and_then(|m| m.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|m| m.get("name").and_then(|n| n.as_str()).map(|s| s.to_string()))
                .collect()
        })
        .unwrap_or_default();
    json!({ "ok": true, "models": models })
}

#[tauri::command]
pub fn migrate_electron_data(state: State<'_, Arc<AppState>>) -> Result<Value, String> {
    migrate_from_electron(&state)
}

#[tauri::command]
pub fn storage_import_dump(state: State<'_, Arc<AppState>>, dump: Value) -> Result<Value, String> {
    import_web_storage_dump(&state, dump)
}

#[tauri::command]
pub fn storage_load_dump(state: State<'_, Arc<AppState>>) -> Result<Option<Value>, String> {
    // Filter multi‑MB Electron keys (e.g. tc-extra) so IPC + WKWebView quota
    // can still apply swarmapp-presets on http://127.0.0.1:1430 and tauri://localhost.
    crate::migration::load_web_storage_dump_for_webview(&state)
}

#[tauri::command]
pub fn install_update(app: AppHandle) -> Result<(), String> {
    // Handled by tauri-plugin-updater + process relaunch from the bridge.
    let _ = app;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_non_https_download() {
        assert!(check_download("http://example.com/a.safetensors", "/tmp/a.safetensors").is_some());
    }

    #[test]
    fn accepts_https_safetensors() {
        assert!(check_download(
            "https://example.com/a.safetensors",
            "/tmp/models/a.safetensors"
        )
        .is_none());
    }

    #[test]
    fn rejects_path_traversal() {
        assert!(check_download(
            "https://example.com/a.safetensors",
            "/tmp/../etc/a.safetensors"
        )
        .is_some());
    }

    #[test]
    fn llm_clean_strips_think() {
        let t = llm_clean_text("<think>secret</think>hello");
        assert_eq!(t, "hello");
    }

    #[test]
    fn llm_base_rejects_file() {
        assert!(llm_base_url("file:///tmp").is_none());
    }
}
