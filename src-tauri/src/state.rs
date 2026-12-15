use once_cell::sync::OnceCell;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::path::PathBuf;
use std::process::Child;
use std::sync::Mutex;

pub static BUNDLED_DATA: OnceCell<PathBuf> = OnceCell::new();

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct AppConfig {
    pub data_path: Option<String>,
    pub swarm_launch_script: Option<String>,
    pub forge_launch_script: Option<String>,
    pub forge_launch_args: Option<String>,
    #[serde(flatten)]
    pub extra: HashMap<String, Value>,
}

pub struct AppState {
    pub config: Mutex<AppConfig>,
    pub config_path: PathBuf,
    pub user_data_dir: PathBuf,
    pub data_path: Mutex<PathBuf>,
    pub char_list: Mutex<Option<Value>>,
    pub char_thumbs: Mutex<Option<Value>>,
    pub tag_assist: Mutex<Option<Value>>,
    pub launched: Mutex<HashMap<String, Child>>,
}

impl AppState {
    pub fn invalidate_cache(&self) {
        *self.char_list.lock().unwrap() = None;
        *self.char_thumbs.lock().unwrap() = None;
        *self.tag_assist.lock().unwrap() = None;
    }

    pub fn save_config(&self) -> Result<(), String> {
        let cfg = self.config.lock().unwrap();
        let json = serde_json::to_string_pretty(&*cfg).map_err(|e| e.to_string())?;
        if let Some(parent) = self.config_path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        std::fs::write(&self.config_path, json).map_err(|e| e.to_string())
    }

    pub fn neo_image_dir(&self) -> PathBuf {
        self.user_data_dir.join("neo-images")
    }
}
