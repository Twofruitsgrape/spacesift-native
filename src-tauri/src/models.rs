use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DriveInfo {
    pub name: String,
    pub mount_point: String,
    pub total_bytes: u64,
    pub used_bytes: u64,
    pub available_bytes: u64,
    pub file_system: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileNode {
    pub name: String,
    pub path: String,
    pub size: u64,
    pub is_dir: bool,
    pub ext: String,
    pub modified: i64,
    pub file_count: u64,
    pub children: Vec<FileNode>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanResult {
    pub root: String,
    pub total_size: u64,
    pub total_files: u64,
    pub total_dirs: u64,
    pub elapsed_ms: u64,
    pub tree: FileNode,
    pub category_stats: Vec<CategoryStat>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtStat {
    pub ext: String,
    pub size: u64,
    pub count: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanProgressEvent {
    pub done: bool,
    pub cancelled: bool,
    pub root: String,
    pub total_size: u64,
    pub total_files: u64,
    pub total_dirs: u64,
    pub elapsed_ms: u64,
    pub files_per_sec: u64,
    pub current_path: String,
    pub active_dirs: Vec<String>,
    pub tree: FileNode,
    pub ext_stats: Vec<ExtStat>,
    pub category_stats: Vec<CategoryStat>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CategoryStat {
    pub category: String,
    pub size: u64,
    pub count: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchHit {
    pub path: String,
    pub name: String,
    pub dir: String,
    pub ext: String,
    pub category: String,
    pub size: u64,
    pub modified: i64,
    pub snippet: String,
    pub score: f64,
    pub source_root: String,
    pub matched_by: String, // "content" | "name"
    pub extractor: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchResponse {
    pub hits: Vec<SearchHit>,
    pub total_hits: usize,
    pub elapsed_ms: u64,
    pub query: String,
    pub mode: String,
    pub scope: String,
    pub covering_root: Option<String>,
    pub notice: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IndexInfo {
    pub root: String,
    pub db_path: String,
    pub docs: i64,
    pub empty_docs: i64,
    pub bytes: u64,
    pub built_at: i64,
    pub partial: bool,
    pub stale: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BuildProgress {
    pub busy: bool,
    pub cancelling: bool,
    pub phase: String, // "idle" | "counting" | "extracting" | "done" | "cancelled" | "error"
    pub root: String,
    pub seen: usize,
    pub done: usize,
    pub parsed: usize,
    pub skipped: usize,
    pub failed: usize,
    pub current_file: String,
    pub files_per_sec: f64,
    pub eta_secs: Option<u64>,
    pub recent_files: Vec<RecentFile>,
    pub elapsed_ms: u64,
    pub error: Option<String>,
    pub notice: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecentFile {
    pub name: String,
    pub path: String,
    pub size: u64,
    pub ok: bool,
    pub extractor: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewResponse {
    pub path: String,
    pub name: String,
    pub ext: String,
    pub category: String,
    pub size: u64,
    pub modified: i64,
    pub text: String,
    pub truncated: bool,
    pub extractor: String,
    pub indexed: bool,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeCaps {
    pub pdfium_ready: bool,
    pub pdfium_path: Option<String>,
    pub dwg_ready: bool,
    pub dwg_tool: Option<String>,
    pub ocr_ready: bool,
    pub ocr_tool: Option<String>,
    pub tessdata_ready: bool,
    pub archive_ready: bool,
    pub archive_tool: Option<String>,
    pub libreoffice_ready: bool,
    pub index_dir: String,
    pub supported_extensions: Vec<ExtensionGroup>,
    pub total_extensions: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionGroup {
    pub id: String,
    pub label_zh: String,
    pub label_en: String,
    pub engine: String,
    pub extensions: Vec<String>,
    pub ready: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CleanupResult {
    pub moved_count: usize,
    pub freed_bytes: u64,
    pub failed: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSettings {
    pub index_dir: String,
    pub ocr_images: bool,
    pub ocr_scanned_pdf: bool,
    pub max_ocr_pages: usize,
    pub max_file_mb: u64,
    pub store_cap_kb: usize,
    #[serde(default = "default_perf_mode")]
    pub perf_mode: String, // "eco" | "balanced" | "turbo"
}

fn default_perf_mode() -> String {
    "balanced".to_string()
}
