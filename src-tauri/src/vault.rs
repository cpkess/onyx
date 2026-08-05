//! Vault management: the source of truth is a user-chosen folder of `.md` files.
//! Onyx-specific data lives in `<vault>/.onyx/`.

use notify::event::ModifyKind;
use notify::{EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use once_cell::sync::Lazy;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};

use crate::index;

/// Everything tied to the currently-open vault.
pub struct VaultCtx {
    pub root: PathBuf,
    pub conn: Connection,
}

/// Managed application state.
#[derive(Default)]
pub struct AppState {
    pub vault: Mutex<Option<VaultCtx>>,
    pub watcher: Mutex<Option<RecommendedWatcher>>,
}

#[derive(Debug, Serialize)]
pub struct TreeNode {
    pub name: String,
    /// Path relative to the vault root, using `/` separators.
    pub path: String,
    pub is_dir: bool,
    pub children: Vec<TreeNode>,
}

#[derive(Debug, Serialize)]
pub struct VaultInfo {
    pub root: String,
    pub name: String,
    pub tree: Vec<TreeNode>,
    pub note_count: usize,
}

#[derive(Serialize, Deserialize, Default)]
struct OnyxConfig {
    last_vault: Option<String>,
}

fn config_file(app: &AppHandle) -> Option<PathBuf> {
    let dir = app.path().app_config_dir().ok()?;
    let _ = std::fs::create_dir_all(&dir);
    Some(dir.join("onyx.json"))
}

pub fn load_last_vault(app: &AppHandle) -> Option<String> {
    let path = config_file(app)?;
    let data = std::fs::read_to_string(path).ok()?;
    let cfg: OnyxConfig = serde_json::from_str(&data).ok()?;
    cfg.last_vault
}

pub fn save_last_vault(app: &AppHandle, vault: &str) {
    if let Some(path) = config_file(app) {
        let cfg = OnyxConfig {
            last_vault: Some(vault.to_string()),
        };
        if let Ok(data) = serde_json::to_string_pretty(&cfg) {
            let _ = std::fs::write(path, data);
        }
    }
}

fn db_path(root: &Path) -> PathBuf {
    root.join(".onyx").join("onyx.db")
}

/// Recursively build the `.md` file tree, skipping hidden/`.onyx` entries.
pub fn build_tree(root: &Path) -> Vec<TreeNode> {
    build_tree_inner(root, root)
}

fn build_tree_inner(root: &Path, dir: &Path) -> Vec<TreeNode> {
    let mut nodes = Vec::new();
    let entries = match std::fs::read_dir(dir) {
        Ok(e) => e,
        Err(_) => return nodes,
    };
    let mut items: Vec<_> = entries.filter_map(|e| e.ok()).collect();
    items.sort_by_key(|e| e.file_name());

    for entry in items {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with('.') {
            continue;
        }
        let rel = path
            .strip_prefix(root)
            .map(|p| p.to_string_lossy().replace('\\', "/"))
            .unwrap_or_default();

        if path.is_dir() {
            let children = build_tree_inner(root, &path);
            nodes.push(TreeNode {
                name,
                path: rel,
                is_dir: true,
                children,
            });
        } else if path.extension().and_then(|e| e.to_str()) == Some("md") {
            nodes.push(TreeNode {
                name,
                path: rel,
                is_dir: false,
                children: vec![],
            });
        }
    }
    // Directories first, then files, both alphabetical.
    nodes.sort_by(|a, b| b.is_dir.cmp(&a.is_dir).then(a.name.cmp(&b.name)));
    nodes
}

/// Open a vault: build/refresh the index and start watching for changes.
pub fn open(app: &AppHandle, root_str: &str) -> Result<VaultInfo, String> {
    let root = PathBuf::from(root_str);
    if !root.is_dir() {
        return Err(format!("Not a directory: {}", root_str));
    }

    let mut conn = index::init_db(&db_path(&root)).map_err(|e| e.to_string())?;
    let note_count = index::reindex_all(&mut conn, &root).map_err(|e| e.to_string())?;

    let tree = build_tree(&root);
    let name = root
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| root_str.to_string());

    // Store the open vault.
    {
        let state = app.state::<AppState>();
        *state.vault.lock().unwrap() = Some(VaultCtx {
            root: root.clone(),
            conn,
        });
    }

    // Start watching the vault for external changes.
    match start_watcher(app, &root) {
        Ok(w) => {
            let state = app.state::<AppState>();
            *state.watcher.lock().unwrap() = Some(w);
        }
        Err(e) => eprintln!("Failed to start vault watcher: {e}"),
    }

    save_last_vault(app, root_str);

    // Allow the webview's asset protocol to read images from this vault.
    let _ = app.asset_protocol_scope().allow_directory(&root, true);

    Ok(VaultInfo {
        root: root_str.to_string(),
        name,
        tree,
        note_count,
    })
}

// ---- Self-write suppression ----
//
// Commands that write notes (`write_note`, `toggle_task`, …) already update the
// index incrementally for the note they touched. The write then lands in the FS
// watcher as an event, which would make the UI ask for a vault-wide reindex —
// so a single autosave costs a full rebuild. Recording our own writes lets the
// watcher drop that echo and react only to genuinely external edits.

/// Absolute path → when Onyx last wrote it.
static SELF_WRITES: Lazy<Mutex<HashMap<PathBuf, Instant>>> = Lazy::new(Default::default);

/// How long a recorded write suppresses watcher events for that path. Kept short:
/// an external edit arriving within this window of one of our own writes is
/// swallowed, and the next change to that file picks it up.
const SELF_WRITE_TTL: Duration = Duration::from_millis(1000);

/// Canonicalize so watcher paths (which the OS may report through symlinks, e.g.
/// `/private/var` vs `/var` on macOS) compare equal to the ones we record.
fn canonical(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

/// Record that Onyx itself just wrote `abs`, so the watcher ignores the echo.
pub fn note_self_write(abs: &Path) {
    let now = Instant::now();
    let mut map = SELF_WRITES.lock().unwrap();
    map.retain(|_, t| now.duration_since(*t) < SELF_WRITE_TTL);
    map.insert(canonical(abs), now);
}

/// Whether `abs` was written by Onyx within the TTL. Non-consuming: one write can
/// surface as several events (create + data + metadata), and all should be dropped.
fn is_self_write(abs: &Path) -> bool {
    let map = SELF_WRITES.lock().unwrap();
    map.get(&canonical(abs))
        .is_some_and(|t| t.elapsed() < SELF_WRITE_TTL)
}

/// Watch the vault directory; emit `vault-changed` to the UI on `.md` changes.
fn start_watcher(app: &AppHandle, root: &Path) -> notify::Result<RecommendedWatcher> {
    let app_handle = app.clone();
    let last_emit = Mutex::new(Instant::now() - Duration::from_secs(1));

    let mut watcher = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
        let Ok(event) = res else { return };
        // Ignore access/metadata-only events. Reading a file during reindex bumps
        // its access/inode-metadata time, which would otherwise re-trigger an
        // endless reindex → vault-changed loop.
        match event.kind {
            EventKind::Access(_) | EventKind::Modify(ModifyKind::Metadata(_)) => return,
            _ => {}
        }
        let relevant: Vec<_> = event
            .paths
            .iter()
            .filter(|p| {
                p.extension().and_then(|e| e.to_str()) == Some("md")
                    && !p.components().any(|c| c.as_os_str() == ".onyx")
            })
            .collect();
        if relevant.is_empty() {
            return;
        }
        // Drop the echo of our own writes — those notes are already indexed.
        // Only when every touched path is ours; a mixed event still needs a pass.
        if relevant.iter().all(|p| is_self_write(p)) {
            return;
        }
        // Coalesce bursts of FS events into at most one emit per 250ms.
        {
            let mut last = last_emit.lock().unwrap();
            if last.elapsed() < Duration::from_millis(250) {
                return;
            }
            *last = Instant::now();
        }
        let _ = app_handle.emit("vault-changed", ());
    })?;
    watcher.watch(root, RecursiveMode::Recursive)?;
    Ok(watcher)
}

/// Resolve a vault-relative path to an absolute path, guarding against escapes.
pub fn resolve(root: &Path, rel: &str) -> Result<PathBuf, String> {
    let rel = rel.trim_start_matches('/');
    let candidate = root.join(rel);
    // Prevent path traversal outside the vault.
    let normalized = normalize(&candidate);
    if !normalized.starts_with(root) {
        return Err("Path escapes the vault".into());
    }
    Ok(normalized)
}

/// Sanitize a vault-relative path for use as a filename, **preserving `/` as a
/// folder separator**. Each segment is trimmed and stripped of characters that
/// are awkward/illegal in filenames; empty and `.`/`..` segments are dropped
/// (path-traversal is additionally blocked by `resolve`). So `Daily/2026-07-10`
/// stays a nested path, while a stray `:` or `*` in a segment is removed.
pub fn sanitize_rel_path(rel: &str) -> String {
    rel.split('/')
        .map(|seg| {
            seg.chars()
                .filter(|c| !matches!(c, '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|'))
                .collect::<String>()
                .trim()
                .to_string()
        })
        .filter(|seg| !seg.is_empty() && seg != "." && seg != "..")
        .collect::<Vec<_>>()
        .join("/")
}

/// Whether `path` lands inside `root`. Lexical, like [`resolve`] — for paths that
/// were built by joining rather than resolved from a vault-relative string.
pub fn contains(root: &Path, path: &Path) -> bool {
    normalize(path).starts_with(root)
}

/// Lexical path normalization (no filesystem access; handles `..` and `.`).
fn normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            std::path::Component::ParentDir => {
                out.pop();
            }
            std::path::Component::CurDir => {}
            other => out.push(other.as_os_str()),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{contains, is_self_write, note_self_write, sanitize_rel_path};
    use std::path::Path;

    #[test]
    fn records_and_recognizes_our_own_writes() {
        // Backs the watcher's echo suppression: a note Onyx just wrote is
        // already indexed, so its FS event must not trigger a vault pass.
        let ours = Path::new("/tmp/onyx-self-write-test/note.md");
        assert!(!is_self_write(ours));
        note_self_write(ours);
        assert!(is_self_write(ours));
        // Still true on a second event for the same write (create + modify).
        assert!(is_self_write(ours));
        // An unrelated path is untouched.
        assert!(!is_self_write(Path::new("/tmp/onyx-self-write-test/other.md")));
    }

    #[test]
    fn contains_rejects_paths_that_climb_out() {
        let root = Path::new("/vault");
        assert!(contains(root, Path::new("/vault/notes/a.md")));
        assert!(contains(root, Path::new("/vault/notes/../a.md")));
        assert!(!contains(root, Path::new("/vault/../etc/passwd")));
        assert!(!contains(root, Path::new("/etc/passwd")));
        // Component-wise, so a sibling with a shared prefix does not pass.
        assert!(!contains(root, Path::new("/vault-other/a.md")));
    }

    #[test]
    fn preserves_folders() {
        assert_eq!(sanitize_rel_path("Daily/2026-07-10"), "Daily/2026-07-10");
        assert_eq!(sanitize_rel_path("A/B/C"), "A/B/C");
    }

    #[test]
    fn strips_illegal_chars_per_segment() {
        assert_eq!(sanitize_rel_path("Da:ily/2026*07?10"), "Daily/20260710");
        assert_eq!(sanitize_rel_path("na\\me"), "name");
    }

    #[test]
    fn drops_empty_and_traversal_segments() {
        assert_eq!(sanitize_rel_path("Daily//2026-07-10"), "Daily/2026-07-10");
        assert_eq!(sanitize_rel_path("../../etc/passwd"), "etc/passwd");
        assert_eq!(sanitize_rel_path("./Daily/./x"), "Daily/x");
        assert_eq!(sanitize_rel_path("  Daily / note "), "Daily/note");
    }
}
