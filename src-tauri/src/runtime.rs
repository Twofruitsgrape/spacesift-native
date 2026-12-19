use std::path::{Path, PathBuf};

use directories::ProjectDirs;

/// Find an optional runtime file/tool alongside the exe, in `runtimes/`,
/// in workspace fallback folders during dev, or standard Windows install locations.
pub fn exe_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
        .unwrap_or_else(|| PathBuf::from("."))
}

/// True green/portable data directory: `<exe_dir>\data`.
/// Stores SQLite FTS5 indexes, settings.json, AND WebView2 cache all in one folder.
/// Falls back to `%LOCALAPPDATA%\SpaceSift\data` only if `<exe_dir>` is read-only.
pub fn portable_data_dir() -> PathBuf {
    let candidate = exe_dir().join("data");
    if ensure_writable(&candidate) {
        return candidate;
    }
    let fallback = ProjectDirs::from("com", "spacesift", "SpaceSift")
        .map(|pd| pd.data_local_dir().to_path_buf())
        .unwrap_or_else(|| PathBuf::from(".").join("data"));
    let _ = std::fs::create_dir_all(&fallback);
    fallback
}

fn ensure_writable(dir: &Path) -> bool {
    if std::fs::create_dir_all(dir).is_err() {
        return false;
    }
    let probe = dir.join(".ss_write_probe");
    match std::fs::write(&probe, b"ok") {
        Ok(_) => {
            let _ = std::fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

fn search_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    let ed = exe_dir();
    dirs.push(ed.clone());
    dirs.push(ed.join("runtimes"));
    // Dev mode: check parent folders up to 5 levels for SpaceSift-2.3.0 or runtimes
    let mut cur = ed.clone();
    for _ in 0..5 {
        if let Some(p) = cur.parent() {
            dirs.push(p.join("runtimes"));
            dirs.push(p.join("SpaceSift-2.3.0"));
            cur = p.to_path_buf();
        } else {
            break;
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        dirs.push(cwd.clone());
        dirs.push(cwd.join("runtimes"));
        dirs.push(cwd.join("SpaceSift-2.3.0"));
        if let Some(p) = cwd.parent() {
            dirs.push(p.join("SpaceSift-2.3.0"));
            dirs.push(p.join("runtimes"));
        }
    }
    dirs
}

pub fn find_file(rel_name: &str) -> Option<PathBuf> {
    for d in search_dirs() {
        let p = d.join(rel_name);
        if p.is_file() {
            return Some(p);
        }
    }
    None
}

pub fn find_dir(rel_name: &str) -> Option<PathBuf> {
    for d in search_dirs() {
        let p = d.join(rel_name);
        if p.is_dir() {
            return Some(p);
        }
    }
    None
}

pub fn find_in_path(exe_name: &str) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        let p = dir.join(exe_name);
        if p.is_file() {
            return Some(p);
        }
    }
    None
}

pub fn find_pdfium() -> Option<PathBuf> {
    find_file("pdfium.dll")
}

pub fn find_dwg_converter() -> Option<(String, PathBuf)> {
    // 1. Prefer LibreDWG dwg2dxf.exe next to app / runtimes
    if let Some(p) = find_file("dwg2dxf.exe") {
        return Some(("LibreDWG".to_string(), p));
    }
    if let Some(p) = find_in_path("dwg2dxf.exe") {
        return Some(("LibreDWG".to_string(), p));
    }
    // 2. Check ODA File Converter in Program Files
    for base in [
        r"C:\Program Files\ODA",
        r"C:\Program Files (x86)\ODA",
    ] {
        let bp = Path::new(base);
        if let Ok(rd) = std::fs::read_dir(bp) {
            for e in rd.flatten() {
                let p = e.path().join("ODAFileConverter.exe");
                if p.is_file() {
                    return Some(("ODA".to_string(), p));
                }
            }
        }
    }
    None
}

pub fn find_tesseract() -> Option<PathBuf> {
    if let Some(p) = find_file("tesseract.exe") {
        return Some(p);
    }
    if let Some(p) = find_in_path("tesseract.exe") {
        return Some(p);
    }
    for cand in [
        r"C:\Program Files\Tesseract-OCR\tesseract.exe",
        r"C:\Program Files (x86)\Tesseract-OCR\tesseract.exe",
    ] {
        let p = PathBuf::from(cand);
        if p.is_file() {
            return Some(p);
        }
    }
    None
}

pub fn find_tessdata() -> Option<PathBuf> {
    if let Some(p) = find_dir("tessdata") {
        if p.join("chi_sim.traineddata").is_file() || p.join("eng.traineddata").is_file() {
            return Some(p);
        }
    }
    for cand in [
        r"C:\Program Files\Tesseract-OCR\tessdata",
        r"C:\Program Files (x86)\Tesseract-OCR\tessdata",
    ] {
        let p = PathBuf::from(cand);
        if p.is_dir() {
            return Some(p);
        }
    }
    None
}

pub fn find_7zip() -> Option<PathBuf> {
    for name in ["7z.exe", "7za.exe", "7zz.exe"] {
        if let Some(p) = find_file(name) {
            return Some(p);
        }
        if let Some(p) = find_in_path(name) {
            return Some(p);
        }
    }
    for cand in [
        r"C:\Program Files\7-Zip\7z.exe",
        r"C:\Program Files (x86)\7-Zip\7z.exe",
    ] {
        let p = PathBuf::from(cand);
        if p.is_file() {
            return Some(p);
        }
    }
    None
}

pub fn find_unrar() -> Option<PathBuf> {
    if let Some(p) = find_file("UnRAR.exe") {
        return Some(p);
    }
    if let Some(p) = find_in_path("UnRAR.exe") {
        return Some(p);
    }
    for cand in [
        r"C:\Program Files\WinRAR\UnRAR.exe",
        r"C:\Program Files (x86)\WinRAR\UnRAR.exe",
    ] {
        let p = PathBuf::from(cand);
        if p.is_file() {
            return Some(p);
        }
    }
    None
}

pub fn find_libreoffice() -> Option<PathBuf> {
    if let Some(p) = find_in_path("soffice.exe") {
        return Some(p);
    }
    for cand in [
        r"C:\Program Files\LibreOffice\program\soffice.exe",
        r"C:\Program Files (x86)\LibreOffice\program\soffice.exe",
    ] {
        let p = PathBuf::from(cand);
        if p.is_file() {
            return Some(p);
        }
    }
    None
}
