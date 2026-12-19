mod extractors;
mod indexer;
mod models;
mod runtime;
mod scanner;

use std::path::Path;
use std::process::Command;

use models::{
    AppSettings, BuildProgress, CleanupResult, DriveInfo, ExtStat, IndexInfo, PreviewResponse,
    RuntimeCaps, ScanResult, SearchResponse,
};
use tauri::{AppHandle, WebviewWindowBuilder};

#[tauri::command]
fn list_drives() -> Vec<DriveInfo> {
    scanner::list_drives()
}

#[tauri::command]
fn start_scan(app: AppHandle, path: String) -> Result<(), String> {
    scanner::start_scan_stream(app, path)
}

#[tauri::command]
fn cancel_scan() {
    scanner::cancel_scan();
}

#[tauri::command]
fn list_index_extensions() -> Vec<ExtStat> {
    indexer::list_all_index_extensions()
}

#[tauri::command]
async fn scan_directory(path: String) -> Result<ScanResult, String> {
    tauri::async_runtime::spawn_blocking(move || scanner::scan_directory(&path))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
fn start_content_index(root: String) -> Result<(), String> {
    indexer::start_build_async(root)
}

#[tauri::command]
fn cancel_content_index() {
    indexer::cancel_build();
}

#[tauri::command]
fn get_build_progress() -> BuildProgress {
    indexer::get_progress()
}

#[tauri::command]
async fn search_files(
    root: String,
    query: String,
    mode: String,
    scope: String,
    ext_filter: Option<Vec<String>>,
    limit: Option<usize>,
) -> Result<SearchResponse, String> {
    tauri::async_runtime::spawn_blocking(move || {
        indexer::search(&root, &query, &mode, &scope, ext_filter, limit.unwrap_or(200))
    })
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
async fn preview_file(path: String) -> Result<PreviewResponse, String> {
    tauri::async_runtime::spawn_blocking(move || indexer::preview_file(&path))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn list_indexes() -> Vec<IndexInfo> {
    indexer::list_indexes()
}

#[tauri::command]
fn delete_index(db_path: String) -> Result<(), String> {
    indexer::delete_index_file(&db_path)
}

#[tauri::command]
fn get_runtime_caps() -> RuntimeCaps {
    let pdf = runtime::find_pdfium();
    let dwg = runtime::find_dwg_converter();
    let tess = runtime::find_tesseract();
    let td = runtime::find_tessdata();
    let arch = runtime::find_7zip().or_else(runtime::find_unrar);
    let lo = runtime::find_libreoffice();
    let groups = extractors::extension_groups();
    let total = extractors::count_total_extensions();

    RuntimeCaps {
        pdfium_ready: pdf.is_some(),
        pdfium_path: pdf.map(|p| p.to_string_lossy().to_string()),
        dwg_ready: dwg.is_some(),
        dwg_tool: dwg.map(|(t, _)| t),
        ocr_ready: tess.is_some() && td.is_some(),
        ocr_tool: tess.map(|p| p.to_string_lossy().to_string()),
        tessdata_ready: td.is_some(),
        archive_ready: arch.is_some(),
        archive_tool: arch.map(|p| {
            p.file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default()
        }),
        libreoffice_ready: lo.is_some(),
        index_dir: indexer::index_dir().to_string_lossy().to_string(),
        supported_extensions: groups,
        total_extensions: total,
    }
}

#[tauri::command]
fn get_settings() -> AppSettings {
    indexer::load_settings()
}

#[tauri::command]
fn save_settings(settings: AppSettings) -> Result<(), String> {
    indexer::save_settings(&settings)
}

#[tauri::command]
fn trash_files(paths: Vec<String>) -> CleanupResult {
    let mut moved_count = 0usize;
    let mut freed_bytes = 0u64;
    let mut failed = Vec::new();
    for p in paths {
        let sz = std::fs::metadata(&p).map(|m| m.len()).unwrap_or(0);
        match trash::delete(&p) {
            Ok(_) => {
                moved_count += 1;
                freed_bytes += sz;
            }
            Err(e) => failed.push(format!("{}: {}", p, e)),
        }
    }
    CleanupResult {
        moved_count,
        freed_bytes,
        failed,
    }
}

#[tauri::command]
fn open_in_explorer(path: String) -> Result<(), String> {
    let p = Path::new(&path);
    if !p.exists() {
        return Err("路径不存在".into());
    }
    #[cfg(target_os = "windows")]
    {
        if p.is_file() {
            Command::new("explorer")
                .args(["/select,", &path])
                .spawn()
                .map_err(|e| e.to_string())?;
        } else {
            Command::new("explorer")
                .arg(&path)
                .spawn()
                .map_err(|e| e.to_string())?;
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = p;
    }
    Ok(())
}

#[tauri::command]
fn open_file_default(path: String) -> Result<(), String> {
    if !Path::new(&path).exists() {
        return Err("文件不存在".into());
    }
    #[cfg(target_os = "windows")]
    {
        Command::new("cmd")
            .args(["/C", "start", "", &path])
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            // Portable green mode: store WebView2 browser cache inside <exe_dir>\data\webview
            let wv_data = runtime::portable_data_dir().join("webview");
            let _ = std::fs::create_dir_all(&wv_data);
            if let Some(cfg) = app.config().app.windows.first() {
                let builder = WebviewWindowBuilder::from_config(app.handle(), cfg)?
                    .data_directory(wv_data);
                let window = builder.build()?;
                #[cfg(target_os = "windows")]
                {
                    let _ = window.set_shadow(true);
                }
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            list_drives,
            start_scan,
            cancel_scan,
            scan_directory,
            start_content_index,
            cancel_content_index,
            get_build_progress,
            search_files,
            preview_file,
            list_indexes,
            list_index_extensions,
            delete_index,
            get_runtime_caps,
            get_settings,
            save_settings,
            trash_files,
            open_in_explorer,
            open_file_default,
        ])
        .run(tauri::generate_context!())
        .expect("error while running SpaceSift");
}
