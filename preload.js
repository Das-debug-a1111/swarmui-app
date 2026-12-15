const { contextBridge, ipcRenderer } = require('electron');

contextBridge.exposeInMainWorld('electronAPI', {
  platform:            process.platform,
  charList:            ()     => ipcRenderer.invoke('char:list'),
  charThumb:           (name) => ipcRenderer.invoke('char:thumb', name),
  charTags:            ()     => ipcRenderer.invoke('char:tags'),
  charThumbsReady:     ()     => ipcRenderer.invoke('char:thumbsReady'),
  configGet:           ()          => ipcRenderer.invoke('config:get'),
  configSet:           (key, val)  => ipcRenderer.invoke('config:set', key, val),
  configPickDataFolder:()     => ipcRenderer.invoke('config:pickDataFolder'),
  onCloseWarning:       (cb)  => ipcRenderer.on('window:close-warning', (_, kind) => cb(kind)),
  onUpdateAvailable:    (cb)  => ipcRenderer.on('update-available', (_, v) => cb(v)),
  onUpdateProgress:     (cb)  => ipcRenderer.on('update-download-progress', (_, p) => cb(p)),
  onUpdateDownloaded:   (cb)  => ipcRenderer.on('update-downloaded', (_, v) => cb(v)),
  onUpdateError:        (cb)  => ipcRenderer.on('update-error', (_, m) => cb(m)),
  installUpdate:        ()    => ipcRenderer.invoke('app:installUpdate'),

  // Forge Neo : garder une image générée et recevoir son adresse
  neoSaveImage:         (bytes)    => ipcRenderer.invoke('neo:saveImage', bytes),

  // Extensions locales (dossier private/) : seuls les canaux préfixés « private: » sont accessibles
  privateInvoke:        (channel, ...args) => ipcRenderer.invoke('private:' + channel, ...args),
  privateOn:            (channel, cb) => ipcRenderer.on('private:' + channel, (_, value) => cb(value)),

  // Process launcher (SwarmUI, Forge, …) — key selects the config.json field
  pickLaunchScript:     (key, title, message) => ipcRenderer.invoke('launcher:pickScript', key, title, message),
  launchProcess:        (key, args)           => ipcRenderer.invoke('launcher:launch', key, args),

  // LLM local (Ollama)
  llmGenerate:          (opts)     => ipcRenderer.invoke('llm:generate', opts),
  llmModels:            (url)      => ipcRenderer.invoke('llm:models', url),

  // Model downloads
  pickModelsFolder:     ()         => ipcRenderer.invoke('models:pickFolder'),
  downloadModel:        (url, dst) => ipcRenderer.invoke('models:download', { url, destPath: dst }),
  onModelProgress:      (cb)       => ipcRenderer.on('models:progress', (_, d) => cb(d)),
  removeModelProgress:  ()         => ipcRenderer.removeAllListeners('models:progress'),

  // IndexedDB file mirrors (shared with Tauri shell on branch rust)
  idbMirrorWrite:       (name, dump) => ipcRenderer.invoke('idbMirror:write', name, dump),
  idbMirrorRead:        (name)       => ipcRenderer.invoke('idbMirror:read', name),
  idbMirrorDir:         ()           => ipcRenderer.invoke('idbMirror:dir'),
});
