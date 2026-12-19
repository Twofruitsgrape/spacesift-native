use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{mpsc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use once_cell::sync::Lazy;
use rayon::prelude::*;
use rusqlite::{params, Connection};
use sha2::{Digest, Sha256};
use walkdir::WalkDir;

use crate::extractors::{
    self, category_for_ext, is_image_ocr, lower_ext, streams_large, supports_content,
    DEFAULT_SKIP_ABOVE, DEFAULT_STORE_CAP,
};
use crate::models::{
    AppSettings, BuildProgress, ExtStat, IndexInfo, PreviewResponse, RecentFile, SearchHit,
    SearchResponse,
};
use crate::runtime;
use crate::scanner::norm_root;

const EXTRACT_VERSION: i64 = 2;
const SETTINGS_FILE: &str = "settings.json";

pub static CANCEL_FLAG: Lazy<AtomicBool> = Lazy::new(|| AtomicBool::new(false));
pub static PROGRESS: Lazy<Mutex<BuildProgress>> = Lazy::new(|| {
    Mutex::new(BuildProgress {
        busy: false,
        cancelling: false,
        phase: "idle".into(),
        root: String::new(),
        seen: 0,
        done: 0,
        parsed: 0,
        skipped: 0,
        failed: 0,
        current_file: String::new(),
        files_per_sec: 0.0,
        eta_secs: None,
        recent_files: Vec::new(),
        elapsed_ms: 0,
        error: None,
        notice: None,
    })
});

/// Portable green data directory: `<exe_dir>\data` (falls back to %LOCALAPPDATA% only if read-only)
pub fn default_index_dir() -> PathBuf {
    runtime::portable_data_dir()
}

pub fn load_settings() -> AppSettings {
    let cfg_dir = default_index_dir();
    let path = cfg_dir.join(SETTINGS_FILE);
    if let Ok(raw) = std::fs::read_to_string(&path) {
        if let Ok(s) = serde_json::from_str::<AppSettings>(&raw) {
            return s;
        }
    }
    AppSettings {
        index_dir: cfg_dir.to_string_lossy().to_string(),
        ocr_images: false,
        ocr_scanned_pdf: true,
        max_ocr_pages: 120,
        max_file_mb: 256,
        store_cap_kb: 64,
        perf_mode: "balanced".to_string(),
    }
}

pub fn save_settings(s: &AppSettings) -> Result<(), String> {
    let cfg_dir = default_index_dir();
    std::fs::create_dir_all(&cfg_dir).map_err(|e| e.to_string())?;
    let target_dir = PathBuf::from(&s.index_dir);
    std::fs::create_dir_all(&target_dir).map_err(|e| format!("无法创建索引目录: {}", e))?;
    let json = serde_json::to_string_pretty(s).map_err(|e| e.to_string())?;
    std::fs::write(cfg_dir.join(SETTINGS_FILE), json).map_err(|e| e.to_string())
}

pub fn index_dir() -> PathBuf {
    let s = load_settings();
    let p = PathBuf::from(s.index_dir);
    let _ = std::fs::create_dir_all(&p);
    p
}

pub fn db_path_for(raw_root: &str) -> PathBuf {
    let root = norm_root(raw_root);
    let mut hasher = Sha256::new();
    hasher.update(root.to_lowercase().as_bytes());
    let hex_hash = hex::encode(hasher.finalize());
    let short = &hex_hash[..12];
    let slug: String = root
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect::<String>()
        .chars()
        .take(24)
        .collect();
    index_dir().join(format!("content_{}_{}.db", slug.trim_matches('_'), short))
}

fn open_db(path: &Path) -> Result<Connection, String> {
    let conn = Connection::open(path).map_err(|e| format!("打开索引库失败: {}", e))?;
    let _ = conn.busy_timeout(Duration::from_millis(8000));
    let _ = conn.pragma_update(None, "journal_mode", "WAL");
    let _ = conn.pragma_update(None, "synchronous", "NORMAL");
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS meta (key TEXT PRIMARY KEY, value TEXT);
         CREATE TABLE IF NOT EXISTS docs (
           id INTEGER PRIMARY KEY AUTOINCREMENT,
           path TEXT UNIQUE NOT NULL,
           name TEXT NOT NULL,
           ext TEXT NOT NULL,
           size INTEGER NOT NULL,
           mtime INTEGER NOT NULL,
           extractor TEXT NOT NULL,
           text_len INTEGER NOT NULL,
           text TEXT NOT NULL
         );
         CREATE VIRTUAL TABLE IF NOT EXISTS docs_fts USING fts5(
           name,
           body,
           tokenize='unicode61 remove_diacritics 0'
         );",
    )
    .map_err(|e| format!("初始化索引表失败: {}", e))?;
    Ok(conn)
}

#[inline]
fn is_cjk(c: char) -> bool {
    ('\u{4E00}'..='\u{9FFF}').contains(&c)
        || ('\u{3400}'..='\u{4DBF}').contains(&c)
        || ('\u{3040}'..='\u{30FF}').contains(&c)
        || ('\u{AC00}'..='\u{D7AF}').contains(&c)
}

/// Convert text into CJK-bigram + alphanumeric tokens so SQLite FTS5 `unicode61`
/// gives instant, accurate Chinese & English substring-like full-text search.
pub fn tokenize_for_fts(text: &str) -> String {
    let mut out = String::with_capacity(text.len() * 2);
    let mut cjk_buf: Vec<char> = Vec::new();
    let mut word_buf = String::new();

    let flush_cjk = |buf: &mut Vec<char>, out: &mut String| {
        if buf.len() == 1 {
            out.push(buf[0]);
            out.push(' ');
        } else if buf.len() >= 2 {
            for w in buf.windows(2) {
                out.push(w[0]);
                out.push(w[1]);
                out.push(' ');
            }
        }
        buf.clear();
    };
    let flush_word = |wb: &mut String, out: &mut String| {
        if !wb.is_empty() {
            out.push_str(wb);
            out.push(' ');
            wb.clear();
        }
    };

    for ch in text.chars() {
        if is_cjk(ch) {
            flush_word(&mut word_buf, &mut out);
            cjk_buf.push(ch);
        } else if ch.is_alphanumeric() || ch == '_' {
            flush_cjk(&mut cjk_buf, &mut out);
            for lc in ch.to_lowercase() {
                word_buf.push(lc);
            }
        } else {
            flush_cjk(&mut cjk_buf, &mut out);
            flush_word(&mut word_buf, &mut out);
        }
    }
    flush_cjk(&mut cjk_buf, &mut out);
    flush_word(&mut word_buf, &mut out);
    out
}

pub fn list_indexes() -> Vec<IndexInfo> {
    let dir = index_dir();
    let mut out = Vec::new();
    let rd = match std::fs::read_dir(&dir) {
        Ok(r) => r,
        Err(_) => return out,
    };
    for e in rd.flatten() {
        let p = e.path();
        let name = e.file_name().to_string_lossy().to_string();
        if !name.starts_with("content_") || !name.ends_with(".db") {
            continue;
        }
        let bytes = std::fs::metadata(&p).map(|m| m.len()).unwrap_or(0);
        let Ok(conn) = Connection::open(&p) else {
            continue;
        };
        let get_meta = |k: &str| -> String {
            conn.query_row(
                "SELECT value FROM meta WHERE key=?1",
                params![k],
                |r| r.get::<_, String>(0),
            )
            .unwrap_or_default()
        };
        let root = get_meta("root");
        if root.is_empty() {
            continue;
        }
        let built_at = get_meta("built_at").parse::<i64>().unwrap_or(0);
        let partial = get_meta("partial") == "1";
        let ext_ver = get_meta("extract_version").parse::<i64>().unwrap_or(0);
        let docs: i64 = conn
            .query_row("SELECT COUNT(*) FROM docs WHERE text_len > 0", [], |r| r.get(0))
            .unwrap_or(0);
        let empty_docs: i64 = conn
            .query_row("SELECT COUNT(*) FROM docs WHERE text_len = 0", [], |r| r.get(0))
            .unwrap_or(0);
        out.push(IndexInfo {
            root,
            db_path: p.to_string_lossy().to_string(),
            docs,
            empty_docs,
            bytes,
            built_at,
            partial,
            stale: ext_ver != EXTRACT_VERSION,
        });
    }
    out.sort_by(|a, b| b.built_at.cmp(&a.built_at));
    out
}

pub fn list_all_index_extensions() -> Vec<ExtStat> {
    let indexes = list_indexes();
    let mut map: HashMap<String, (u64, u64)> = HashMap::new();
    for idx in indexes {
        let Ok(conn) = Connection::open(&idx.db_path) else {
            continue;
        };
        if let Ok(mut stmt) = conn.prepare(
            "SELECT lower(ext), COALESCE(SUM(size), 0), COUNT(*) FROM docs GROUP BY lower(ext)",
        ) {
            if let Ok(rows) = stmt.query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, i64>(1)?.max(0) as u64,
                    r.get::<_, i64>(2)?.max(0) as u64,
                ))
            }) {
                for (ext, sz, cnt) in rows.flatten() {
                    let key = if ext.is_empty() {
                        "(无后缀)".to_string()
                    } else {
                        ext
                    };
                    let e = map.entry(key).or_insert((0, 0));
                    e.0 += sz;
                    e.1 += cnt;
                }
            }
        };
    }
    let mut out: Vec<ExtStat> = map
        .into_iter()
        .map(|(ext, (size, count))| ExtStat { ext, size, count })
        .collect();
    out.sort_by(|a, b| b.size.cmp(&a.size).then_with(|| b.count.cmp(&a.count)));
    out
}

pub fn find_covering_index(raw_root: &str) -> Option<IndexInfo> {
    let target = norm_root(raw_root).to_lowercase();
    let indexes = list_indexes();
    // Exact match first
    if let Some(exact) = indexes.iter().find(|i| norm_root(&i.root).to_lowercase() == target) {
        return Some(exact.clone());
    }
    // Nearest ancestor covering the folder
    indexes
        .into_iter()
        .filter(|i| {
            let r = norm_root(&i.root).to_lowercase();
            let prefix = if r.ends_with('\\') {
                r
            } else {
                format!("{}\\", r)
            };
            target.starts_with(&prefix)
        })
        .max_by_key(|i| i.root.len())
}

pub fn delete_index_file(db_path: &str) -> Result<(), String> {
    let p = Path::new(db_path);
    for suffix in ["", "-wal", "-shm"] {
        let candidate = PathBuf::from(format!("{}{}", p.to_string_lossy(), suffix));
        if candidate.exists() {
            std::fs::remove_file(&candidate).map_err(|e| format!("删除失败: {}", e))?;
        }
    }
    Ok(())
}

pub fn get_progress() -> BuildProgress {
    PROGRESS.lock().map(|p| p.clone()).unwrap_or_else(|_| BuildProgress {
        busy: false,
        cancelling: false,
        phase: "idle".into(),
        root: String::new(),
        seen: 0,
        done: 0,
        parsed: 0,
        skipped: 0,
        failed: 0,
        current_file: String::new(),
        files_per_sec: 0.0,
        eta_secs: None,
        recent_files: Vec::new(),
        elapsed_ms: 0,
        error: None,
        notice: None,
    })
}

pub fn cancel_build() {
    CANCEL_FLAG.store(true, Ordering::SeqCst);
    if let Ok(mut p) = PROGRESS.lock() {
        if p.busy {
            p.cancelling = true;
        }
    }
}

pub fn start_build_async(raw_root: String) -> Result<(), String> {
    {
        let mut p = PROGRESS.lock().map_err(|_| "锁异常".to_string())?;
        if p.busy {
            return Err("已有索引任务正在运行".into());
        }
        p.busy = true;
        p.cancelling = false;
        p.phase = "counting".into();
        p.root = norm_root(&raw_root);
        p.seen = 0;
        p.done = 0;
        p.parsed = 0;
        p.skipped = 0;
        p.failed = 0;
        p.current_file.clear();
        p.files_per_sec = 0.0;
        p.eta_secs = None;
        p.recent_files.clear();
        p.elapsed_ms = 0;
        p.error = None;
        p.notice = None;
    }
    CANCEL_FLAG.store(false, Ordering::SeqCst);

    std::thread::spawn(move || {
        let root = norm_root(&raw_root);
        build_content_index(&root);
    });
    Ok(())
}

/// Priority bucket: index fast high-value docs BEFORE slow archives / external CLIs / OCR.
fn priority_bucket(ext: &str) -> u8 {
    match ext {
        ".txt" | ".md" | ".markdown" | ".pdf" | ".ofd" | ".docx" | ".docm" | ".dotx" | ".doc"
        | ".xlsx" | ".xlsm" | ".xlsb" | ".xls" | ".pptx" | ".pptm" | ".ppt" | ".wps" | ".et"
        | ".dps" | ".rtf" | ".dxf" | ".step" | ".stp" | ".csv" | ".tsv" | ".json" | ".xml"
        | ".eml" | ".msg" => 0,
        ".dwg" | ".zip" | ".tar" | ".tgz" | ".gz" | ".rar" | ".7z" | ".png" | ".jpg" | ".jpeg"
        | ".bmp" | ".tif" | ".tiff" | ".webp" => 2,
        _ => 1,
    }
}

fn worker_count(perf_mode: &str) -> usize {
    let cores = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4);
    match perf_mode {
        "eco" => (cores / 3).clamp(1, 2),
        "turbo" => (cores.saturating_sub(1)).clamp(2, 8),
        _ => (cores / 2).clamp(2, 4), // "balanced": keeps low/mid PCs silky smooth
    }
}

#[inline]
fn should_skip_index_dir(name: &str) -> bool {
    matches!(
        name,
        "$recycle.bin"
            | "system volume information"
            | "node_modules"
            | ".git"
            | "target"
            | ".venv"
            | "venv"
            | "__pycache__"
            | ".pytest_cache"
            | ".next"
            | ".nuxt"
            | "dist"
            | "build"
            | "obj"
            | "bin"
    )
}

struct ExtractedItem {
    pstr: String,
    name: String,
    ext: String,
    sz: u64,
    mtime: i64,
    extractor: &'static str,
    text: String,
    name_tok: String,
    body_tok: String,
}

fn build_content_index(root: &str) {
    let start = Instant::now();
    let settings = load_settings();
    let max_bytes = settings.max_file_mb.max(16) * 1024 * 1024;
    let store_cap = settings.store_cap_kb.max(16) * 1024;
    let ocr_images = settings.ocr_images;
    let n_workers = worker_count(&settings.perf_mode);
    let my_idx_dir = index_dir().to_string_lossy().to_lowercase();

    let db_path = db_path_for(root);
    let mut conn = match open_db(&db_path) {
        Ok(c) => c,
        Err(e) => {
            if let Ok(mut p) = PROGRESS.lock() {
                p.busy = false;
                p.cancelling = false;
                p.phase = "error".into();
                p.error = Some(e);
            }
            return;
        }
    };

    // Check extract version; if changed, rebuild cleanly
    let old_ver: i64 = conn
        .query_row(
            "SELECT value FROM meta WHERE key='extract_version'",
            [],
            |r| r.get::<_, String>(0),
        )
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    let mut existing: HashMap<String, (i64, u64, i64)> = HashMap::new();
    let mut rebuilt_notice = None;
    if old_ver != EXTRACT_VERSION {
        let _ = conn.execute_batch("DELETE FROM docs; DELETE FROM docs_fts;");
        if old_ver > 0 {
            rebuilt_notice = Some("抽取引擎已升级，已自动重建索引".to_string());
        }
    } else if let Ok(mut stmt) = conn.prepare("SELECT id, path, size, mtime FROM docs") {
        if let Ok(rows) = stmt.query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)? as u64,
                r.get::<_, i64>(3)?,
            ))
        }) {
            for row in rows.flatten() {
                existing.insert(row.1, (row.0, row.2, row.3));
            }
        }
    }

    // Pass 1: enumerate candidate files (cancellable)
    let mut candidates: Vec<(PathBuf, String, String, u64, i64)> = Vec::new();
    let mut live_paths: HashSet<String> = HashSet::new();
    let mut cancelled = false;

    for entry in WalkDir::new(root)
        .follow_links(false)
        .into_iter()
        .filter_entry(|e| {
            if !e.file_type().is_dir() {
                return true;
            }
            let n = e.file_name().to_string_lossy().to_ascii_lowercase();
            if should_skip_index_dir(&n) {
                return false;
            }
            let full = e.path().to_string_lossy().to_lowercase();
            !full.starts_with(&my_idx_dir)
        })
        .flatten()
    {
        if CANCEL_FLAG.load(Ordering::Relaxed) {
            cancelled = true;
            break;
        }
        if !entry.file_type().is_file() {
            continue;
        }
        let path = entry.path().to_path_buf();
        let ext = lower_ext(&path);
        if !supports_content(&ext) {
            continue;
        }
        if is_image_ocr(&ext) && !ocr_images {
            continue;
        }
        let meta = match entry.metadata() {
            Ok(m) => m,
            Err(_) => continue,
        };
        let sz = meta.len();
        if sz > max_bytes && !streams_large(&ext) && sz > DEFAULT_SKIP_ABOVE * 4 {
            continue;
        }
        let mtime = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        let pstr = path.to_string_lossy().to_string();
        live_paths.insert(pstr.clone());
        candidates.push((path, pstr, ext, sz, mtime));
    }

    let total = candidates.len();
    if let Ok(mut p) = PROGRESS.lock() {
        p.phase = if cancelled { "cancelled".into() } else { "extracting".into() };
        p.seen = total;
        p.notice = rebuilt_notice;
    }

    // Remove deleted files only if enumeration completed without cancel
    if !cancelled {
        let deleted_ids: Vec<(String, i64)> = existing
            .iter()
            .filter(|(p, _)| !live_paths.contains(*p))
            .map(|(p, (id, _, _))| (p.clone(), *id))
            .collect();
        if !deleted_ids.is_empty() {
            if let Ok(tx) = conn.transaction() {
                for (p, id) in &deleted_ids {
                    let _ = tx.execute("DELETE FROM docs WHERE id=?1", params![id]);
                    let _ = tx.execute("DELETE FROM docs_fts WHERE rowid=?1", params![id]);
                    existing.remove(p);
                }
                let _ = tx.commit();
            }
        }
    }

    // Split unchanged (incremental skip) vs work queue
    let mut skipped = 0usize;
    let mut to_extract = Vec::new();
    for item in candidates {
        if let Some(&(_, old_sz, old_mt)) = existing.get(&item.1) {
            if old_sz == item.3 && old_mt == item.4 {
                skipped += 1;
                continue;
            }
        }
        to_extract.push(item);
    }

    // Prioritize high-value fast docs first (smaller files earlier within each bucket)
    to_extract.sort_by_key(|item| (priority_bucket(&item.2), item.3));

    if let Ok(mut p) = PROGRESS.lock() {
        p.skipped = skipped;
        p.done = skipped;
        p.elapsed_ms = start.elapsed().as_millis() as u64;
    }

    let mut done = skipped;
    let mut parsed = 0usize;
    let mut failed = 0usize;
    let extract_start = Instant::now();

    if !cancelled && !to_extract.is_empty() {
        let work_len = to_extract.len();
        let next_idx = AtomicUsize::new(0);
        let (tx_chan, rx_chan) = mpsc::sync_channel::<ExtractedItem>(128);
        let work_ref = &to_extract;
        let cancel_ref = &*CANCEL_FLAG;

        std::thread::scope(|s| {
            // Spawn bounded worker threads (no blocking chunk barrier!)
            for _ in 0..n_workers {
                let tx_w = tx_chan.clone();
                let idx_ref = &next_idx;
                s.spawn(move || loop {
                    if cancel_ref.load(Ordering::Relaxed) {
                        break;
                    }
                    let i = idx_ref.fetch_add(1, Ordering::Relaxed);
                    if i >= work_len {
                        break;
                    }
                    let (path, pstr, ext, sz, mtime) = &work_ref[i];
                    let res = extractors::extract_file_cancellable(
                        path,
                        ext,
                        ocr_images,
                        store_cap,
                        Some(cancel_ref),
                    );
                    if res.extractor == "cancelled" || cancel_ref.load(Ordering::Relaxed) {
                        break;
                    }
                    let name = path
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_default();
                    let name_tok = tokenize_for_fts(&name);
                    let body_tok = tokenize_for_fts(&res.text);
                    if tx_w
                        .send(ExtractedItem {
                            pstr: pstr.clone(),
                            name,
                            ext: ext.clone(),
                            sz: *sz,
                            mtime: *mtime,
                            extractor: res.extractor,
                            text: res.text,
                            name_tok,
                            body_tok,
                        })
                        .is_err()
                    {
                        break;
                    }
                });
            }
            drop(tx_chan);

            // Single SQLite writer committing every 128 docs OR 600ms for smooth speed + crash safety
            let mut batch: Vec<ExtractedItem> = Vec::with_capacity(128);
            let mut last_flush = Instant::now();

            let flush_batch = |conn: &mut Connection,
                               existing: &mut HashMap<String, (i64, u64, i64)>,
                               batch: &mut Vec<ExtractedItem>,
                               done: &mut usize,
                               parsed: &mut usize,
                               failed: &mut usize| {
                if batch.is_empty() {
                    return;
                }
                if let Ok(tx) = conn.transaction() {
                    for it in batch.iter() {
                        if let Some(&(old_id, _, _)) = existing.get(&it.pstr) {
                            let _ = tx.execute("DELETE FROM docs_fts WHERE rowid=?1", params![old_id]);
                            let _ = tx.execute("DELETE FROM docs WHERE id=?1", params![old_id]);
                        }
                        let text_len = it.text.len() as i64;
                        if tx
                            .execute(
                                "INSERT INTO docs(path, name, ext, size, mtime, extractor, text_len, text)
                                 VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                                params![
                                    it.pstr,
                                    it.name,
                                    it.ext,
                                    it.sz as i64,
                                    it.mtime,
                                    it.extractor,
                                    text_len,
                                    it.text
                                ],
                            )
                            .is_ok()
                        {
                            let rowid = tx.last_insert_rowid();
                            let _ = tx.execute(
                                "INSERT INTO docs_fts(rowid, name, body) VALUES(?1, ?2, ?3)",
                                params![rowid, it.name_tok, it.body_tok],
                            );
                        }
                        *done += 1;
                        if text_len > 0 {
                            *parsed += 1;
                        } else {
                            *failed += 1;
                        }
                    }
                    let _ = tx.commit();
                }

                let processed_new = *parsed + *failed;
                let es = extract_start.elapsed().as_secs_f64();
                let fps = if es > 0.05 {
                    processed_new as f64 / es
                } else {
                    0.0
                };
                let remain = total.saturating_sub(*done);
                let eta = if fps > 0.2 {
                    Some((remain as f64 / fps).ceil() as u64)
                } else {
                    None
                };

                if let Ok(mut p) = PROGRESS.lock() {
                    p.done = *done;
                    p.parsed = *parsed;
                    p.failed = *failed;
                    p.files_per_sec = (fps * 10.0).round() / 10.0;
                    p.eta_secs = eta;
                    p.elapsed_ms = start.elapsed().as_millis() as u64;
                    if let Some(last) = batch.last() {
                        p.current_file = last.name.clone();
                    }
                    for it in batch.iter().rev().take(4) {
                        p.recent_files.insert(
                            0,
                            RecentFile {
                                name: it.name.clone(),
                                path: it.pstr.clone(),
                                size: it.sz,
                                ok: !it.text.is_empty(),
                                extractor: it.extractor.to_string(),
                            },
                        );
                    }
                    p.recent_files.truncate(8);
                }
                batch.clear();
            };

            loop {
                if CANCEL_FLAG.load(Ordering::Relaxed) {
                    cancelled = true;
                }
                match rx_chan.recv_timeout(Duration::from_millis(120)) {
                    Ok(item) => {
                        batch.push(item);
                        if batch.len() >= 128 || last_flush.elapsed() >= Duration::from_millis(600)
                        {
                            flush_batch(
                                &mut conn,
                                &mut existing,
                                &mut batch,
                                &mut done,
                                &mut parsed,
                                &mut failed,
                            );
                            last_flush = Instant::now();
                        }
                    }
                    Err(mpsc::RecvTimeoutError::Timeout) => {
                        if !batch.is_empty() {
                            flush_batch(
                                &mut conn,
                                &mut existing,
                                &mut batch,
                                &mut done,
                                &mut parsed,
                                &mut failed,
                            );
                            last_flush = Instant::now();
                        }
                        if CANCEL_FLAG.load(Ordering::Relaxed) {
                            cancelled = true;
                            break;
                        }
                    }
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                }
            }
            flush_batch(
                &mut conn,
                &mut existing,
                &mut batch,
                &mut done,
                &mut parsed,
                &mut failed,
            );
        });
    }

    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let _ = conn.execute(
        "INSERT OR REPLACE INTO meta(key, value) VALUES('root', ?1)",
        params![root],
    );
    let _ = conn.execute(
        "INSERT OR REPLACE INTO meta(key, value) VALUES('built_at', ?1)",
        params![now.to_string()],
    );
    let _ = conn.execute(
        "INSERT OR REPLACE INTO meta(key, value) VALUES('extract_version', ?1)",
        params![EXTRACT_VERSION.to_string()],
    );
    let _ = conn.execute(
        "INSERT OR REPLACE INTO meta(key, value) VALUES('partial', ?1)",
        params![if cancelled { "1" } else { "0" }],
    );

    if let Ok(mut p) = PROGRESS.lock() {
        p.busy = false;
        p.cancelling = false;
        p.phase = if cancelled {
            "cancelled".into()
        } else {
            "done".into()
        };
        p.done = done;
        p.parsed = parsed;
        p.skipped = skipped;
        p.failed = failed;
        p.eta_secs = None;
        p.elapsed_ms = start.elapsed().as_millis() as u64;
    }
}

struct ParsedQuery {
    terms: Vec<String>,
    exts: HashSet<String>,
}

fn parse_query(raw: &str) -> ParsedQuery {
    let mut terms = Vec::new();
    let mut exts = HashSet::new();
    for part in raw.split_whitespace() {
        let low = part.to_lowercase();
        if let Some(rest) = low.strip_prefix("ext:") {
            for e in rest.split(',') {
                let ee = e.trim().trim_start_matches('.');
                if !ee.is_empty() {
                    exts.insert(format!(".{}", ee));
                }
            }
        } else if !part.trim().is_empty() {
            terms.push(part.trim().to_string());
        }
    }
    ParsedQuery { terms, exts }
}

fn build_fts_match(terms: &[String]) -> Option<String> {
    if terms.is_empty() {
        return None;
    }
    let mut clauses = Vec::new();
    for t in terms {
        let tok = tokenize_for_fts(t);
        let pieces: Vec<&str> = tok.split_whitespace().collect();
        if pieces.is_empty() {
            continue;
        }
        let sub: Vec<String> = pieces
            .into_iter()
            .map(|p| format!("\"{}\"", p.replace('"', "\"\"")))
            .collect();
        if sub.len() == 1 {
            clauses.push(sub[0].clone());
        } else {
            clauses.push(format!("({})", sub.join(" AND ")));
        }
    }
    if clauses.is_empty() {
        None
    } else {
        Some(clauses.join(" AND "))
    }
}

fn make_snippet(text: &str, terms: &[String], max_chars: usize) -> String {
    if text.is_empty() {
        return String::new();
    }
    let flat = text.replace('\n', " ");
    let low = flat.to_lowercase();
    let mut first_byte = None;
    for t in terms {
        if let Some(idx) = low.find(&t.to_lowercase()) {
            first_byte = Some(match first_byte {
                Some(prev) if idx >= prev => prev,
                _ => idx,
            });
        }
    }
    let chars: Vec<char> = flat.chars().collect();
    let center_char = first_byte
        .map(|b| flat[..b.min(flat.len())].chars().count())
        .unwrap_or(0);
    let half_before = (max_chars / 3).min(40);
    let start = center_char.saturating_sub(half_before);
    let end = (start + max_chars).min(chars.len());
    let mut out = String::new();
    if start > 0 {
        out.push('…');
    }
    out.extend(&chars[start..end]);
    if end < chars.len() {
        out.push('…');
    }
    out
}

fn search_one_db(
    db_path: &Path,
    source_root: &str,
    parsed: &ParsedQuery,
    filter_prefix: Option<&str>,
    mode: &str,
    limit: usize,
) -> Vec<SearchHit> {
    let Ok(conn) = Connection::open(db_path) else {
        return Vec::new();
    };
    let mut hits = Vec::new();
    let fts_match = build_fts_match(&parsed.terms);
    let use_fts = mode == "content" && fts_match.is_some();

    let push_row = |path: String,
                    name: String,
                    ext: String,
                    size: i64,
                    mtime: i64,
                    extractor: String,
                    text: String,
                    score: f64,
                    hits: &mut Vec<SearchHit>| {
        if !parsed.exts.is_empty() {
            let ekey = if ext.is_empty() {
                "(无后缀)".to_string()
            } else {
                ext.to_lowercase()
            };
            if !parsed.exts.contains(&ekey) {
                return;
            }
        }
        if let Some(pref) = filter_prefix {
            let pnorm = path.to_lowercase();
            if !pnorm.starts_with(pref) {
                return;
            }
        }
        let dir = Path::new(&path)
            .parent()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_default();
        let snippet = make_snippet(&text, &parsed.terms, 140);
        hits.push(SearchHit {
            path,
            name,
            dir,
            category: category_for_ext(&ext).to_string(),
            ext,
            size: size.max(0) as u64,
            modified: mtime,
            snippet,
            score,
            source_root: source_root.to_string(),
            matched_by: mode.to_string(),
            extractor,
        });
    };

    if use_fts {
        let mq = fts_match.unwrap();
        let sql = "SELECT d.path, d.name, d.ext, d.size, d.mtime, d.extractor, d.text, bm25(docs_fts, 3.0, 1.0) AS rank
                   FROM docs_fts
                   JOIN docs d ON d.id = docs_fts.rowid
                   WHERE docs_fts MATCH ?1
                   ORDER BY rank ASC
                   LIMIT ?2";
        if let Ok(mut stmt) = conn.prepare(sql) {
            if let Ok(rows) = stmt.query_map(params![mq, (limit * 4) as i64], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, i64>(3)?,
                    r.get::<_, i64>(4)?,
                    r.get::<_, String>(5)?,
                    r.get::<_, String>(6)?,
                    -r.get::<_, f64>(7)?,
                ))
            }) {
                for row in rows.flatten() {
                    push_row(row.0, row.1, row.2, row.3, row.4, row.5, row.6, row.7, &mut hits);
                }
            }
        }
    }

    // Fallback for single-char CJK, ext-only browse, filename mode, or FTS misses
    if hits.is_empty() || mode == "name" {
        let mut where_parts = vec!["1=1".to_string()];
        let mut binds: Vec<String> = Vec::new();
        for t in &parsed.terms {
            let pat = format!("%{}%", t);
            if mode == "name" {
                where_parts.push("(d.name LIKE ? OR d.path LIKE ?)".to_string());
                binds.push(pat.clone());
                binds.push(pat);
            } else {
                where_parts.push("(d.name LIKE ? OR d.text LIKE ?)".to_string());
                binds.push(pat.clone());
                binds.push(pat);
            }
        }
        if !parsed.exts.is_empty() {
            let mut ext_clauses = Vec::new();
            for e in &parsed.exts {
                if e == "(无后缀)" {
                    ext_clauses.push("d.ext = ''".to_string());
                } else {
                    ext_clauses.push("lower(d.ext) = ?".to_string());
                    binds.push(e.to_lowercase());
                }
            }
            where_parts.push(format!("({})", ext_clauses.join(" OR ")));
        }
        if let Some(pref) = filter_prefix {
            where_parts.push("lower(d.path) LIKE ?".to_string());
            binds.push(format!("{}%", pref));
        }
        let order_sql = if parsed.terms.is_empty() && !parsed.exts.is_empty() {
            "ORDER BY d.size DESC"
        } else {
            "ORDER BY d.mtime DESC"
        };
        let sql = format!(
            "SELECT d.path, d.name, d.ext, d.size, d.mtime, d.extractor, d.text
             FROM docs d
             WHERE {}
             {}
             LIMIT {}",
            where_parts.join(" AND "),
            order_sql,
            limit * 3
        );
        if let Ok(mut stmt) = conn.prepare(&sql) {
            let params_refs: Vec<&dyn rusqlite::ToSql> =
                binds.iter().map(|s| s as &dyn rusqlite::ToSql).collect();
            if let Ok(rows) = stmt.query_map(params_refs.as_slice(), |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, i64>(3)?,
                    r.get::<_, i64>(4)?,
                    r.get::<_, String>(5)?,
                    r.get::<_, String>(6)?,
                ))
            }) {
                for row in rows.flatten() {
                    push_row(row.0, row.1, row.2, row.3, row.4, row.5, row.6, 1.0, &mut hits);
                }
            }
        }
    }

    hits.truncate(limit);
    hits
}

/// Fast filename search directly walking the current folder when no index exists yet
fn search_filesystem_names(raw_root: &str, parsed: &ParsedQuery, limit: usize) -> Vec<SearchHit> {
    let mut hits = Vec::new();
    for entry in WalkDir::new(raw_root)
        .follow_links(false)
        .into_iter()
        .filter_entry(|e| {
            let n = e.file_name().to_string_lossy().to_ascii_lowercase();
            !matches!(n.as_str(), "$recycle.bin" | "system volume information")
        })
        .flatten()
    {
        if !entry.file_type().is_file() {
            continue;
        }
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        let ext = lower_ext(path);
        let ext_key = if ext.is_empty() {
            "(无后缀)".to_string()
        } else {
            ext.clone()
        };
        if !parsed.exts.is_empty() && !parsed.exts.contains(&ext_key) {
            continue;
        }
        let name_low = name.to_lowercase();
        if !parsed.terms.iter().all(|t| name_low.contains(&t.to_lowercase())) {
            continue;
        }
        let meta = entry.metadata().ok();
        let size = meta.as_ref().map(|m| m.len()).unwrap_or(0);
        let modified = meta
            .as_ref()
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        let pstr = path.to_string_lossy().to_string();
        let dir = path
            .parent()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_default();
        hits.push(SearchHit {
            path: pstr,
            name,
            dir,
            category: category_for_ext(&ext).to_string(),
            ext,
            size,
            modified,
            snippet: String::new(),
            score: 1.0,
            source_root: raw_root.to_string(),
            matched_by: "name".into(),
            extractor: "fs".into(),
        });
        if hits.len() >= limit {
            break;
        }
    }
    hits
}

pub fn search(
    raw_root: &str,
    query: &str,
    mode: &str,
    scope: &str,
    ext_filter: Option<Vec<String>>,
    limit: usize,
) -> SearchResponse {
    let start = Instant::now();
    let root = norm_root(raw_root);
    let mut parsed = parse_query(query);
    if let Some(exts) = ext_filter {
        for e in exts {
            let ee = e.trim().to_lowercase();
            if !ee.is_empty() {
                if ee == "(无后缀)" {
                    parsed.exts.insert(ee);
                } else {
                    parsed
                        .exts
                        .insert(if ee.starts_with('.') { ee } else { format!(".{}", ee) });
                }
            }
        }
    }
    let lim = limit.clamp(1, 500);

    let mut covering_root = None;
    let mut notice = None;
    let mut hits: Vec<SearchHit>;

    if scope == "all" {
        let indexes = list_indexes();
        if indexes.is_empty() && mode == "content" {
            return SearchResponse {
                hits: Vec::new(),
                total_hits: 0,
                elapsed_ms: start.elapsed().as_millis() as u64,
                query: query.to_string(),
                mode: mode.to_string(),
                scope: scope.to_string(),
                covering_root: None,
                notice: Some(
                    "尚未建立任何内容索引，请先选择一个目录并点击「建立内容索引」。".into(),
                ),
            };
        }
        let multi: Vec<Vec<SearchHit>> = indexes
            .par_iter()
            .map(|idx| search_one_db(Path::new(&idx.db_path), &idx.root, &parsed, None, mode, lim))
            .collect();
        let mut seen = HashSet::new();
        hits = Vec::new();
        for batch in multi {
            for h in batch {
                if seen.insert(h.path.to_lowercase()) {
                    hits.push(h);
                }
            }
        }
        hits.sort_by(|a, b| {
            b.score
                .partial_cmp(&a.score)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        hits.truncate(lim);
    } else if let Some(idx) = find_covering_index(&root) {
        let prefix = if norm_root(&idx.root).to_lowercase() != root.to_lowercase() {
            let mut p = root.to_lowercase();
            if !p.ends_with('\\') {
                p.push('\\');
            }
            Some(p)
        } else {
            None
        };
        covering_root = Some(idx.root.clone());
        hits = search_one_db(
            Path::new(&idx.db_path),
            &idx.root,
            &parsed,
            prefix.as_deref(),
            mode,
            lim,
        );
        if mode == "name" && hits.is_empty() && !root.is_empty() {
            hits = search_filesystem_names(&root, &parsed, lim);
        }
    } else if mode == "name" || (parsed.terms.is_empty() && !parsed.exts.is_empty()) {
        if !root.is_empty() && Path::new(&root).exists() {
            hits = search_filesystem_names(&root, &parsed, lim);
            hits.sort_by(|a, b| b.size.cmp(&a.size));
        } else {
            hits = Vec::new();
        }
    } else {
        hits = Vec::new();
        notice =
            Some("当前目录尚未建立内容索引，点击「建立内容索引」即可检索文档内部文字。".into());
    }

    let total_hits = hits.len();
    SearchResponse {
        hits,
        total_hits,
        elapsed_ms: start.elapsed().as_millis() as u64,
        query: query.to_string(),
        mode: mode.to_string(),
        scope: scope.to_string(),
        covering_root,
        notice,
    }
}

pub fn preview_file(file_path: &str) -> PreviewResponse {
    let p = Path::new(file_path);
    let name = p
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| file_path.to_string());
    let ext = lower_ext(p);
    let category = category_for_ext(&ext).to_string();
    let meta = std::fs::metadata(p).ok();
    let size = meta.as_ref().map(|m| m.len()).unwrap_or(0);
    let modified = meta
        .as_ref()
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);

    // 1. Try reading full stored text from covering index DB first (instant!)
    if let Some(parent) = p.parent() {
        if let Some(idx) = find_covering_index(&parent.to_string_lossy()) {
            if let Ok(conn) = Connection::open(&idx.db_path) {
                if let Ok((text, extractor)) = conn.query_row(
                    "SELECT text, extractor FROM docs WHERE lower(path)=lower(?1)",
                    params![file_path],
                    |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
                ) {
                    if !text.is_empty() {
                        return PreviewResponse {
                            path: file_path.to_string(),
                            name,
                            ext,
                            category,
                            size,
                            modified,
                            truncated: text.len() >= DEFAULT_STORE_CAP,
                            text,
                            extractor,
                            indexed: true,
                            error: None,
                        };
                    }
                }
            }
        }
    }

    // 2. Fallback: extract directly on demand
    if !p.exists() {
        return PreviewResponse {
            path: file_path.to_string(),
            name,
            ext,
            category,
            size,
            modified,
            text: String::new(),
            truncated: false,
            extractor: "missing".into(),
            indexed: false,
            error: Some("文件不存在或已被移动".into()),
        };
    }

    let settings = load_settings();
    let res = extractors::extract_file(p, &ext, settings.ocr_images, 64 * 1024);
    let truncated = res.text.len() >= 64 * 1024;
    PreviewResponse {
        path: file_path.to_string(),
        name,
        ext,
        category,
        size,
        modified,
        text: res.text,
        truncated,
        extractor: res.extractor.to_string(),
        indexed: false,
        error: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn make_zip_file(path: &Path, entries: &[(&str, &[u8])]) {
        let f = std::fs::File::create(path).unwrap();
        let mut z = zip::ZipWriter::new(f);
        let opts = zip::write::SimpleFileOptions::default();
        for (name, content) in entries {
            z.start_file(*name, opts).unwrap();
            z.write_all(content).unwrap();
        }
        z.finish().unwrap();
    }

    #[test]
    fn fts_cjk_english_roundtrip() {
        let tok = tokenize_for_fts("法兰盘装配体 heat exchanger M8x20");
        assert!(tok.contains("法兰"));
        assert!(tok.contains("兰盘"));
        assert!(tok.contains("heat"));
        assert!(tok.contains("exchanger"));
        assert!(tok.contains("m8x20"));

        let mq = build_fts_match(&["法兰盘".to_string(), "exchanger".to_string()]).unwrap();
        assert!(mq.contains("\"法兰\""));
        assert!(mq.contains("\"exchanger\""));
    }

    #[test]
    fn full_cross_dir_multi_format_regression() {
        let base = std::env::temp_dir().join(format!("ss_full_reg_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let dir_a = base.join("测试项目 甲");
        let sub_a = dir_a.join("子目录 报告");
        let dir_b = base.join("工程图纸 乙");
        std::fs::create_dir_all(&sub_a).unwrap();
        std::fs::create_dir_all(&dir_b).unwrap();

        // Folder A: multi-format corpus
        std::fs::write(dir_a.join("notes.txt"), "耐高温法兰盘密封设计 thermal barrier").unwrap();
        let (gbk_bytes, _, _) = encoding_rs::GB18030.encode("GBK编码散热器分析报告");
        std::fs::write(dir_a.join("gbk_doc.txt"), gbk_bytes).unwrap();
        // UTF-16LE with BOM
        let mut u16le = vec![0xFFu8, 0xFEu8];
        for c in "UTF16编码换热器参数".encode_utf16() {
            u16le.extend_from_slice(&c.to_le_bytes());
        }
        std::fs::write(dir_a.join("utf16.txt"), u16le).unwrap();
        std::fs::write(
            dir_a.join("flange.dxf"),
            "0\nTEXT\n10\n123.456\n20\n789.012\n1\n螺栓规格M8不锈钢\n0\nENDSEC\n",
        )
        .unwrap();
        std::fs::write(
            dir_a.join("part.step"),
            "#10=PRODUCT('\\X2\\6CD5517076D8\\X0\\','flange_v2','',(#1));",
        )
        .unwrap();
        std::fs::write(
            dir_a.join("memo.rtf"),
            "{\\rtf1\\ansi{\\fonttbl}Turbine cooling manifold report}",
        )
        .unwrap();
        std::fs::write(
            dir_a.join("mail.eml"),
            "Subject: Cooling Review\r\nFrom: a@example.com\r\nContent-Type: text/plain; charset=utf-8\r\n\r\n检查涡轮叶片冷却通道",
        )
        .unwrap();
        make_zip_file(
            &dir_a.join("bundle.zip"),
            &[("inner_spec.md", "压缩包内部关键词：离心泵叶轮".as_bytes())],
        );
        make_zip_file(
            &dir_a.join("sample.docx"),
            &[(
                "word/document.xml",
                r#"<?xml version="1.0"?><w:document><w:body><w:p><w:r><w:t>Word正文测试：齿轮箱强度校核</w:t></w:r></w:p></w:body></w:document>"#.as_bytes(),
            )],
        );
        make_zip_file(
            &dir_a.join("sim.mph"),
            &[
                ("smodel.json", r#"{"label":"烟气湍流模型","physics":"k-epsilon"}"#.as_bytes()),
                ("dmodel.xml", r#"<model><param name="inlet_temp" description="入口温度参数"/></model>"#.as_bytes()),
            ],
        );
        make_zip_file(
            &dir_a.join("invoice.ofd"),
            &[(
                "Doc_0/Pages/Page_0/Content.xml",
                r#"<ofd:Page><ofd:TextCode>电子发票专用章：阀门采购合同</ofd:TextCode></ofd:Page>"#.as_bytes(),
            )],
        );
        // Nested subfolder inside A
        std::fs::write(sub_a.join("sub_note.md"), "子目录独家关键词：陶瓷轴承验证").unwrap();

        // Folder B: completely separate directory (must stay isolated in current-dir mode)
        std::fs::write(dir_b.join("b_only.txt"), "乙目录专属：高压泵叶轮测试").unwrap();
        std::fs::write(dir_b.join("b_shared.txt"), "共享跨库检索词：联合验收报告").unwrap();
        std::fs::write(dir_a.join("a_shared.txt"), "共享跨库检索词：联合验收报告").unwrap();

        let root_a = dir_a.to_string_lossy().to_string();
        let root_sub_a = sub_a.to_string_lossy().to_string();
        let root_b = dir_b.to_string_lossy().to_string();

        // Build both indexes
        CANCEL_FLAG.store(false, Ordering::SeqCst);
        build_content_index(&norm_root(&root_a));
        let p_a = get_progress();
        assert_eq!(p_a.phase, "done");
        assert!(p_a.parsed >= 13, "Expected >=13 parsed in A, got {}", p_a.parsed);

        build_content_index(&norm_root(&root_b));
        let p_b = get_progress();
        assert_eq!(p_b.phase, "done");
        assert_eq!(p_b.parsed, 2);

        // 1. Multi-format CJK/English checks inside A
        let r1 = search(&root_a, "法兰盘", "content", "current", None, 50);
        assert!(r1.hits.iter().any(|h| h.name == "notes.txt"), "UTF-8 CJK miss");
        assert!(r1.hits.iter().any(|h| h.name == "part.step"), "STEP X2 Unicode miss");
        assert!(search(&root_a, "散热器", "content", "current", None, 50).hits.iter().any(|h| h.name == "gbk_doc.txt"));
        assert!(search(&root_a, "换热器", "content", "current", None, 50).hits.iter().any(|h| h.name == "utf16.txt"));
        assert!(search(&root_a, "螺栓 ext:dxf", "content", "current", None, 50).hits.len() == 1);
        assert!(search(&root_a, "manifold", "content", "current", None, 50).hits.iter().any(|h| h.name == "memo.rtf"));
        assert!(search(&root_a, "涡轮叶片", "content", "current", None, 50).hits.iter().any(|h| h.name == "mail.eml"));
        assert!(search(&root_a, "离心泵", "content", "current", None, 50).hits.iter().any(|h| h.name == "bundle.zip"));
        assert!(search(&root_a, "齿轮箱", "content", "current", None, 50).hits.iter().any(|h| h.name == "sample.docx"));
        assert!(search(&root_a, "烟气湍流", "content", "current", None, 50).hits.iter().any(|h| h.name == "sim.mph"));
        assert!(search(&root_a, "入口温度", "content", "current", None, 50).hits.iter().any(|h| h.name == "sim.mph"));
        assert!(search(&root_a, "阀门采购", "content", "current", None, 50).hits.iter().any(|h| h.name == "invoice.ofd"));

        // 2. Single-character CJK LIKE fallback + zero-hit check
        assert!(search(&root_a, "涡", "content", "current", None, 50).hits.iter().any(|h| h.name == "mail.eml"));
        assert_eq!(search(&root_a, "完全不存在的随机词XYZ999", "content", "current", None, 50).hits.len(), 0);

        // 3. Path normalization: forward slashes & trailing slash
        let slash_a = format!("{}/", root_a.replace('\\', "/"));
        assert!(search(&slash_a, "齿轮箱", "content", "current", None, 50).hits.iter().any(|h| h.name == "sample.docx"));

        // 4. Ancestor covering: search inside A/Sub hits sub_note.md AND does NOT leak dir A sibling
        let r_sub = search(&root_sub_a, "陶瓷轴承", "content", "current", None, 50);
        assert!(r_sub.hits.iter().any(|h| h.name == "sub_note.md"), "Ancestor covering miss");
        assert_eq!(search(&root_sub_a, "齿轮箱", "content", "current", None, 50).hits.len(), 0, "Subfolder leaked sibling");

        // 5. Isolation: A must NOT return B-only content; B must NOT return A-only content
        assert_eq!(search(&root_a, "高压泵", "content", "current", None, 50).hits.len(), 0, "A leaked B");
        assert_eq!(search(&root_b, "齿轮箱", "content", "current", None, 50).hits.len(), 0, "B leaked A");
        assert!(search(&root_b, "高压泵", "content", "current", None, 50).hits.iter().any(|h| h.name == "b_only.txt"));

        // 6. Cross-DB "all" search hits BOTH A and B
        let r_all = search(&root_a, "联合验收报告", "content", "all", None, 50);
        assert!(r_all.hits.iter().any(|h| h.name == "a_shared.txt"), "SearchAll missed A");
        assert!(r_all.hits.iter().any(|h| h.name == "b_shared.txt"), "SearchAll missed B");

        // 7. Cross-DB extension aggregation includes real extensions
        let exts = list_all_index_extensions();
        assert!(exts.iter().any(|e| e.ext == ".docx"));
        assert!(exts.iter().any(|e| e.ext == ".mph"));
        assert!(exts.iter().any(|e| e.ext == ".ofd"));

        // 8. Incremental update skips unchanged files & cleans deleted file
        build_content_index(&norm_root(&root_b));
        let p_inc = get_progress();
        assert_eq!(p_inc.parsed, 0, "Expected 0 re-parsed on unchanged B");
        assert_eq!(p_inc.skipped, 2, "Expected 2 skipped on unchanged B");

        std::fs::remove_file(dir_b.join("b_only.txt")).unwrap();
        build_content_index(&norm_root(&root_b));
        assert_eq!(search(&root_b, "高压泵", "content", "current", None, 50).hits.len(), 0, "Deleted file stayed in index");

        // 9. Immediate cancel test
        CANCEL_FLAG.store(true, Ordering::SeqCst);
        build_content_index(&norm_root(&root_a));
        assert_eq!(get_progress().phase, "cancelled");
        CANCEL_FLAG.store(false, Ordering::SeqCst);

        // Clean up test DBs and temp directory
        let _ = delete_index_file(&db_path_for(&root_a).to_string_lossy());
        let _ = delete_index_file(&db_path_for(&root_b).to_string_lossy());
        let _ = std::fs::remove_dir_all(&base);
    }
}
