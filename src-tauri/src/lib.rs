mod chromium_ls;
mod commands;
mod idb_mirror;
mod migration;
mod paths;
mod private_ext;
mod state;

use paths::{default_bundled_data, electron_user_data_candidates};
use private_ext::PrivateBus;
use state::{AppConfig, AppState, BUNDLED_DATA};
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use tauri::Manager;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // Prefer lower WebKit memory on software/Xvfb hosts; harmless when ignored.
    for (k, v) in [
        ("WEBKIT_DISABLE_COMPOSITING_MODE", "1"),
        ("WEBKIT_DISABLE_DMABUF_RENDERER", "1"),
    ] {
        if std::env::var_os(k).is_none() {
            std::env::set_var(k, v);
        }
    }

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .register_uri_scheme_protocol("neoimg", |ctx, request| {
            let state = ctx.app_handle().state::<Arc<AppState>>();
            serve_neo_image(&state, request.uri().path())
                .unwrap_or_else(|_| {
                    tauri::http::Response::builder()
                        .status(500)
                        .body(Vec::new())
                        .expect("neoimg error response")
                })
        })
        .setup(|app| {
            let user_data = app
                .path()
                .app_data_dir()
                .unwrap_or_else(|_| PathBuf::from(".swarm-app-data"));
            fs::create_dir_all(&user_data)?;

            let resource_dir = app.path().resource_dir().ok();
            let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
            let bundled = default_bundled_data(resource_dir, cwd.clone());
            let _ = BUNDLED_DATA.set(bundled.clone());

            let config_path = user_data.join("config.json");
            // Prefer Tauri config; if missing, seed from Electron userData when present.
            if !config_path.exists() {
                for candidate in electron_user_data_candidates() {
                    let electron_cfg = candidate.join("config.json");
                    if electron_cfg.exists() {
                        let _ = fs::copy(&electron_cfg, &config_path);
                        let src_neo = candidate.join("neo-images");
                        let dst_neo = user_data.join("neo-images");
                        if src_neo.is_dir() {
                            let _ = copy_dir(&src_neo, &dst_neo);
                        }
                        break;
                    }
                }
            }

            let config: AppConfig = fs::read_to_string(&config_path)
                .ok()
                .and_then(|s| serde_json::from_str(&s).ok())
                .unwrap_or_default();

            let data_path = config
                .data_path
                .as_ref()
                .map(PathBuf::from)
                .filter(|p| p.exists())
                .unwrap_or(bundled);

            let state = Arc::new(AppState {
                config: Mutex::new(config),
                config_path,
                user_data_dir: user_data.clone(),
                data_path: Mutex::new(data_path),
                char_list: Mutex::new(None),
                char_thumbs: Mutex::new(None),
                tag_assist: Mutex::new(None),
                launched: Mutex::new(HashMap::new()),
            });
            let _ = idb_mirror::seed_from_electron(&state);

            let private_bus = PrivateBus::default();
            if let Some(root) = private_ext::discover_private_root(&cwd, app.path().resource_dir().ok()) {
                *private_bus.meta.lock().unwrap() = private_ext::load_meta(&root);
            }
            app.manage(private_bus);
            app.manage(state);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::platform,
            commands::config_get,
            commands::config_set,
            commands::config_pick_data_folder,
            commands::char_list,
            commands::char_thumb,
            commands::char_tags,
            commands::char_thumbs_ready,
            commands::models_pick_folder,
            commands::models_download,
            commands::launcher_pick_script,
            commands::launcher_launch,
            commands::neo_save_image,
            commands::llm_generate,
            commands::llm_models,
            commands::migrate_electron_data,
            commands::storage_import_dump,
            commands::storage_load_dump,
            commands::install_update,
            idb_mirror::idb_mirror_write,
            idb_mirror::idb_mirror_read,
            idb_mirror::idb_mirror_dir,
            idb_mirror::idb_mirror_seed,
            private_ext::private_status,
            private_ext::private_invoke,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Swarm-App (Tauri)");
}

fn serve_neo_image(
    state: &AppState,
    path: &str,
) -> Result<tauri::http::Response<Vec<u8>>, Box<dyn std::error::Error>> {
    let name = path.trim_start_matches('/');
    let re = regex::Regex::new(r"^[\w-]+\.png$").unwrap();
    let headers = [("Access-Control-Allow-Origin", "*")];
    if !re.is_match(name) {
        return Ok(tauri::http::Response::builder()
            .status(404)
            .header(headers[0].0, headers[0].1)
            .body(Vec::new())?);
    }
    let file = state.neo_image_dir().join(name);
    match fs::read(file) {
        Ok(bytes) => Ok(tauri::http::Response::builder()
            .status(200)
            .header(headers[0].0, headers[0].1)
            .header("Content-Type", "image/png")
            .body(bytes)?),
        Err(_) => Ok(tauri::http::Response::builder()
            .status(404)
            .header(headers[0].0, headers[0].1)
            .body(Vec::new())?),
    }
}

fn copy_dir(src: &std::path::Path, dst: &std::path::Path) -> std::io::Result<()> {
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let to = dst.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_dir(&entry.path(), &to)?;
        } else {
            fs::copy(entry.path(), to)?;
        }
    }
    Ok(())
}
