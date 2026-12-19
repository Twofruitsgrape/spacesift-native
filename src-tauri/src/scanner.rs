use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant, UNIX_EPOCH};

use once_cell::sync::Lazy;
use rayon::prelude::*;
use sysinfo::Disks;
use tauri::{AppHandle, Emitter};

use crate::extractors::category_for_ext;
use crate::models::{CategoryStat, DriveInfo, ExtStat, FileNode, ScanProgressEvent, ScanResult};

pub static SCAN_CANCEL: Lazy<AtomicBool> = Lazy::new(|| AtomicBool::new(false));
pub static SCAN_ACTIVE: Lazy<Mutex<bool>> = Lazy::new(|| Mutex::new(false));

const NO_EXT_LABEL: &str = "(无后缀)";
const SNAPSHOT_INTERVAL_MS: u64 = 150;
const LIVE_TREE_MAX_DEPTH: usize = 5;
const LIVE_TREE_MAX_CHILDREN: usize = 64;

pub fn list_drives() -> Vec<DriveInfo> {
    let disks = Disks::new_with_refreshed_list();
    let mut out = Vec::new();
    for d in disks.list() {
        let total = d.total_space();
        let avail = d.available_space();
        let used = total.saturating_sub(avail);
        let mount = d.mount_point().to_string_lossy().to_string();
        let label = d.name().to_string_lossy().trim().to_string();
        let name = if label.is_empty() {
            format!("Local Disk ({})", mount.trim_end_matches('\\'))
        } else {
            format!("{} ({})", label, mount.trim_end_matches('\\'))
        };
        out.push(DriveInfo {
            name,
            mount_point: mount,
            total_bytes: total,
            used_bytes: used,
            available_bytes: avail,
            file_system: d.file_system().to_string_lossy().to_string(),
        });
    }
    out.sort_by(|a, b| a.mount_point.cmp(&b.mount_point));
    out
}

pub fn norm_root(raw: &str) -> String {
    let mut s = raw.trim().replace('/', "\\");
    while s.len() > 3 && s.ends_with('\\') {
        s.pop();
    }
    if s.len() == 2 && s.as_bytes()[1] == b':' {
        s.push('\\');
    }
    if s.len() >= 2 && s.as_bytes()[1] == b':' {
        let first = s.chars().next().unwrap().to_ascii_uppercase();
        s = format!("{}{}", first, &s[1..]);
    }
    s
}

pub fn cancel_scan() {
    SCAN_CANCEL.store(true, Ordering::SeqCst);
}

#[inline]
fn mtime_secs(meta: &std::fs::Metadata) -> i64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

#[inline]
fn should_skip_dir(name: &str) -> bool {
    let low = name.to_ascii_lowercase();
    matches!(
        low.as_str(),
        "$recycle.bin" | "system volume information" | "$windows.~bt" | "$windows.~ws"
    )
}

#[inline]
fn norm_ext(path: &Path) -> String {
    path.extension()
        .map(|x| format!(".{}", x.to_string_lossy().to_ascii_lowercase()))
        .unwrap_or_else(|| NO_EXT_LABEL.to_string())
}

/// Mutable live tree node updated incrementally during SpaceSniffer-style scanning
struct LiveNode {
    name: String,
    path: String,
    size: u64,
    is_dir: bool,
    ext: String,
    modified: i64,
    file_count: u64,
    children: Vec<LiveNode>,
    child_index: HashMap<String, usize>,
}

impl LiveNode {
    fn new_dir(name: String, path: String) -> Self {
        Self {
            name,
            path,
            size: 0,
            is_dir: true,
            ext: String::new(),
            modified: 0,
            file_count: 0,
            children: Vec::new(),
            child_index: HashMap::new(),
        }
    }

    fn ensure_dir(&mut self, name: &str, full_path: &str) -> usize {
        if let Some(&idx) = self.child_index.get(name) {
            return idx;
        }
        let idx = self.children.len();
        self.children
            .push(LiveNode::new_dir(name.to_string(), full_path.to_string()));
        self.child_index.insert(name.to_string(), idx);
        idx
    }

    fn add_file(&mut self, name: String, path: String, size: u64, ext: String, modified: i64) {
        self.size += size;
        self.file_count += 1;
        // Keep only largest/meaningful files in-memory per directory to bound RAM on massive drives
        if self.children.len() < 120 {
            let idx = self.children.len();
            self.child_index.insert(name.clone(), idx);
            self.children.push(LiveNode {
                name,
                path,
                size,
                is_dir: false,
                ext,
                modified,
                file_count: 1,
                children: Vec::new(),
                child_index: HashMap::new(),
            });
        } else if let Some((min_idx, min_sz)) = self
            .children
            .iter()
            .enumerate()
            .filter(|(_, c)| !c.is_dir)
            .map(|(i, c)| (i, c.size))
            .min_by_key(|&(_, s)| s)
        {
            if size > min_sz {
                let old_name = self.children[min_idx].name.clone();
                self.child_index.remove(&old_name);
                self.child_index.insert(name.clone(), min_idx);
                self.children[min_idx] = LiveNode {
                    name,
                    path,
                    size,
                    is_dir: false,
                    ext,
                    modified,
                    file_count: 1,
                    children: Vec::new(),
                    child_index: HashMap::new(),
                };
            }
        }
    }

    fn snapshot(&self, depth: usize, max_depth: usize, max_children: usize) -> FileNode {
        let mut kids: Vec<&LiveNode> = if depth < max_depth {
            self.children.iter().filter(|c| c.size > 0 || c.is_dir).collect()
        } else {
            Vec::new()
        };
        kids.sort_by(|a, b| b.size.cmp(&a.size));
        if kids.len() > max_children {
            kids.truncate(max_children);
        }
        let children = kids
            .into_iter()
            .map(|c| c.snapshot(depth + 1, max_depth, (max_children * 3 / 4).max(16)))
            .collect();

        FileNode {
            name: self.name.clone(),
            path: self.path.clone(),
            size: self.size,
            is_dir: self.is_dir,
            ext: self.ext.clone(),
            modified: self.modified,
            file_count: self.file_count,
            children,
        }
    }
}

struct LiveScanState {
    root_node: LiveNode,
    total_files: u64,
    total_dirs: u64,
    ext_map: HashMap<String, (u64, u64)>,
    cat_map: HashMap<&'static str, (u64, u64)>,
    active_dirs: HashSet<String>,
    current_path: String,
    last_emit: Instant,
    start: Instant,
}

impl LiveScanState {
    fn to_event(&self, root: &str, done: bool, cancelled: bool, error: Option<String>) -> ScanProgressEvent {
        let elapsed_ms = self.start.elapsed().as_millis() as u64;
        let files_per_sec = if elapsed_ms > 0 {
            self.total_files.saturating_mul(1000) / elapsed_ms
        } else {
            self.total_files
        };

        let mut ext_stats: Vec<ExtStat> = self
            .ext_map
            .iter()
            .map(|(ext, &(size, count))| ExtStat {
                ext: ext.clone(),
                size,
                count,
            })
            .collect();
        ext_stats.sort_by(|a, b| b.size.cmp(&a.size).then_with(|| b.count.cmp(&a.count)));

        let mut category_stats: Vec<CategoryStat> = self
            .cat_map
            .iter()
            .map(|(&cat, &(size, count))| CategoryStat {
                category: cat.to_string(),
                size,
                count,
            })
            .collect();
        category_stats.sort_by(|a, b| b.size.cmp(&a.size));

        ScanProgressEvent {
            done,
            cancelled,
            root: root.to_string(),
            total_size: self.root_node.size,
            total_files: self.total_files,
            total_dirs: self.total_dirs,
            elapsed_ms,
            files_per_sec,
            current_path: self.current_path.clone(),
            active_dirs: if done {
                Vec::new()
            } else {
                self.active_dirs.iter().take(12).cloned().collect()
            },
            tree: self
                .root_node
                .snapshot(0, LIVE_TREE_MAX_DEPTH, LIVE_TREE_MAX_CHILDREN),
            ext_stats,
            category_stats,
            error,
        }
    }
}

fn insert_file_along_chain(
    root: &mut LiveNode,
    rel_dirs: &[String],
    file_name: String,
    full_path: String,
    size: u64,
    ext: String,
    modified: i64,
) {
    let mut cur = root;
    cur.size += size;
    cur.file_count += 1;
    let mut built_path = cur.path.clone();

    for (depth, dname) in rel_dirs.iter().enumerate() {
        if !built_path.ends_with('\\') {
            built_path.push('\\');
        }
        built_path.push_str(dname);
        if depth >= LIVE_TREE_MAX_DEPTH {
            return;
        }
        let idx = cur.ensure_dir(dname, &built_path);
        cur = &mut cur.children[idx];
        cur.size += size;
        cur.file_count += 1;
    }

    if rel_dirs.len() < LIVE_TREE_MAX_DEPTH {
        cur.add_file(file_name, full_path, size, ext, modified);
        // undo double count since add_file also increments size & file_count on `cur`
        cur.size = cur.size.saturating_sub(size);
        cur.file_count = cur.file_count.saturating_sub(1);
    }
}

/// Start a SpaceSniffer-style streaming scan emitting `scan-progress` events every ~150ms.
pub fn start_scan_stream(app: AppHandle, raw_root: String) -> Result<(), String> {
    let root = norm_root(&raw_root);
    let path = Path::new(&root);
    if !path.exists() {
        return Err(format!("路径不存在: {}", root));
    }

    // Cancel any previous scan and reset cancel flag
    SCAN_CANCEL.store(true, Ordering::SeqCst);
    std::thread::sleep(Duration::from_millis(20));
    SCAN_CANCEL.store(false, Ordering::SeqCst);
    if let Ok(mut active) = SCAN_ACTIVE.lock() {
        *active = true;
    }

    std::thread::spawn(move || {
        let root_name = Path::new(&root)
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| root.clone());

        let mut state = LiveScanState {
            root_node: LiveNode::new_dir(root_name, root.clone()),
            total_files: 0,
            total_dirs: 0,
            ext_map: HashMap::new(),
            cat_map: HashMap::new(),
            active_dirs: HashSet::new(),
            current_path: root.clone(),
            last_emit: Instant::now() - Duration::from_millis(SNAPSHOT_INTERVAL_MS),
            start: Instant::now(),
        };

        // Emit immediate initial frame so UI shows live HUD right away
        let _ = app.emit("scan-progress", state.to_event(&root, false, false, None));

        // Iterative DFS stack so active ancestor dirs are crystal clear and stack never overflows
        let mut stack: Vec<(std::path::PathBuf, Vec<String>)> = vec![(std::path::PathBuf::from(&root), Vec::new())];
        let mut cancelled = false;

        while let Some((dir_path, rel_dirs)) = stack.pop() {
            if SCAN_CANCEL.load(Ordering::Relaxed) {
                cancelled = true;
                break;
            }
            let dir_str = dir_path.to_string_lossy().to_string();
            state.current_path = dir_str.clone();
            state.active_dirs.clear();
            state.active_dirs.insert(dir_str.clone());
            // Mark ancestor dir path so top-level folder tile pulses too
            let mut anc = root.clone();
            for d in rel_dirs.iter().take(2) {
                if !anc.ends_with('\\') {
                    anc.push('\\');
                }
                anc.push_str(d);
                state.active_dirs.insert(anc.clone());
            }

            if let Ok(rd) = std::fs::read_dir(&dir_path) {
                for entry in rd.flatten() {
                    if SCAN_CANCEL.load(Ordering::Relaxed) {
                        cancelled = true;
                        break;
                    }
                    let ep = entry.path();
                    let meta = match std::fs::symlink_metadata(&ep) {
                        Ok(m) => m,
                        Err(_) => continue,
                    };
                    if meta.file_type().is_symlink() {
                        continue;
                    }
                    let fname = entry.file_name().to_string_lossy().to_string();
                    if meta.is_dir() {
                        if should_skip_dir(&fname) {
                            continue;
                        }
                        state.total_dirs += 1;
                        let mut child_rel = rel_dirs.clone();
                        child_rel.push(fname);
                        stack.push((ep, child_rel));
                    } else {
                        let sz = meta.len();
                        let ext = norm_ext(&ep);
                        let cat = category_for_ext(&ext);
                        let mt = mtime_secs(&meta);

                        state.total_files += 1;
                        let ee = state.ext_map.entry(ext.clone()).or_insert((0, 0));
                        ee.0 += sz;
                        ee.1 += 1;
                        let ce = state.cat_map.entry(cat).or_insert((0, 0));
                        ce.0 += sz;
                        ce.1 += 1;

                        insert_file_along_chain(
                            &mut state.root_node,
                            &rel_dirs,
                            fname,
                            ep.to_string_lossy().to_string(),
                            sz,
                            ext,
                            mt,
                        );
                    }

                    if state.last_emit.elapsed().as_millis() as u64 >= SNAPSHOT_INTERVAL_MS {
                        let _ = app.emit("scan-progress", state.to_event(&root, false, false, None));
                        state.last_emit = Instant::now();
                    }
                }
            }

            if state.last_emit.elapsed().as_millis() as u64 >= SNAPSHOT_INTERVAL_MS {
                let _ = app.emit("scan-progress", state.to_event(&root, false, false, None));
                state.last_emit = Instant::now();
            }
        }

        let _ = app.emit("scan-progress", state.to_event(&root, true, cancelled, None));
        if let Ok(mut active) = SCAN_ACTIVE.lock() {
            *active = false;
        }
    });

    Ok(())
}

/// Keep synchronous scan_directory for compatibility / CLI usage
fn scan_dir_recursive(
    path: &Path,
    depth: usize,
    max_tree_depth: usize,
    max_children: usize,
    cats: &mut HashMap<&'static str, (u64, u64)>,
) -> (FileNode, u64, u64) {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| path.to_string_lossy().to_string());

    let mut total_size: u64 = 0;
    let mut total_files: u64 = 0;
    let mut total_dirs: u64 = 0;
    let mut children: Vec<FileNode> = Vec::new();

    let rd = match std::fs::read_dir(path) {
        Ok(r) => r,
        Err(_) => {
            return (
                FileNode {
                    name,
                    path: path.to_string_lossy().to_string(),
                    size: 0,
                    is_dir: true,
                    ext: String::new(),
                    modified: 0,
                    file_count: 0,
                    children: Vec::new(),
                },
                0,
                0,
            );
        }
    };

    let entries: Vec<_> = rd.flatten().collect();

    if depth == 0 && entries.len() > 2 {
        let results: Vec<(FileNode, u64, u64, HashMap<&'static str, (u64, u64)>)> = entries
            .par_iter()
            .filter_map(|e| {
                let p = e.path();
                let meta = std::fs::symlink_metadata(&p).ok()?;
                if meta.file_type().is_symlink() {
                    return None;
                }
                let mut local_cats = HashMap::new();
                if meta.is_dir() {
                    let fname = e.file_name().to_string_lossy().to_string();
                    if should_skip_dir(&fname) {
                        return None;
                    }
                    let (node, fcnt, dcnt) =
                        scan_dir_recursive(&p, depth + 1, max_tree_depth, max_children, &mut local_cats);
                    Some((node, fcnt, dcnt + 1, local_cats))
                } else {
                    let sz = meta.len();
                    let ext = norm_ext(&p);
                    let cat = category_for_ext(&ext);
                    let entry = local_cats.entry(cat).or_insert((0, 0));
                    entry.0 += sz;
                    entry.1 += 1;
                    Some((
                        FileNode {
                            name: e.file_name().to_string_lossy().to_string(),
                            path: p.to_string_lossy().to_string(),
                            size: sz,
                            is_dir: false,
                            ext,
                            modified: mtime_secs(&meta),
                            file_count: 1,
                            children: Vec::new(),
                        },
                        1,
                        0,
                        local_cats,
                    ))
                }
            })
            .collect();

        for (node, fcnt, dcnt, lcats) in results {
            total_size += node.size;
            total_files += fcnt;
            total_dirs += dcnt;
            for (k, (s, c)) in lcats {
                let e = cats.entry(k).or_insert((0, 0));
                e.0 += s;
                e.1 += c;
            }
            children.push(node);
        }
    } else {
        for e in entries {
            let p = e.path();
            let meta = match std::fs::symlink_metadata(&p) {
                Ok(m) => m,
                Err(_) => continue,
            };
            if meta.file_type().is_symlink() {
                continue;
            }
            if meta.is_dir() {
                let fname = e.file_name().to_string_lossy().to_string();
                if should_skip_dir(&fname) {
                    continue;
                }
                let (node, fcnt, dcnt) =
                    scan_dir_recursive(&p, depth + 1, max_tree_depth, max_children, cats);
                total_size += node.size;
                total_files += fcnt;
                total_dirs += dcnt + 1;
                if depth < max_tree_depth {
                    children.push(node);
                }
            } else {
                let sz = meta.len();
                let ext = norm_ext(&p);
                let cat = category_for_ext(&ext);
                let entry = cats.entry(cat).or_insert((0, 0));
                entry.0 += sz;
                entry.1 += 1;
                total_size += sz;
                total_files += 1;
                if depth < max_tree_depth {
                    children.push(FileNode {
                        name: e.file_name().to_string_lossy().to_string(),
                        path: p.to_string_lossy().to_string(),
                        size: sz,
                        is_dir: false,
                        ext,
                        modified: mtime_secs(&meta),
                        file_count: 1,
                        children: Vec::new(),
                    });
                }
            }
        }
    }

    children.sort_by(|a, b| b.size.cmp(&a.size));
    if children.len() > max_children {
        children.truncate(max_children);
    }

    (
        FileNode {
            name,
            path: path.to_string_lossy().to_string(),
            size: total_size,
            is_dir: true,
            ext: String::new(),
            modified: std::fs::metadata(path).map(|m| mtime_secs(&m)).unwrap_or(0),
            file_count: total_files,
            children,
        },
        total_files,
        total_dirs,
    )
}

pub fn scan_directory(raw_root: &str) -> Result<ScanResult, String> {
    let root = norm_root(raw_root);
    let path = Path::new(&root);
    if !path.exists() {
        return Err(format!("路径不存在: {}", root));
    }
    let start = Instant::now();
    let mut cats: HashMap<&'static str, (u64, u64)> = HashMap::new();
    let (tree, total_files, total_dirs) = scan_dir_recursive(path, 0, 5, 64, &mut cats);

    let mut category_stats: Vec<CategoryStat> = cats
        .into_iter()
        .map(|(cat, (size, count))| CategoryStat {
            category: cat.to_string(),
            size,
            count,
        })
        .collect();
    category_stats.sort_by(|a, b| b.size.cmp(&a.size));

    Ok(ScanResult {
        root,
        total_size: tree.size,
        total_files,
        total_dirs,
        elapsed_ms: start.elapsed().as_millis() as u64,
        tree,
        category_stats,
    })
}
