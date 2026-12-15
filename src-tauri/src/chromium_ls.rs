//! Read Electron Chromium `Local Storage/leveldb` (DOM localStorage) without
//! opening a live Chromium lock. Used to recover presets (`swarmapp-presets`) and
//! other settings that never lived in `config.json`.

use chromium_storage_localstorage::{LocalStorageRecord, read_dir};
use serde_json::{Map, Value};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Flatten LevelDB records into script-key → string value.
/// Highest sequence number wins; deletion tombstones remove the key.
pub fn records_to_local_storage_map(records: &[LocalStorageRecord]) -> BTreeMap<String, String> {
    // (script_key) → (seq, Option<value>) — None means deleted at that seq
    let mut best: BTreeMap<String, (u64, Option<String>)> = BTreeMap::new();

    for rec in records {
        let LocalStorageRecord::Data {
            script_key,
            value,
            seq,
            deleted,
            ..
        } = rec
        else {
            continue;
        };
        let key = script_key.text.clone();
        if key.is_empty() {
            continue;
        }
        let entry = best.entry(key).or_insert((0, None));
        if *seq >= entry.0 {
            entry.0 = *seq;
            entry.1 = if *deleted {
                None
            } else {
                Some(value.text.clone())
            };
        }
    }

    best.into_iter()
        .filter_map(|(k, (_seq, v))| v.map(|val| (k, val)))
        .collect()
}

/// Read a Chromium `Local Storage/leveldb` directory into a flat key/value map.
pub fn read_leveldb_local_storage(dir: &Path) -> Result<BTreeMap<String, String>, String> {
    if !dir.is_dir() {
        return Err(format!("not a directory: {}", dir.display()));
    }
    let records = read_dir(dir).map_err(|e| e.to_string())?;
    Ok(records_to_local_storage_map(&records))
}

/// Candidate paths to Electron's Chromium Local Storage LevelDB.
pub fn electron_local_storage_leveldb_candidates(user_data_roots: &[PathBuf]) -> Vec<PathBuf> {
    user_data_roots
        .iter()
        .map(|root| root.join("Local Storage").join("leveldb"))
        .collect()
}

/// Insert keys from `incoming` into `existing` only when missing (non-destructive).
/// Returns the number of keys added.
pub fn fill_missing_local_storage(
    existing: &mut Map<String, Value>,
    incoming: &BTreeMap<String, String>,
) -> usize {
    let mut added = 0;
    for (k, v) in incoming {
        if existing.contains_key(k) {
            continue;
        }
        existing.insert(k.clone(), Value::String(v.clone()));
        added += 1;
    }
    added
}

/// Merge LevelDB maps from the first readable Electron candidate into a dump object
/// `{ "localStorage": { ... }, "source": "...", "importedFromElectronLeveldb": true }`.
/// Existing dump keys are never overwritten.
pub fn merge_electron_leveldb_into_dump(
    dump: &mut Value,
    leveldb_dirs: &[PathBuf],
) -> Result<Value, String> {
    let mut report = Map::new();
    report.insert("addedKeys".into(), Value::from(0));
    report.insert("source".into(), Value::Null);
    report.insert("totalKeysFromElectron".into(), Value::from(0));

    let ls = dump
        .as_object_mut()
        .ok_or_else(|| "dump must be a JSON object".to_string())?
        .entry("localStorage")
        .or_insert_with(|| Value::Object(Map::new()));
    let ls_map = ls
        .as_object_mut()
        .ok_or_else(|| "localStorage must be an object".to_string())?;

    for dir in leveldb_dirs {
        if !dir.is_dir() {
            continue;
        }
        match read_leveldb_local_storage(dir) {
            Ok(incoming) => {
                report.insert(
                    "totalKeysFromElectron".into(),
                    Value::from(incoming.len() as u64),
                );
                report.insert(
                    "source".into(),
                    Value::String(dir.display().to_string()),
                );
                let added = fill_missing_local_storage(ls_map, &incoming);
                report.insert("addedKeys".into(), Value::from(added as u64));
                dump.as_object_mut()
                    .unwrap()
                    .insert("importedFromElectronLeveldb".into(), Value::Bool(true));
                return Ok(Value::Object(report));
            }
            Err(e) => {
                report.insert(
                    "lastError".into(),
                    Value::String(format!("{}: {}", dir.display(), e)),
                );
            }
        }
    }

    Ok(Value::Object(report))
}

#[cfg(test)]
mod tests {
    use super::*;
    use chromium_storage_localstorage::LocalStorageRecord;
    use chromium_storage_localstorage::{Encoding, StorageValue};
    use rusty_leveldb::{Options, DB};
    use tempfile::tempdir;

    fn sv(text: &str) -> StorageValue {
        StorageValue {
            text: text.to_string(),
            raw: text.as_bytes().to_vec(),
            encoding: Encoding::Latin1,
            lossy: false,
        }
    }

    #[test]
    fn highest_seq_wins_and_tombstone_removes() {
        let records = vec![
            LocalStorageRecord::Data {
                origin: "file://".into(),
                script_key: sv("swarmapp-presets"),
                value: sv(r#"{"a":1}"#),
                seq: 1,
                deleted: false,
            },
            LocalStorageRecord::Data {
                origin: "file://".into(),
                script_key: sv("swarmapp-presets"),
                value: sv(r#"{"a":2}"#),
                seq: 5,
                deleted: false,
            },
            LocalStorageRecord::Data {
                origin: "file://".into(),
                script_key: sv("gone"),
                value: sv("x"),
                seq: 2,
                deleted: false,
            },
            LocalStorageRecord::Data {
                origin: "file://".into(),
                script_key: sv("gone"),
                value: sv(""),
                seq: 9,
                deleted: true,
            },
        ];
        let map = records_to_local_storage_map(&records);
        assert_eq!(map.get("swarmapp-presets").unwrap(), r#"{"a":2}"#);
        assert!(!map.contains_key("gone"));
    }

    #[test]
    fn fill_missing_does_not_overwrite() {
        let mut existing = Map::new();
        existing.insert("keep".into(), Value::String("mine".into()));
        let mut incoming = BTreeMap::new();
        incoming.insert("keep".into(), "theirs".into());
        incoming.insert("swarmapp-presets".into(), r#"{"p":1}"#.into());
        let n = fill_missing_local_storage(&mut existing, &incoming);
        assert_eq!(n, 1);
        assert_eq!(existing.get("keep").unwrap().as_str().unwrap(), "mine");
        assert_eq!(
            existing.get("swarmapp-presets").unwrap().as_str().unwrap(),
            r#"{"p":1}"#
        );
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
    fn reads_rusty_leveldb_fixture_with_presets() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("leveldb");
        {
            let mut db = DB::open(path.to_str().unwrap(), Options::default()).unwrap();
            let key = chromium_data_key("file://", "swarmapp-presets");
            let val = encode_latin1(r#"{"Portrait":{"prompt":"test"}}"#);
            db.put(&key, &val).unwrap();
            let key2 = chromium_data_key("file://", "swarm-host");
            db.put(&key2, &encode_latin1("http://127.0.0.1:7801")).unwrap();
            db.flush().unwrap();
        }

        let map = read_leveldb_local_storage(&path).unwrap();
        assert_eq!(
            map.get("swarmapp-presets").unwrap(),
            r#"{"Portrait":{"prompt":"test"}}"#
        );
        assert_eq!(map.get("swarm-host").unwrap(), "http://127.0.0.1:7801");

        let mut dump = serde_json::json!({ "localStorage": { "swarm-host": "already" } });
        let report = merge_electron_leveldb_into_dump(&mut dump, &[path]).unwrap();
        assert_eq!(report["addedKeys"], 1);
        assert_eq!(dump["localStorage"]["swarm-host"], "already");
        assert_eq!(
            dump["localStorage"]["swarmapp-presets"],
            r#"{"Portrait":{"prompt":"test"}}"#
        );
        assert_eq!(dump["importedFromElectronLeveldb"], true);
    }
}
