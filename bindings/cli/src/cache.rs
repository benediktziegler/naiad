//! The cache of `naiad check`, after ruff's and konform's: a file whose modification time,
//! size and permissions have not changed since its last check is not checked again.
//!
//! ```text
//! .naiad_cache/
//! ├── .gitignore       "*", so the cache is never committed
//! ├── CACHEDIR.TAG     the Cache Directory Tagging spec's marker
//! └── <version>/       one folder per naiad version, so an upgrade starts afresh
//!     └── <hash>.json  one file per project root and settings
//! ```
//!
//! An entry keeps the file's findings, so a cached run prints the same as a fresh one (it
//! reads a file with findings again, to print their lines and columns, but does not render
//! it). A document that names diagram files (`.. mermaid:: flow.mmd`) also keeps their keys.
//! Entries unseen for 30 days are dropped when the cache is written. The cache is written to
//! a temporary file and renamed, so concurrent runs never read half a file; one that does not
//! read is ignored and rewritten. The temporary file is created exclusively under an
//! unpredictable name, so a link planted in a cache folder that came with the repository is
//! never followed.

use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use naiad::Diagnostic;
use serde::{Deserialize, Serialize};

use crate::check::{Checked, Finding};
use crate::extract::Format;
use crate::settings::Settings;

/// Entries not seen for this long are dropped.
const EVICT_AFTER_MS: u64 = 30 * 24 * 3600 * 1000;
/// A hit rewrites its `last_seen` (and so the cache) only when it is older than this, so a
/// fully cached run writes nothing.
const REFRESH_AFTER_MS: u64 = 24 * 3600 * 1000;
/// Cache files larger than this are ignored.
const MAX_BYTES: u64 = 256 * 1024 * 1024;
/// Version of the cache file's layout.
const FORMAT_VERSION: u32 = 1;

/// What identifies a version of a file without reading it.
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Debug)]
pub struct FileKey {
    mtime_secs: u64,
    mtime_nanos: u32,
    len: u64,
    mode: u32,
}

impl FileKey {
    /// The key of the file at `path`, if it can be read.
    pub fn of(path: &Path) -> Option<Self> {
        let meta = fs::metadata(path).ok()?;
        let mtime = meta.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
        #[cfg(unix)]
        let mode = {
            use std::os::unix::fs::PermissionsExt;
            meta.permissions().mode()
        };
        #[cfg(not(unix))]
        let mode = u32::from(meta.permissions().readonly());
        Some(FileKey {
            mtime_secs: mtime.as_secs(),
            mtime_nanos: mtime.subsec_nanos(),
            len: meta.len(),
            mode,
        })
    }
}

/// A cached finding.
#[derive(Clone, Serialize, Deserialize)]
struct CachedFinding {
    file: Option<PathBuf>,
    diagram: usize,
    diagnostic: Diagnostic,
}

/// A cached check of one file.
#[derive(Clone, Serialize, Deserialize)]
struct Entry {
    key: FileKey,
    format: String,
    /// Diagram files it names: as printed, resolved, and their keys (`None`: unreadable).
    files: Vec<(PathBuf, PathBuf, Option<FileKey>)>,
    diagrams: usize,
    openings: Vec<naiad::Range>,
    findings: Vec<CachedFinding>,
    last_seen: u64,
}

#[derive(Default, Serialize, Deserialize)]
struct CacheFile {
    format_version: u32,
    root: PathBuf,
    entries: BTreeMap<PathBuf, Entry>,
}

/// An open cache.
pub struct Cache {
    path: PathBuf,
    data: CacheFile,
    changed: bool,
    now: u64,
}

/// A hit: what the file's check found, without its diagram files' texts.
pub struct Hit {
    /// The check, with `files` holding the named diagram files and no texts.
    pub checked: Checked,
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

/// FNV-1a, a hash that is the same on every machine and build.
fn hash(parts: &[&[u8]]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for part in parts {
        for &b in *part {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x0100_0000_01b3);
        }
        h ^= 0xff;
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

impl Cache {
    /// Opens the cache for `settings` in `dir`; empty when there is none yet or it does not
    /// read.
    pub fn open(dir: &Path, settings: &Settings) -> Self {
        let options = serde_json::to_string(&settings.checker.options).unwrap_or_default();
        let allow: Vec<&str> = settings.checker.allow.iter().map(String::as_str).collect();
        let allow = allow.join(",");
        let root = settings.root.to_string_lossy();
        let key = hash(&[
            root.as_bytes(),
            options.as_bytes(),
            allow.as_bytes(),
            settings.extensions_key().as_bytes(),
        ]);
        let path = dir
            .join(env!("CARGO_PKG_VERSION"))
            .join(format!("{key:016x}.json"));
        let data = fs::metadata(&path)
            .ok()
            .filter(|m| m.is_file() && m.len() <= MAX_BYTES)
            .and_then(|_| fs::read(&path).ok())
            .and_then(|bytes| serde_json::from_slice::<CacheFile>(&bytes).ok())
            .filter(|d| d.format_version == FORMAT_VERSION && d.root == settings.root)
            .unwrap_or_else(|| CacheFile {
                format_version: FORMAT_VERSION,
                root: settings.root.clone(),
                entries: BTreeMap::new(),
            });
        Cache {
            path,
            data,
            changed: false,
            now: now_ms(),
        }
    }

    /// The cached check of `path` read as `format`, if it is still valid.
    pub fn get(&mut self, path: &Path, format: Format) -> Option<Hit> {
        let id = path.canonicalize().ok()?;
        let key = FileKey::of(path)?;
        let entry = self.data.entries.get_mut(&id)?;
        if entry.key != key
            || entry.format != format.name()
            || entry.files.iter().any(|(_, p, k)| FileKey::of(p) != *k)
        {
            return None;
        }
        if self.now.saturating_sub(entry.last_seen) > REFRESH_AFTER_MS {
            entry.last_seen = self.now;
            self.changed = true;
        }
        let checked = Checked {
            diagrams: entry.diagrams,
            findings: entry
                .findings
                .iter()
                .map(|f| Finding {
                    file: f.file.clone(),
                    diagram: f.diagram,
                    diagnostic: f.diagnostic.clone(),
                })
                .collect(),
            files: entry
                .files
                .iter()
                .map(|(p, _, _)| (p.clone(), None))
                .collect(),
            openings: entry.openings.clone(),
        };
        Some(Hit { checked })
    }

    /// Notes the check of `path`, read as `format` when it had `key`.
    pub fn set(&mut self, path: &Path, key: Option<FileKey>, format: Format, checked: &Checked) {
        let (Ok(id), Some(key)) = (path.canonicalize(), key) else {
            return;
        };
        let entry = Entry {
            key,
            format: format.name().to_owned(),
            files: checked
                .files
                .iter()
                .map(|(p, text)| {
                    let key = text.as_ref().and_then(|_| FileKey::of(p));
                    (
                        p.clone(),
                        p.canonicalize().unwrap_or_else(|_| p.clone()),
                        key,
                    )
                })
                .collect(),
            diagrams: checked.diagrams,
            openings: checked.openings.clone(),
            findings: checked
                .findings
                .iter()
                .map(|f| CachedFinding {
                    file: f.file.clone(),
                    diagram: f.diagram,
                    diagnostic: f.diagnostic.clone(),
                })
                .collect(),
            last_seen: self.now,
        };
        self.data.entries.insert(id, entry);
        self.changed = true;
    }

    /// Writes the cache back if it changed, dropping stale entries.
    ///
    /// # Errors
    ///
    /// A message when it cannot be written.
    pub fn persist(mut self) -> Result<(), String> {
        let now = self.now;
        let before = self.data.entries.len();
        self.data
            .entries
            .retain(|_, e| now.saturating_sub(e.last_seen) <= EVICT_AFTER_MS);
        if !self.changed && self.data.entries.len() == before {
            return Ok(());
        }
        let dir = self.path.parent().expect("the cache file is in a folder");
        let fail = |e: std::io::Error| format!("cannot write the cache in {}: {e}", dir.display());
        init(dir.parent().unwrap_or(dir)).map_err(fail)?;
        fs::create_dir_all(dir).map_err(fail)?;
        let json = serde_json::to_vec(&self.data).map_err(|e| e.to_string())?;
        let name = self.path.file_name().unwrap_or_default().to_string_lossy();
        let (tmp, mut file) = create_temporary(dir, &name).map_err(fail)?;
        let written = file.write_all(&json).and_then(|()| {
            drop(file);
            fs::rename(&tmp, &self.path)
        });
        if let Err(e) = written {
            let _ = fs::remove_file(&tmp);
            return Err(fail(e));
        }
        Ok(())
    }
}

/// Creates a new temporary file for `name` in `dir`, under a name no other run picks.
///
/// The cache folder may come with the repository, so the file is created exclusively
/// (`create_new`, which neither follows a symbolic link planted under its name nor opens a
/// file that exists) under a name with the process id, the time and a counter, trying
/// another name when one is taken.
fn create_temporary(dir: &Path, name: &str) -> std::io::Result<(PathBuf, fs::File)> {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let mut last = None;
    for _ in 0..16 {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.subsec_nanos());
        let tmp = dir.join(format!(
            ".{name}.{}.{nanos:09}.{}.tmp",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)
        {
            Ok(file) => return Ok((tmp, file)),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => last = Some(e),
            Err(e) => return Err(e),
        }
    }
    Err(last.unwrap_or_else(|| std::io::ErrorKind::AlreadyExists.into()))
}

/// Creates the cache folder with its `.gitignore` and `CACHEDIR.TAG`.
fn init(dir: &Path) -> std::io::Result<()> {
    fs::create_dir_all(dir)?;
    write_new(
        &dir.join(".gitignore"),
        "# Created by naiad automatically.\n*\n",
    )?;
    write_new(
        &dir.join("CACHEDIR.TAG"),
        "Signature: 8a477f597d28d172789f06886806bc55\n\
         # This file is a cache directory tag created by naiad.\n\
         # For information about cache directory tags see https://bford.info/cachedir/\n",
    )
}

/// Writes `text` to a new file at `path`; leaves whatever is there (a file, a link) alone.
fn write_new(path: &Path, text: &str) -> std::io::Result<()> {
    match fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
    {
        Ok(mut f) => f.write_all(text.as_bytes()),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Ok(()),
        Err(e) => Err(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::check::Checker;

    #[test]
    fn hits_until_the_file_or_the_settings_change() {
        let dir = std::env::temp_dir().join(format!("naiad-cache-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let dir = dir.canonicalize().unwrap();
        let file = dir.join("a.mmd");
        fs::write(&file, "pie\n  \"A\" 1\n").unwrap();
        let settings = Settings::defaults(dir.clone());
        let cache_dir = dir.join(".naiad_cache");
        let checked =
            Checker::default().document("pie\n  \"A\" 1\n", Format::Mermaid, None, &mut |_| {
                Err(std::io::ErrorKind::NotFound.into())
            });
        let mut cache = Cache::open(&cache_dir, &settings);
        assert!(cache.get(&file, Format::Mermaid).is_none());
        cache.set(&file, FileKey::of(&file), Format::Mermaid, &checked);
        cache.persist().unwrap();
        assert!(cache_dir.join("CACHEDIR.TAG").exists());
        assert!(cache_dir.join(".gitignore").exists());

        let mut cache = Cache::open(&cache_dir, &settings);
        let hit = cache.get(&file, Format::Mermaid).unwrap();
        assert_eq!(hit.checked.findings, checked.findings);
        assert!(
            cache.get(&file, Format::Markdown).is_none(),
            "another format"
        );

        let mut other = Settings::defaults(dir.clone());
        other.checker.allow.insert("X".into());
        assert!(
            Cache::open(&cache_dir, &other)
                .get(&file, Format::Mermaid)
                .is_none()
        );

        fs::write(&file, "pie\n  \"A\" : 1\n").unwrap();
        assert!(
            cache.get(&file, Format::Mermaid).is_none(),
            "the file changed"
        );

        // A broken cache file is ignored.
        let path = Cache::open(&cache_dir, &settings).path;
        fs::write(&path, "{not json").unwrap();
        assert!(Cache::open(&cache_dir, &settings).data.entries.is_empty());
        fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn writing_follows_no_planted_links() {
        let dir = std::env::temp_dir().join(format!("naiad-cache-links-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let dir = dir.canonicalize().unwrap();
        let target = dir.join("victim");
        let settings = Settings::defaults(dir.clone());
        let cache_dir = dir.join(".naiad_cache");
        let cache = Cache::open(&cache_dir, &settings);
        let folder = cache.path.parent().unwrap().to_path_buf();
        fs::create_dir_all(&folder).unwrap();
        let name = cache
            .path
            .file_name()
            .unwrap()
            .to_string_lossy()
            .into_owned();
        // The names the old code used, and the marker files, as links to another file.
        let pid = std::process::id();
        std::os::unix::fs::symlink(&target, folder.join(format!(".{name}.{pid}.tmp"))).unwrap();
        std::os::unix::fs::symlink(&target, cache_dir.join(".gitignore")).unwrap();
        std::os::unix::fs::symlink(&target, cache_dir.join("CACHEDIR.TAG")).unwrap();
        let mut cache = cache;
        let file = dir.join("a.mmd");
        fs::write(&file, "pie\n").unwrap();
        let checked = Checker::default().document("pie\n", Format::Mermaid, None, &mut |_| {
            Err(std::io::ErrorKind::NotFound.into())
        });
        cache.set(&file, FileKey::of(&file), Format::Mermaid, &checked);
        cache.persist().unwrap();
        assert!(!target.exists(), "a link was followed");
        assert!(
            Cache::open(&cache_dir, &settings)
                .get(&file, Format::Mermaid)
                .is_some()
        );
        let leftovers = fs::read_dir(&folder)
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().ends_with(".tmp"))
            .count();
        assert_eq!(leftovers, 1, "only the planted link");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn temporary_names_differ() {
        let dir = std::env::temp_dir().join(format!("naiad-cache-tmp-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let (a, _) = create_temporary(&dir, "x.json").unwrap();
        let (b, _) = create_temporary(&dir, "x.json").unwrap();
        assert_ne!(a, b);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_hash_is_stable() {
        assert_eq!(hash(&[b"a", b"b"]), hash(&[b"a", b"b"]));
        assert_ne!(hash(&[b"ab"]), hash(&[b"a", b"b"]));
    }
}
