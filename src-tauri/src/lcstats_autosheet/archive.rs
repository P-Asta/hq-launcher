use std::collections::BTreeSet;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::Manager;

use crate::{version_dir, GameState};

pub fn save(
    app: &tauri::AppHandle,
    custom_directory: &str,
    reported_version: Option<u32>,
    raw: &str,
) -> Result<(), String> {
    let state = app.state::<GameState>();
    let versions: BTreeSet<_> = state
        .active
        .lock()
        .map_err(|_| "Game state lock poisoned".to_string())?
        .iter()
        .filter(|game| game.lcstats_enabled)
        .map(|game| game.version)
        .collect();
    if versions.is_empty() {
        return Ok(());
    }

    let directory = if custom_directory.trim().is_empty() {
        let version = select_version(&versions, reported_version)
            .ok_or("The payload did not identify which running game version produced it")?;
        version_dir(app, version)?.join("lcs")
    } else {
        PathBuf::from(custom_directory)
    };
    write_payload(&directory, raw).map_err(|e| format!("{}: {e}", directory.display()))
}

fn select_version(versions: &BTreeSet<u32>, reported_version: Option<u32>) -> Option<u32> {
    if versions.len() == 1 {
        return versions.first().copied();
    }
    reported_version.filter(|version| versions.contains(version))
}

fn write_payload(directory: &Path, raw: &str) -> io::Result<()> {
    if !directory.is_absolute() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Expected an absolute folder path",
        ));
    }
    fs::create_dir_all(directory)?;
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let mut suffix = 0u64;
    loop {
        let path = directory.join(format!("lcstats-{timestamp}-{suffix}.json"));
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(mut file) => {
                let result = file.write_all(raw.as_bytes());
                drop(file);
                if result.is_err() {
                    let _ = fs::remove_file(path);
                }
                return result;
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => suffix += 1,
            Err(e) => return Err(e),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chooses_the_payload_version_when_multiple_versions_are_running() {
        assert_eq!(select_version(&BTreeSet::from([73]), None), Some(73));
        let versions = BTreeSet::from([73, 81]);
        assert_eq!(select_version(&versions, Some(81)), Some(81));
        assert_eq!(select_version(&versions, Some(70)), None);
        assert_eq!(select_version(&versions, None), None);
    }

    #[test]
    fn preserves_each_raw_payload_in_a_separate_json_file() {
        let root = std::env::temp_dir().join(format!(
            "hq-lcstats-archive-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let directory = root.join("v81").join("lcs");
        let first = r#"{"Version":81,"name":"가나다"}"#;
        let second = r#"{"Version":81,"name":"Player 2"}"#;
        let read_payloads = || -> io::Result<BTreeSet<String>> {
            write_payload(&directory, first)?;
            write_payload(&directory, second)?;
            fs::read_dir(&directory)?
                .map(|entry| {
                    let path = entry?.path();
                    assert_eq!(path.extension().and_then(|ext| ext.to_str()), Some("json"));
                    fs::read_to_string(path)
                })
                .collect()
        };

        let result = read_payloads();
        let _ = fs::remove_dir_all(root);
        assert_eq!(
            result.unwrap(),
            BTreeSet::from([first.to_string(), second.to_string()])
        );
    }
}
