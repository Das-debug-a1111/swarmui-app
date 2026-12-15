use std::path::PathBuf;

/// Electron `userData` directory for package.json `name` `swarm-app`
/// (macOS: `~/Library/Application Support/swarm-app`).
/// Used to migrate config.json, neo-images, and Chromium `Local Storage/leveldb`
/// without touching Electron installs on `main`.
pub fn electron_user_data_candidates() -> Vec<PathBuf> {
    let mut out = Vec::new();
    #[cfg(target_os = "linux")]
    {
        if let Ok(home) = std::env::var("HOME") {
            out.push(PathBuf::from(home).join(".config/swarm-app"));
            // XDG
            if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME") {
                out.insert(0, PathBuf::from(xdg).join("swarm-app"));
            }
        }
    }
    #[cfg(target_os = "macos")]
    {
        if let Ok(home) = std::env::var("HOME") {
            out.push(PathBuf::from(home).join("Library/Application Support/swarm-app"));
        }
    }
    #[cfg(target_os = "windows")]
    {
        if let Ok(appdata) = std::env::var("APPDATA") {
            out.push(PathBuf::from(appdata).join("swarm-app"));
        }
    }
    out
}

pub fn default_bundled_data(resource_dir: Option<PathBuf>, cwd: PathBuf) -> PathBuf {
    if let Some(res) = resource_dir {
        let candidate = res.join("data");
        if candidate.exists() {
            return candidate;
        }
    }
    // Dev / unpackaged: repo assets/data
    let from_cwd = cwd.join("assets/data");
    if from_cwd.exists() {
        return from_cwd;
    }
    cwd.join("../assets/data")
}
