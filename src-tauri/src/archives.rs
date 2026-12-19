//! Read-only verification of top-level repack archives using a supplied manifest.
use crate::patch::{local, Answer};
use md5::Md5;
use sha1::Sha1;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::Read,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Mutex,
    },
    time::Instant,
};
use tauri::{Emitter, State, Window};

#[derive(Default)]
pub struct Scan {
    active: Mutex<()>,
    cancelled: AtomicBool,
}

#[derive(serde::Serialize, Debug, Default)]
pub struct ResultSet {
    pub checked: usize,
    pub matched: usize,
    pub missing: Vec<String>,
    pub changed: Vec<String>,
    pub unreadable: Vec<String>,
    pub unlisted: usize,
}

#[derive(serde::Serialize, Clone)]
pub struct Progress {
    name: String,
    current: u64,
    total: u64,
}

fn is_data(s: &str) -> bool {
    let s = s.to_ascii_lowercase();
    [".bin", ".doi", ".arc", ".rar", ".7z", ".pak"]
        .iter()
        .any(|ext| s.ends_with(ext))
}
fn simple_name(raw: &str, sub: bool) -> Option<String> {
    let s = raw
        .trim()
        .trim_start_matches('*')
        .trim_matches('"')
        .replace('\\', "/");
    let s = s.strip_prefix("./").unwrap_or(&s);
    let s = if sub {
        s.strip_prefix("../").unwrap_or(s)
    } else {
        s
    };
    (is_data(s)
        && s.len() <= 255
        && !s.contains(['/', ':', '*', '?', '"', '|', '<', '>'])
        && !s.chars().any(char::is_control))
    .then(|| s.to_string())
}
fn parse_line(raw: &str, sfv: bool, sub: bool) -> Option<(String, String)> {
    let line = raw.trim_start_matches('\u{feff}').trim();
    if line.starts_with(['#', ';']) || line.len() > 1024 {
        return None;
    }
    let (filename, hash) = if sfv {
        line.rsplit_once(char::is_whitespace)?
    } else if let Some((prefix, h)) = line.rsplit_once(") = ") {
        (prefix.split_once('(')?.1, h)
    } else {
        let (h, f) = line.split_once(char::is_whitespace)?;
        (f, h)
    };
    if !matches!(hash.len(), 8 | 32 | 40 | 64) || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    Some((simple_name(filename, sub)?, hash.to_ascii_lowercase()))
}

struct Item {
    name: String,
    hash: String,
    bytes: u64,
}
struct Plan {
    files: Vec<Item>,
    total: u64,
    unlisted: usize,
}
fn plan(setup: &Path) -> Answer<Plan> {
    if !local(setup) || !fs::symlink_metadata(setup).is_ok_and(|m| m.is_file()) {
        return Err("Select the original setup file in the repack folder.".into());
    }
    let root = setup.parent().ok_or("Choose a setup folder.")?;
    let mut choices = Vec::new();
    let mut archives = BTreeMap::new();
    for child in ["", "MD5", "Checksums", "Verify"] {
        let folder = root.join(child);
        if !fs::symlink_metadata(&folder).is_ok_and(|m| m.is_dir() && !m.is_symlink()) {
            continue;
        }
        if !child.is_empty()
            && !fs::canonicalize(&folder)
                .is_ok_and(|p| p.parent() == fs::canonicalize(root).ok().as_deref())
        {
            continue;
        }
        let Ok(dir) = fs::read_dir(&folder) else {
            continue;
        };
        for file in dir.take(8192).flatten() {
            if !file.file_type().is_ok_and(|t| t.is_file()) {
                continue;
            }
            let name = file.file_name().to_string_lossy().to_lowercase();
            if child.is_empty() && is_data(&name) {
                archives.insert(name.clone(), file.metadata().map_or(0, |m| m.len()));
            }
            let ext = name.rsplit('.').next().unwrap_or_default();
            if matches!(
                ext,
                "md5"
                    | "sha1"
                    | "sha256"
                    | "sfv"
                    | "md5sum"
                    | "sha256sum"
                    | "sha1sum"
                    | "md5sums"
                    | "sha256sums"
            ) || matches!(
                name.as_str(),
                "md5sums.txt" | "checksums.txt" | "sha256sums.txt"
            ) {
                choices.push((file.path(), ext == "sfv", !child.is_empty()));
            }
        }
    }
    let mut best = BTreeMap::new();
    let mut best_score = (0, 0);
    choices.sort_unstable();
    for (path, sfv, sub) in choices.into_iter().take(64) {
        let Ok(f) = File::open(path) else { continue };
        let mut buf = Vec::new();
        if f.take(2_000_001).read_to_end(&mut buf).is_err() || buf.len() > 2_000_000 {
            continue;
        }
        let text = String::from_utf8_lossy(&buf);
        let mut map = BTreeMap::new();
        for (name, hash) in text
            .lines()
            .filter_map(|line| parse_line(line, sfv, sub))
            .take(4096)
        {
            map.insert(name.to_lowercase(), (name, hash));
        }
        let score = (
            map.keys().filter(|k| archives.contains_key(*k)).count(),
            map.len(),
        );
        if score > best_score {
            best = map;
            best_score = score;
        }
    }
    if best.is_empty() {
        return Err("No supported archive checksums found. Look for an MD5, SFV, SHA-1 or SHA-256 file in the repack or its MD5, Checksums or Verify folder.".into());
    }
    let unlisted = archives.keys().filter(|k| !best.contains_key(*k)).count();
    let mut total = 0u64;
    let files = best
        .into_iter()
        .map(|(key, (name, hash))| {
            let bytes = archives.get(&key).copied().unwrap_or(0);
            total = total.saturating_add(bytes);
            Item { name, hash, bytes }
        })
        .collect();
    Ok(Plan {
        files,
        total,
        unlisted,
    })
}

fn verify(
    setup: &Path,
    stop: &AtomicBool,
    mut progress: impl FnMut(Progress),
) -> Answer<ResultSet> {
    let p = plan(setup)?;
    let dir = setup.parent().ok_or("No source folder.")?;
    let mut results = ResultSet {
        unlisted: p.unlisted,
        ..Default::default()
    };
    let mut read = 0u64;
    let mut buffer = vec![0u8; 1 << 20];
    let mut last = Instant::now();
    for item in p.files {
        if stop.load(Ordering::Relaxed) {
            return Err("Archive check stopped. No files were changed.".into());
        }
        let full = dir.join(&item.name);
        if !full.try_exists().unwrap_or(true) {
            results.missing.push(item.name);
            continue;
        }
        if !fs::symlink_metadata(&full).is_ok_and(|m| m.is_file() && m.len() == item.bytes) {
            results.unreadable.push(item.name);
            continue;
        }
        let Ok(mut stream) = File::open(full) else {
            results.unreadable.push(item.name);
            continue;
        };
        let (mut md, mut sha, mut sha256, mut crc) = (
            Md5::new(),
            Sha1::new(),
            Sha256::new(),
            crc32fast::Hasher::new(),
        );
        let begin = read;
        loop {
            if stop.load(Ordering::Relaxed) {
                return Err("Archive check stopped. No files were changed.".into());
            }
            let Ok(len) = stream.read(&mut buffer) else {
                break;
            };
            if len == 0 {
                break;
            }
            let part = &buffer[..len];
            match item.hash.len() {
                8 => crc.update(part),
                32 => md.update(part),
                40 => sha.update(part),
                _ => sha256.update(part),
            }
            read = read.saturating_add(len as u64);
            if last.elapsed().as_millis() >= 180 {
                progress(Progress {
                    name: item.name.clone(),
                    current: read,
                    total: p.total,
                });
                last = Instant::now();
            }
        }
        if read - begin != item.bytes {
            results.unreadable.push(item.name);
            continue;
        }
        let value = match item.hash.len() {
            8 => format!("{:08x}", crc.finalize()),
            32 => format!("{:x}", md.finalize()),
            40 => format!("{:x}", sha.finalize()),
            _ => format!("{:x}", sha256.finalize()),
        };
        results.checked += 1;
        if value == item.hash {
            results.matched += 1
        } else {
            results.changed.push(item.name)
        }
    }
    Ok(results)
}

#[tauri::command]
pub async fn check_archives(
    path: PathBuf,
    window: Window,
    app: tauri::AppHandle,
) -> Answer<ResultSet> {
    use tauri::Manager;
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<Scan>();
        let _lock = state
            .active
            .try_lock()
            .map_err(|_| "An archive check is already in progress.")?;
        state.cancelled.store(false, Ordering::Relaxed);
        verify(&path, &state.cancelled, |p| {
            let _ = window.emit("scan-progress", p);
        })
    })
    .await
    .map_err(|_| "The archive check stopped.")?
}
#[tauri::command]
pub fn stop_scan(state: State<Scan>) {
    state.cancelled.store(true, Ordering::Relaxed);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn manifests() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        fs::create_dir(dir.join("MD5")).unwrap();
        let setup = dir.join("Setup.exe");
        fs::write(&setup, b"fixture").unwrap();
        for name in ["fg-01.bin", "fg-02.bin", "data 1.doi", "sample.arc"] {
            fs::write(dir.join(name), b"abc").unwrap()
        }
        fs::write(dir.join("MD5/fitgirl-bins.md5"),"900150983cd24fb0d6963f7d28e17f72 *fg-01.bin\n00000000000000000000000000000000 *fg-02.bin\n900150983cd24fb0d6963f7d28e17f72 *fg-opt.bin\n900150983cd24fb0d6963f7d28e17f72 *..\\..\\ignore.bin\n").unwrap();
        let r = verify(&setup, &AtomicBool::new(false), |_| {}).unwrap();
        assert_eq!(r.matched, 1);
        assert_eq!(r.changed, ["fg-02.bin"]);
        assert_eq!(r.missing, ["fg-opt.bin"]);
        assert_eq!(r.unlisted, 2);
        assert!(verify(&setup, &AtomicBool::new(true), |_| {}).is_err());
        assert!(parse_line("data 1.doi 352441C2", true, false).is_some());
        assert!(simple_name("..\\secret.bin", false).is_none());
        assert!(simple_name("c:\\file.doi", true).is_none());
    }
}
