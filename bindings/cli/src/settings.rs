//! The project settings of `naiad check` and `naiad lsp`: `naiad.toml`, or `[tool.naiad]` in
//! `pyproject.toml`, found by walking up from a folder.
//!
//! ```toml
//! # naiad.toml
//! include = ["docs/**"]                  # walk only these (paths relative to this file)
//! exclude = ["docs/legacy/**"]
//! allow = ["PIE_DUPLICATE_SLICE"]        # warning codes not to report
//! deny-warnings = true                   # warnings fail the check
//! cache-dir = ".naiad_cache"
//!
//! [extensions]                           # more file extensions and their formats
//! txt = "rst"
//!
//! [options]                              # render options, in Mermaid's config shape
//! theme = "dark"
//! flowchart = { curve = "linear" }
//! ```

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use globset::{Glob, GlobSet, GlobSetBuilder};
use naiad::Options;
use serde::Deserialize;

use crate::check::Checker;
use crate::extract::Format;

/// The settings file's keys.
#[derive(Deserialize, Default)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
struct File {
    include: Option<Vec<String>>,
    #[serde(default)]
    exclude: Vec<String>,
    #[serde(default)]
    extensions: BTreeMap<String, String>,
    #[serde(default)]
    allow: Vec<String>,
    #[serde(default)]
    deny_warnings: bool,
    cache_dir: Option<PathBuf>,
    options: Option<toml::Table>,
}

/// `pyproject.toml`, for its `[tool.naiad]` table.
#[derive(Deserialize)]
struct Pyproject {
    tool: Option<Tools>,
}

#[derive(Deserialize)]
struct Tools {
    naiad: Option<toml::Value>,
}

/// Resolved settings.
#[derive(Clone)]
pub struct Settings {
    /// The folder relative paths in the settings are relative to: the settings file's, or
    /// the folder the search started in.
    pub root: PathBuf,
    /// The settings file, if one was read.
    pub path: Option<PathBuf>,
    /// The checker (options and allowed codes).
    pub checker: Checker,
    /// Whether warnings fail the check.
    pub deny_warnings: bool,
    /// Where the check cache lives.
    pub cache_dir: PathBuf,
    include: Option<GlobSet>,
    exclude: GlobSet,
    extensions: BTreeMap<String, Format>,
}

impl Settings {
    /// Defaults, rooted at `root`.
    pub fn defaults(root: PathBuf) -> Self {
        Settings {
            cache_dir: root.join(".naiad_cache"),
            root,
            path: None,
            checker: Checker::default(),
            deny_warnings: false,
            include: None,
            exclude: GlobSet::empty(),
            extensions: BTreeMap::new(),
        }
    }

    /// The settings that apply in `dir`: the nearest `naiad.toml`, or `pyproject.toml` with a
    /// `[tool.naiad]` table, in `dir` or a folder above it; defaults when there is none.
    ///
    /// # Errors
    ///
    /// A message when a settings file does not read.
    pub fn discover(dir: &Path) -> Result<Self, String> {
        for folder in dir.ancestors() {
            let naiad = folder.join("naiad.toml");
            if naiad.is_file() {
                return Self::load(&naiad);
            }
            let pyproject = folder.join("pyproject.toml");
            if pyproject.is_file()
                && let Ok(text) = fs::read_to_string(&pyproject)
                && let Ok(Pyproject {
                    tool: Some(Tools { naiad: Some(_) }),
                }) = toml::from_str(&text)
            {
                return Self::load(&pyproject);
            }
        }
        Ok(Self::defaults(dir.to_path_buf()))
    }

    /// Reads a settings file: `pyproject.toml` (its `[tool.naiad]` table) or any other file
    /// as `naiad.toml`.
    ///
    /// # Errors
    ///
    /// A message when it does not read.
    pub fn load(path: &Path) -> Result<Self, String> {
        let fail = |e: &dyn std::fmt::Display| format!("{}: {e}", path.display());
        let text = fs::read_to_string(path).map_err(|e| fail(&e))?;
        let file: File = if path.file_name().is_some_and(|n| n == "pyproject.toml") {
            let py: Pyproject = toml::from_str(&text).map_err(|e| fail(&e))?;
            match py.tool.and_then(|t| t.naiad) {
                Some(table) => table.try_into().map_err(|e| fail(&e))?,
                None => File::default(),
            }
        } else {
            toml::from_str(&text).map_err(|e| fail(&e))?
        };
        let root = path
            .parent()
            .map_or_else(PathBuf::new, Path::to_path_buf)
            .canonicalize()
            .unwrap_or_else(|_| path.parent().unwrap_or(Path::new(".")).to_path_buf());
        let mut settings = Self::defaults(root);
        settings.path = Some(path.to_path_buf());
        settings.apply(file).map_err(|e| fail(&e))?;
        Ok(settings)
    }

    fn apply(&mut self, file: File) -> Result<(), String> {
        let globs = |patterns: &[String]| -> Result<GlobSet, String> {
            let mut b = GlobSetBuilder::new();
            for p in patterns {
                b.add(Glob::new(p).map_err(|e| format!("bad glob `{p}`: {e}"))?);
            }
            b.build().map_err(|e| e.to_string())
        };
        self.include = file.include.as_deref().map(globs).transpose()?;
        self.exclude = globs(&file.exclude)?;
        for (ext, name) in file.extensions {
            let format = Format::from_name(&name).ok_or_else(|| {
                format!(
                    "unknown format `{name}` for `.{ext}`; use one of {}",
                    format_names()
                )
            })?;
            self.extensions
                .insert(ext.trim_start_matches('.').to_ascii_lowercase(), format);
        }
        self.checker.allow = file.allow.into_iter().collect::<BTreeSet<_>>();
        self.deny_warnings = file.deny_warnings;
        if let Some(dir) = file.cache_dir {
            // A settings file comes with the repository: its cache stays inside the project.
            // (`--cache-dir` and `NAIAD_CACHE_DIR` are the user's and may point anywhere.)
            let resolved = normalize(&self.root.join(&dir));
            if !resolved.starts_with(normalize(&self.root)) {
                return Err(format!(
                    "cache-dir `{}` is outside the project ({}); use --cache-dir or \
                     NAIAD_CACHE_DIR for a cache elsewhere",
                    dir.display(),
                    self.root.display()
                ));
            }
            self.cache_dir = resolved;
        }
        if let Some(options) = file.options {
            let json = serde_json::to_value(options).map_err(|e| e.to_string())?;
            self.checker.options =
                Options::from_json_value(json).map_err(|e| format!("invalid options: {e}"))?;
        }
        Ok(())
    }

    /// The `extensions` map as text, for the cache key.
    pub fn extensions_key(&self) -> String {
        self.extensions
            .iter()
            .map(|(ext, f)| format!("{ext}={};", f.name()))
            .collect()
    }

    /// The format of a file by its extension, the settings' `extensions` first.
    pub fn format_of(&self, path: &Path) -> Option<Format> {
        let ext = path.extension()?.to_str()?.to_ascii_lowercase();
        self.extensions
            .get(&ext)
            .copied()
            .or_else(|| Format::of_extension(&ext))
    }

    /// Whether a file found while walking a folder is checked: it has a known format and
    /// passes `include` and `exclude`.
    pub fn walks(&self, path: &Path) -> bool {
        if self.format_of(path).is_none() {
            return false;
        }
        let relative = path.strip_prefix(&self.root).unwrap_or(path);
        self.include
            .as_ref()
            .is_none_or(|set| set.is_match(relative))
            && !self.exclude.is_match(relative)
    }
}

/// `path` with `.` and `..` resolved lexically (it may not exist yet); `..` above the root
/// stays at the root.
fn normalize(path: &Path) -> PathBuf {
    use std::path::Component;
    let mut out = PathBuf::new();
    for c in path.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => {
                if !out.pop() {
                    out.push(c);
                }
            }
            c => out.push(c),
        }
    }
    out
}

/// The format names, for messages.
pub fn format_names() -> String {
    Format::ALL
        .iter()
        .map(|f| format!("`{}`", f.name()))
        .collect::<Vec<_>>()
        .join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("naiad-settings-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("sub")).unwrap();
        dir.canonicalize().unwrap()
    }

    #[test]
    fn reads_naiad_toml_from_a_parent() {
        let dir = temp("toml");
        fs::write(
            dir.join("naiad.toml"),
            "exclude = [\"old/**\"]\nallow = [\"X\"]\ndeny-warnings = true\n\
             [extensions]\ntxt = \"rst\"\n[options]\ntheme = \"dark\"\n",
        )
        .unwrap();
        let s = Settings::discover(&dir.join("sub")).unwrap();
        assert_eq!(s.root, dir);
        assert!(s.deny_warnings);
        assert!(s.checker.allow.contains("X"));
        assert_eq!(s.format_of(Path::new("a.TXT")), Some(Format::Rst));
        assert!(s.walks(&dir.join("a.md")));
        assert!(!s.walks(&dir.join("old/a.md")));
        assert!(!s.walks(&dir.join("a.py")));
        assert_eq!(s.checker.options.theme, Some("dark".into()));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn reads_tool_naiad_from_pyproject_and_skips_others() {
        let dir = temp("py");
        fs::write(dir.join("pyproject.toml"), "[project]\nname = \"x\"\n").unwrap();
        fs::write(
            dir.join("sub/pyproject.toml"),
            "[tool.naiad]\ninclude = [\"docs/**\"]\n",
        )
        .unwrap();
        let s = Settings::discover(&dir.join("sub")).unwrap();
        assert_eq!(s.root, dir.join("sub"));
        assert!(s.walks(&dir.join("sub/docs/a.md")));
        assert!(!s.walks(&dir.join("sub/a.md")));
        // The parent's pyproject has no [tool.naiad]: defaults.
        assert!(Settings::discover(&dir).unwrap().path.is_none());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn keeps_the_cache_dir_inside_the_project() {
        let dir = temp("cache-dir");
        let read = |value: &str| {
            fs::write(dir.join("naiad.toml"), format!("cache-dir = {value:?}\n")).unwrap();
            Settings::discover(&dir)
        };
        assert_eq!(
            read("build/cache").unwrap().cache_dir,
            dir.join("build/cache")
        );
        assert_eq!(read("a/../b").unwrap().cache_dir, dir.join("b"));
        for outside in ["..", "../elsewhere", "a/../../x", "/tmp/naiad-cache"] {
            let e = read(outside).err().unwrap();
            assert!(e.contains("outside the project"), "{outside}: {e}");
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn reports_bad_settings() {
        let dir = temp("bad");
        fs::write(dir.join("naiad.toml"), "unknown = 1\n").unwrap();
        assert!(Settings::discover(&dir).err().unwrap().contains("unknown"));
        fs::write(dir.join("naiad.toml"), "[extensions]\ntxt = \"word\"\n").unwrap();
        assert!(Settings::discover(&dir).err().unwrap().contains("word"));
        fs::remove_dir_all(dir).unwrap();
    }
}
