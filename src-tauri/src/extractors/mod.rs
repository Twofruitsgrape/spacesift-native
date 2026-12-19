pub mod pdfium;

use std::collections::HashSet;
use std::fs::File;
use std::io::{BufReader, Read};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

use calamine::{open_workbook_auto, Reader};
use encoding_rs::{BIG5, GB18030, SHIFT_JIS, UTF_16BE, UTF_16LE, WINDOWS_1252};
use flate2::read::GzDecoder;
use quick_xml::events::Event;
use quick_xml::Reader as XmlReader;
use regex::Regex;
use once_cell::sync::Lazy;

use crate::models::ExtensionGroup;
use crate::runtime;

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x08000000;

pub const DEFAULT_STORE_CAP: usize = 64 * 1024;
pub const DEFAULT_SKIP_ABOVE: u64 = 256 * 1024 * 1024;
const TEXT_READ_CAP: usize = 4 * 1024 * 1024;
const ARCHIVE_ENTRY_LIMIT: usize = 32;
const ARCHIVE_TEXT_BUDGET: usize = 2 * 1024 * 1024;

static TEXT_EXTS: Lazy<HashSet<&'static str>> = Lazy::new(|| {
    [
        ".txt", ".md", ".markdown", ".csv", ".tsv", ".log", ".json", ".jsonl", ".xml", ".yaml",
        ".yml", ".toml", ".ini", ".cfg", ".conf", ".sql", ".ipynb", ".env", ".gitignore",
        ".editorconfig", ".properties", ".proto", ".graphql", ".gql", ".tex", ".bib",
        ".c", ".cc", ".cpp", ".cxx", ".h", ".hh", ".hpp", ".hxx", ".cs", ".java", ".kt", ".kts",
        ".scala", ".py", ".pyw", ".js", ".mjs", ".cjs", ".ts", ".tsx", ".jsx", ".vue", ".svelte",
        ".astro", ".rs", ".go", ".php", ".rb", ".lua", ".r", ".m", ".pl", ".pm", ".swift", ".dart",
        ".zig", ".sh", ".bash", ".zsh", ".bat", ".cmd", ".ps1", ".psm1", ".cmake", ".gradle",
        ".mk", ".make", ".dockerfile", ".html", ".htm", ".xhtml", ".css", ".scss", ".sass",
        ".less", ".svg", ".rels", ".opf", ".ncx", ".asc", ".l", ".mf", ".asv", ".tmw",
        ".mmd", ".mermaid", ".puml", ".ctb", ".stb", ".lsp", ".scr",
        // CAE text inputs & logs
        ".inp", ".cdb", ".anf", ".wbpj", ".dat", ".sta", ".jnl", ".rpy", ".fld", ".mdl",
    ]
    .into_iter()
    .collect()
});

static ZIP_XML_EXTS: Lazy<HashSet<&'static str>> = Lazy::new(|| {
    [
        ".docx", ".docm", ".dotx", ".dotm", ".pptx", ".pptm", ".potx",
        ".odt", ".ods", ".odp", ".wps", ".dps", ".ofd",
        ".epub", ".xmind", ".vsdx", ".drawio",
        ".slx", ".slxc", ".mlx", ".mldatx", ".3mf",
    ]
    .into_iter()
    .collect()
});

static EXCEL_EXTS: Lazy<HashSet<&'static str>> = Lazy::new(|| {
    [".xlsx", ".xlsm", ".xlsb", ".xls", ".et", ".ods"]
        .into_iter()
        .collect()
});

static LEGACY_OLE_EXTS: Lazy<HashSet<&'static str>> = Lazy::new(|| {
    [".doc", ".ppt", ".msg", ".sldprt", ".sldasm", ".slddrw", ".sldd", ".slddc"]
        .into_iter()
        .collect()
});

static IMAGE_EXTS: Lazy<HashSet<&'static str>> = Lazy::new(|| {
    [".png", ".jpg", ".jpeg", ".bmp", ".tif", ".tiff", ".webp"]
        .into_iter()
        .collect()
});

pub fn lower_ext(path: &Path) -> String {
    path.extension()
        .map(|e| format!(".{}", e.to_string_lossy().to_ascii_lowercase()))
        .unwrap_or_default()
}

pub fn category_for_ext(ext: &str) -> &'static str {
    match ext {
        ".pdf" | ".ofd" => "PDF",
        ".doc" | ".docx" | ".docm" | ".dotx" | ".dotm" | ".xls" | ".xlsx" | ".xlsm" | ".xlsb"
        | ".ppt" | ".pptx" | ".pptm" | ".odt" | ".ods" | ".odp" | ".rtf" | ".wps" | ".et"
        | ".dps" | ".epub" | ".fb2" | ".opml" | ".xmind" | ".mm" | ".vsdx" | ".drawio"
        | ".eml" | ".msg" => "Office",
        ".dxf" | ".dwg" | ".ctb" | ".stb" | ".lsp" | ".scr" => "CAD",
        ".step" | ".stp" | ".iges" | ".igs" | ".obj" | ".stl" | ".ply" | ".3mf"
        | ".sldprt" | ".sldasm" | ".slddrw" | ".sldd" | ".slddc" => "3D",
        ".mph" | ".mat" | ".mlx" | ".mdl" | ".slx" | ".slxc" | ".mldatx" | ".inp" | ".cdb"
        | ".anf" | ".wbpj" | ".dat" | ".sta" | ".jnl" | ".rpy" | ".nb" | ".fld" => "Engineering",
        ".zip" | ".rar" | ".7z" | ".tar" | ".tgz" | ".gz" => "Archive",
        ".png" | ".jpg" | ".jpeg" | ".bmp" | ".tif" | ".tiff" | ".webp" | ".gif" | ".ico"
        | ".psd" | ".svg" => "Image",
        ".mp4" | ".mkv" | ".avi" | ".mov" | ".wmv" | ".mp3" | ".flac" | ".wav" => "Media",
        e if TEXT_EXTS.contains(e) => "Code",
        _ => "Other",
    }
}

pub fn supports_content(ext: &str) -> bool {
    TEXT_EXTS.contains(ext)
        || ZIP_XML_EXTS.contains(ext)
        || EXCEL_EXTS.contains(ext)
        || LEGACY_OLE_EXTS.contains(ext)
        || IMAGE_EXTS.contains(ext)
        || matches!(
            ext,
            ".pdf" | ".rtf" | ".fb2" | ".opml" | ".mm" | ".nb" | ".eml"
                | ".dxf" | ".dwg"
                | ".step" | ".stp" | ".iges" | ".igs" | ".obj" | ".stl" | ".ply"
                | ".mph" | ".mat"
                | ".zip" | ".tar" | ".tgz" | ".gz" | ".rar" | ".7z"
        )
}

pub fn streams_large(ext: &str) -> bool {
    matches!(ext, ".zip" | ".mph" | ".tar" | ".tgz" | ".gz" | ".7z" | ".rar")
}

pub fn is_image_ocr(ext: &str) -> bool {
    IMAGE_EXTS.contains(ext)
}

pub fn truncate_utf8(s: &str, max_bytes: usize) -> String {
    if s.len() <= max_bytes {
        return s.to_string();
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    s[..end].to_string()
}

pub fn extension_groups() -> Vec<ExtensionGroup> {
    let pdf_ok = runtime::find_pdfium().is_some();
    let dwg_ok = runtime::find_dwg_converter().is_some();
    let ocr_ok = runtime::find_tesseract().is_some() && runtime::find_tessdata().is_some();
    let arch_ok = runtime::find_7zip().is_some() || runtime::find_unrar().is_some();

    let mut text_list: Vec<String> = TEXT_EXTS.iter().map(|s| s.to_string()).collect();
    text_list.sort();

    vec![
        ExtensionGroup {
            id: "office".into(),
            label_zh: "Office / WPS / 开放文档 / OFD".into(),
            label_en: "Office / WPS / ODF / OFD".into(),
            engine: "Rust zip+xml / calamine / cfb".into(),
            extensions: vec![
                ".docx", ".docm", ".dotx", ".xlsx", ".xlsm", ".xlsb", ".xls", ".pptx", ".pptm",
                ".doc", ".ppt", ".odt", ".ods", ".odp", ".wps", ".et", ".dps", ".ofd", ".rtf",
            ]
            .into_iter()
            .map(String::from)
            .collect(),
            ready: true,
        },
        ExtensionGroup {
            id: "pdf".into(),
            label_zh: "PDF 文档（含扫描件识别）".into(),
            label_en: "PDF Documents (with Scanned OCR)".into(),
            engine: if pdf_ok { "PDFium DLL" } else { "需要 pdfium.dll" }.into(),
            extensions: vec![".pdf".into()],
            ready: pdf_ok,
        },
        ExtensionGroup {
            id: "cad".into(),
            label_zh: "CAD 图纸".into(),
            label_en: "CAD Drawings".into(),
            engine: if dwg_ok {
                "Rust DXF + LibreDWG/ODA".into()
            } else {
                "Rust DXF (DWG 需转换器)".into()
            },
            extensions: vec![".dxf", ".dwg", ".ctb", ".stb", ".lsp", ".scr"]
                .into_iter()
                .map(String::from)
                .collect(),
            ready: true,
        },
        ExtensionGroup {
            id: "3d".into(),
            label_zh: "三维模型 / SolidWorks".into(),
            label_en: "3D Models / SolidWorks".into(),
            engine: "Rust STEP/IGES/STL/3MF + OLE2".into(),
            extensions: vec![
                ".step", ".stp", ".iges", ".igs", ".obj", ".stl", ".ply", ".3mf",
                ".sldprt", ".sldasm", ".slddrw",
            ]
            .into_iter()
            .map(String::from)
            .collect(),
            ready: true,
        },
        ExtensionGroup {
            id: "engineering".into(),
            label_zh: "工程仿真（COMSOL / MATLAB / CAE）".into(),
            label_en: "Engineering & Simulation (COMSOL / MATLAB / CAE)".into(),
            engine: "Rust Streaming ZIP / Binary / Text".into(),
            extensions: vec![
                ".mph", ".mat", ".mlx", ".mdl", ".slx", ".slxc", ".mldatx",
                ".inp", ".cdb", ".anf", ".wbpj", ".dat", ".sta", ".jnl", ".rpy", ".nb",
            ]
            .into_iter()
            .map(String::from)
            .collect(),
            ready: true,
        },
        ExtensionGroup {
            id: "diagram_mail".into(),
            label_zh: "脑图 / 流程图 / 电子书 / 邮件".into(),
            label_en: "Diagrams / Mindmaps / E-books / Email".into(),
            engine: "Rust mailparse / cfb / zip+xml".into(),
            extensions: vec![
                ".epub", ".fb2", ".opml", ".xmind", ".mm", ".vsdx", ".drawio",
                ".mmd", ".mermaid", ".puml", ".eml", ".msg",
            ]
            .into_iter()
            .map(String::from)
            .collect(),
            ready: true,
        },
        ExtensionGroup {
            id: "archive".into(),
            label_zh: "压缩包（条目名 + 内层文本）".into(),
            label_en: "Archives (Names + Inner Text)".into(),
            engine: if arch_ok {
                "Rust zip/tar/gz + 7-Zip/UnRAR".into()
            } else {
                "Rust zip/tar/gz (rar/7z 需外部工具)".into()
            },
            extensions: vec![".zip", ".tar", ".tgz", ".gz", ".rar", ".7z"]
                .into_iter()
                .map(String::from)
                .collect(),
            ready: true,
        },
        ExtensionGroup {
            id: "ocr".into(),
            label_zh: "图片文字识别（OCR）".into(),
            label_en: "Image OCR".into(),
            engine: if ocr_ok {
                "Tesseract OCR".into()
            } else {
                "需要 Tesseract + tessdata".into()
            },
            extensions: IMAGE_EXTS.iter().map(|s| s.to_string()).collect(),
            ready: ocr_ok,
        },
        ExtensionGroup {
            id: "text".into(),
            label_zh: "文本 / 代码 / 配置 / 数据".into(),
            label_en: "Text / Code / Config / Data".into(),
            engine: "Rust UTF-8/UTF-16/GBK/Big5/Shift-JIS".into(),
            extensions: text_list,
            ready: true,
        },
    ]
}

pub fn count_total_extensions() -> usize {
    let mut set = HashSet::new();
    for g in extension_groups() {
        for e in g.extensions {
            set.insert(e);
        }
    }
    set.len()
}

pub struct ExtractResult {
    pub text: String,
    pub extractor: &'static str,
}

/// Run an external CLI tool with cancellation polling and hard timeout (prevents hung indexing).
fn run_cmd_with_cancel_timeout(
    mut cmd: Command,
    cancel: Option<&AtomicBool>,
    timeout: Duration,
) -> Option<Vec<u8>> {
    cmd.stdout(Stdio::piped()).stderr(Stdio::null());
    #[cfg(target_os = "windows")]
    cmd.creation_flags(CREATE_NO_WINDOW);
    let mut child = cmd.spawn().ok()?;
    let start = Instant::now();
    loop {
        if cancel.map(|c| c.load(Ordering::Relaxed)).unwrap_or(false)
            || start.elapsed() >= timeout
        {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }
        match child.try_wait() {
            Ok(Some(_)) => {
                let mut buf = Vec::new();
                if let Some(mut stdout) = child.stdout.take() {
                    let _ = stdout.by_ref().take(2 * 1024 * 1024).read_to_end(&mut buf);
                }
                return Some(buf);
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(40)),
            Err(_) => {
                let _ = child.kill();
                return None;
            }
        }
    }
}

/// Master extraction entry point. Always safe (never panics, returns empty text on unreadable files).
pub fn extract_file(path: &Path, ext: &str, ocr_images: bool, store_cap: usize) -> ExtractResult {
    extract_file_cancellable(path, ext, ocr_images, store_cap, None)
}

/// Cancellation-aware master extraction entry point used by the streaming indexer pool.
pub fn extract_file_cancellable(
    path: &Path,
    ext: &str,
    ocr_images: bool,
    store_cap: usize,
    cancel: Option<&AtomicBool>,
) -> ExtractResult {
    if cancel.map(|c| c.load(Ordering::Relaxed)).unwrap_or(false) {
        return ExtractResult {
            text: String::new(),
            extractor: "cancelled",
        };
    }
    let cap = store_cap.max(4096);

    if ext == ".pdf" {
        if let Some((text, _pages)) = pdfium::extract_text_cancellable(path, cap, cancel) {
            return ExtractResult {
                text: normalize_whitespace(&truncate_utf8(&text, cap)),
                extractor: "pdfium",
            };
        }
        return ExtractResult {
            text: String::new(),
            extractor: if pdfium::is_ready() { "pdf-empty" } else { "pdf-missing-dll" },
        };
    }

    if is_image_ocr(ext) {
        if !ocr_images {
            return ExtractResult {
                text: String::new(),
                extractor: "ocr-disabled",
            };
        }
        let text = run_tesseract_ocr(path, cancel);
        return ExtractResult {
            text: normalize_whitespace(&truncate_utf8(&text, cap)),
            extractor: "tesseract",
        };
    }

    if ext == ".dwg" {
        let text = extract_dwg(path, cap, cancel);
        return ExtractResult {
            text: normalize_whitespace(&truncate_utf8(&text, cap)),
            extractor: "dwg2dxf",
        };
    }

    if ext == ".dxf" {
        let bytes = read_capped(path, TEXT_READ_CAP);
        let text = parse_dxf(&decode_bytes(&bytes));
        return ExtractResult {
            text: normalize_whitespace(&truncate_utf8(&text, cap)),
            extractor: "dxf",
        };
    }

    if matches!(ext, ".step" | ".stp") {
        let bytes = read_capped(path, TEXT_READ_CAP);
        let text = parse_step(&decode_bytes(&bytes));
        return ExtractResult {
            text: normalize_whitespace(&truncate_utf8(&text, cap)),
            extractor: "step",
        };
    }

    if matches!(ext, ".iges" | ".igs") {
        let bytes = read_capped(path, TEXT_READ_CAP);
        let text = parse_iges(&decode_bytes(&bytes));
        return ExtractResult {
            text: normalize_whitespace(&truncate_utf8(&text, cap)),
            extractor: "iges",
        };
    }

    if ext == ".obj" {
        let bytes = read_capped(path, TEXT_READ_CAP);
        let text = parse_obj(&decode_bytes(&bytes));
        return ExtractResult {
            text: normalize_whitespace(&truncate_utf8(&text, cap)),
            extractor: "obj",
        };
    }

    if ext == ".stl" {
        let text = parse_stl(path);
        return ExtractResult {
            text: normalize_whitespace(&truncate_utf8(&text, cap)),
            extractor: "stl",
        };
    }

    if ext == ".ply" {
        let bytes = read_capped(path, 64 * 1024);
        let text = parse_ply_header(&decode_bytes(&bytes));
        return ExtractResult {
            text: normalize_whitespace(&truncate_utf8(&text, cap)),
            extractor: "ply",
        };
    }

    if ext == ".mph" {
        let text = extract_comsol_mph(path, cap);
        return ExtractResult {
            text: normalize_whitespace(&truncate_utf8(&text, cap)),
            extractor: "comsol-mph",
        };
    }

    if ext == ".mat" {
        let text = extract_matlab_mat(path, cap);
        return ExtractResult {
            text: normalize_whitespace(&truncate_utf8(&text, cap)),
            extractor: "matlab-mat",
        };
    }

    if ext == ".eml" {
        let text = extract_eml(path, cap);
        return ExtractResult {
            text: normalize_whitespace(&truncate_utf8(&text, cap)),
            extractor: "eml-mime",
        };
    }

    if ext == ".rtf" {
        let bytes = read_capped(path, TEXT_READ_CAP);
        let text = strip_rtf(&decode_bytes(&bytes));
        return ExtractResult {
            text: normalize_whitespace(&truncate_utf8(&text, cap)),
            extractor: "rtf",
        };
    }

    if EXCEL_EXTS.contains(ext) {
        let text = extract_spreadsheet(path, ext, cap);
        return ExtractResult {
            text: normalize_whitespace(&truncate_utf8(&text, cap)),
            extractor: "calamine",
        };
    }

    if ZIP_XML_EXTS.contains(ext) {
        let text = extract_zip_xml(path, ext, cap);
        return ExtractResult {
            text: normalize_whitespace(&truncate_utf8(&text, cap)),
            extractor: "zip-xml",
        };
    }

    if LEGACY_OLE_EXTS.contains(ext) {
        let text = extract_ole2(path, ext, cap);
        return ExtractResult {
            text: normalize_whitespace(&truncate_utf8(&text, cap)),
            extractor: if ext.starts_with(".sld") {
                "solidworks-ole2"
            } else {
                "ole2-cfb"
            },
        };
    }

    if ext == ".zip" {
        let text = extract_zip_archive(path, cap);
        return ExtractResult {
            text: normalize_whitespace(&truncate_utf8(&text, cap)),
            extractor: "zip-archive",
        };
    }

    if matches!(ext, ".tar" | ".tgz" | ".gz") {
        let text = extract_tar_or_gz(path, ext, cap);
        return ExtractResult {
            text: normalize_whitespace(&truncate_utf8(&text, cap)),
            extractor: "tar-gz",
        };
    }

    if matches!(ext, ".rar" | ".7z") {
        let text = extract_external_archive(path, ext, cap, cancel);
        return ExtractResult {
            text: normalize_whitespace(&truncate_utf8(&text, cap)),
            extractor: "external-archive",
        };
    }

    if matches!(ext, ".fb2" | ".opml" | ".mm" | ".nb") {
        let bytes = read_capped(path, TEXT_READ_CAP);
        let text = if ext == ".nb" {
            decode_bytes(&bytes)
        } else {
            extract_xml_text_and_attrs(&decode_bytes(&bytes), cap)
        };
        return ExtractResult {
            text: normalize_whitespace(&truncate_utf8(&text, cap)),
            extractor: "xml-doc",
        };
    }

    if TEXT_EXTS.contains(ext) {
        let bytes = read_capped(path, TEXT_READ_CAP);
        let raw = decode_bytes(&bytes);
        let text = if matches!(ext, ".html" | ".htm" | ".xhtml" | ".svg") {
            extract_xml_text_and_attrs(&raw, cap)
        } else if ext == ".ipynb" {
            extract_ipynb(&raw, cap)
        } else {
            raw
        };
        return ExtractResult {
            text: normalize_whitespace(&truncate_utf8(&text, cap)),
            extractor: "text",
        };
    }

    ExtractResult {
        text: String::new(),
        extractor: "unsupported",
    }
}

fn read_capped(path: &Path, cap: usize) -> Vec<u8> {
    let f = match File::open(path) {
        Ok(f) => f,
        Err(_) => return Vec::new(),
    };
    let mut buf = Vec::new();
    let _ = f.take(cap as u64).read_to_end(&mut buf);
    buf
}

/// Auto-detect UTF-8, UTF-16 LE/BE, GB18030/GBK, Big5, Shift-JIS, or Windows-1252.
pub fn decode_bytes(bytes: &[u8]) -> String {
    if bytes.is_empty() {
        return String::new();
    }
    // Check BOMs first
    if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        return String::from_utf8_lossy(&bytes[3..]).into_owned();
    }
    if bytes.starts_with(&[0xFF, 0xFE]) {
        let (s, _, _) = UTF_16LE.decode(&bytes[2..]);
        return s.into_owned();
    }
    if bytes.starts_with(&[0xFE, 0xFF]) {
        let (s, _, _) = UTF_16BE.decode(&bytes[2..]);
        return s.into_owned();
    }
    // Valid UTF-8?
    if let Ok(s) = std::str::from_utf8(bytes) {
        return s.to_string();
    }
    // Heuristic for BOM-less UTF-16LE/BE
    let sample_len = bytes.len().min(1024);
    let mut even_zeros = 0usize;
    let mut odd_zeros = 0usize;
    for (i, &b) in bytes[..sample_len].iter().enumerate() {
        if b == 0 {
            if i % 2 == 0 {
                even_zeros += 1;
            } else {
                odd_zeros += 1;
            }
        }
    }
    if odd_zeros > sample_len / 6 && odd_zeros > even_zeros * 3 {
        let (s, _, _) = UTF_16LE.decode(bytes);
        return s.into_owned();
    }
    if even_zeros > sample_len / 6 && even_zeros > odd_zeros * 3 {
        let (s, _, _) = UTF_16BE.decode(bytes);
        return s.into_owned();
    }
    // Prefer GB18030 (covers GBK / GB2312 / Simplified Chinese)
    let (gb, _, gb_err) = GB18030.decode(bytes);
    if !gb_err {
        return gb.into_owned();
    }
    let (b5, _, b5_err) = BIG5.decode(bytes);
    if !b5_err {
        return b5.into_owned();
    }
    let (sj, _, sj_err) = SHIFT_JIS.decode(bytes);
    if !sj_err {
        return sj.into_owned();
    }
    let (w1252, _, _) = WINDOWS_1252.decode(bytes);
    w1252.into_owned()
}

pub fn normalize_whitespace(s: &str) -> String {
    let mut out = String::with_capacity(s.len().min(65536));
    let mut last_space = true;
    let mut newlines = 0usize;
    for ch in s.chars() {
        if ch == '\0' {
            continue;
        }
        if ch == '\r' {
            continue;
        }
        if ch == '\n' {
            if newlines < 1 && !out.is_empty() {
                out.push('\n');
                newlines += 1;
                last_space = true;
            }
        } else if ch.is_whitespace() {
            if !last_space {
                out.push(' ');
                last_space = true;
            }
        } else if !ch.is_control() {
            out.push(ch);
            last_space = false;
            newlines = 0;
        }
    }
    out.trim().to_string()
}

fn extract_xml_text_and_attrs(xml: &str, cap: usize) -> String {
    let mut reader = XmlReader::from_str(xml);
    reader.config_mut().trim_text(true);
    let mut buf = Vec::new();
    let mut out = String::new();
    let mut skip_depth = 0usize;

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => {
                let tag = String::from_utf8_lossy(e.name().as_ref()).to_ascii_lowercase();
                if matches!(tag.as_str(), "script" | "style" | "path" | "defs") {
                    skip_depth += 1;
                } else {
                    for attr in e.attributes().flatten() {
                        let key = String::from_utf8_lossy(attr.key.as_ref()).to_ascii_lowercase();
                        if matches!(
                            key.as_str(),
                            "label" | "name" | "title" | "description" | "value" | "text"
                                | "comment" | "subject" | "author" | "keywords" | "expr"
                                | "param" | "formula" | "displayname" | "tooltip"
                        ) {
                            if let Ok(val) = attr.unescape_value() {
                                let v = val.trim();
                                if v.len() >= 2 && !v.starts_with("http") && !v.chars().all(|c| c.is_ascii_digit() || c == '.') {
                                    out.push_str(v);
                                    out.push(' ');
                                }
                            }
                        }
                    }
                }
            }
            Ok(Event::Empty(e)) => {
                for attr in e.attributes().flatten() {
                    let key = String::from_utf8_lossy(attr.key.as_ref()).to_ascii_lowercase();
                    if matches!(
                        key.as_str(),
                        "label" | "name" | "title" | "description" | "value" | "text"
                            | "comment" | "subject" | "expr" | "displayname"
                    ) {
                        if let Ok(val) = attr.unescape_value() {
                            let v = val.trim();
                            if v.len() >= 2 && !v.starts_with("http") && !v.chars().all(|c| c.is_ascii_digit() || c == '.') {
                                out.push_str(v);
                                out.push(' ');
                            }
                        }
                    }
                }
            }
            Ok(Event::End(e)) => {
                let tag = String::from_utf8_lossy(e.name().as_ref()).to_ascii_lowercase();
                if matches!(tag.as_str(), "script" | "style" | "path" | "defs") && skip_depth > 0 {
                    skip_depth -= 1;
                } else if matches!(tag.as_str(), "p" | "w:p" | "a:p" | "div" | "li" | "tr" | "h1" | "h2" | "h3" | "br") {
                    out.push('\n');
                }
            }
            Ok(Event::Text(e)) if skip_depth == 0 => {
                if let Ok(t) = e.unescape() {
                    let s = t.trim();
                    if !s.is_empty() {
                        out.push_str(s);
                        out.push(' ');
                    }
                }
            }
            Ok(Event::CData(e)) if skip_depth == 0 => {
                let s = String::from_utf8_lossy(e.as_ref());
                if !s.trim().is_empty() {
                    out.push_str(s.trim());
                    out.push(' ');
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
        if out.len() >= cap {
            break;
        }
        buf.clear();
    }
    out
}

fn extract_ipynb(raw: &str, cap: usize) -> String {
    let v: serde_json::Value = match serde_json::from_str(raw) {
        Ok(v) => v,
        Err(_) => return raw.to_string(),
    };
    let mut out = String::new();
    if let Some(cells) = v.get("cells").and_then(|c| c.as_array()) {
        for cell in cells {
            if let Some(src) = cell.get("source") {
                if let Some(arr) = src.as_array() {
                    for line in arr {
                        if let Some(s) = line.as_str() {
                            out.push_str(s);
                        }
                    }
                    out.push('\n');
                } else if let Some(s) = src.as_str() {
                    out.push_str(s);
                    out.push('\n');
                }
            }
            if out.len() >= cap {
                break;
            }
        }
    }
    out
}

fn extract_spreadsheet(path: &Path, _ext: &str, cap: usize) -> String {
    let mut wb = match open_workbook_auto(path) {
        Ok(w) => w,
        Err(_) => return String::new(),
    };
    let mut out = String::new();
    let sheets = wb.sheet_names().to_vec();
    for sname in sheets {
        out.push_str(&sname);
        out.push('\n');
        if let Ok(range) = wb.worksheet_range(&sname) {
            for row in range.rows() {
                let mut wrote = false;
                for cell in row {
                    let s = cell.to_string();
                    let t = s.trim();
                    if !t.is_empty() {
                        out.push_str(t);
                        out.push(' ');
                        wrote = true;
                    }
                }
                if wrote {
                    out.push('\n');
                }
                if out.len() >= cap {
                    return out;
                }
            }
        }
    }
    out
}

fn extract_zip_xml(path: &Path, ext: &str, cap: usize) -> String {
    let f = match File::open(path) {
        Ok(f) => f,
        Err(_) => return String::new(),
    };
    let mut archive = match zip::ZipArchive::new(BufReader::new(f)) {
        Ok(a) => a,
        Err(_) => return String::new(),
    };

    let mut out = String::new();
    for i in 0..archive.len() {
        let mut entry = match archive.by_index(i) {
            Ok(e) => e,
            Err(_) => continue,
        };
        if entry.is_dir() {
            continue;
        }
        let name = entry.name().to_ascii_lowercase();
        let wanted = match ext {
            ".docx" | ".docm" | ".dotx" | ".dotm" | ".wps" => {
                name.starts_with("word/document")
                    || name.starts_with("word/header")
                    || name.starts_with("word/footer")
                    || name.starts_with("word/comments")
                    || name == "docprops/core.xml"
            }
            ".pptx" | ".pptm" | ".potx" | ".dps" => {
                name.starts_with("ppt/slides/slide")
                    || name.starts_with("ppt/notesslides/")
                    || name == "docprops/core.xml"
            }
            ".odt" | ".ods" | ".odp" => name == "content.xml" || name == "meta.xml",
            ".ofd" => name.ends_with(".xml") && (name.contains("content") || name.contains("ofd") || name.contains("custom")),
            ".epub" => name.ends_with(".xhtml") || name.ends_with(".html") || name.ends_with(".htm") || name.ends_with(".opf"),
            ".xmind" => name == "content.json" || name == "content.xml" || name == "metadata.json",
            ".vsdx" => name.starts_with("visio/pages/") && name.ends_with(".xml"),
            ".drawio" => name.ends_with(".xml"),
            ".3mf" => name.ends_with(".model") || name.ends_with(".xml"),
            ".slx" | ".slxc" | ".mlx" | ".mldatx" => {
                name.ends_with(".xml") || name.ends_with(".json")
            }
            _ => name.ends_with(".xml") || name.ends_with(".json"),
        };
        if !wanted {
            continue;
        }
        if entry.size() > 8 * 1024 * 1024 {
            continue;
        }
        let mut buf = Vec::new();
        let _ = entry.by_ref().take(2 * 1024 * 1024).read_to_end(&mut buf);
        let raw = decode_bytes(&buf);
        if name.ends_with(".json") {
            extract_json_strings(&raw, &mut out, cap);
        } else {
            let txt = extract_xml_text_and_attrs(&raw, cap.saturating_sub(out.len()));
            out.push_str(&txt);
            out.push('\n');
        }
        if out.len() >= cap {
            break;
        }
    }
    out
}

fn extract_json_strings(raw: &str, out: &mut String, cap: usize) {
    if let Ok(val) = serde_json::from_str::<serde_json::Value>(raw) {
        fn walk(v: &serde_json::Value, out: &mut String, cap: usize) {
            if out.len() >= cap {
                return;
            }
            match v {
                serde_json::Value::String(s) => {
                    let t = s.trim();
                    if t.len() >= 2 && !t.starts_with("http") {
                        out.push_str(t);
                        out.push(' ');
                    }
                }
                serde_json::Value::Array(a) => {
                    for x in a {
                        walk(x, out, cap);
                    }
                }
                serde_json::Value::Object(m) => {
                    for (k, x) in m {
                        if matches!(
                            k.as_str(),
                            "label" | "title" | "name" | "text" | "description" | "notes"
                                | "expr" | "comment" | "value" | "tag" | "physics"
                        ) {
                            walk(x, out, cap);
                        } else if matches!(x, serde_json::Value::Object(_) | serde_json::Value::Array(_)) {
                            walk(x, out, cap);
                        }
                    }
                }
                _ => {}
            }
        }
        walk(&val, out, cap);
    }
}

fn extract_comsol_mph(path: &Path, cap: usize) -> String {
    let f = match File::open(path) {
        Ok(f) => f,
        Err(_) => return String::new(),
    };
    let mut archive = match zip::ZipArchive::new(BufReader::new(f)) {
        Ok(a) => a,
        Err(_) => return String::new(),
    };
    let mut out = String::new();
    for i in 0..archive.len() {
        let mut entry = match archive.by_index(i) {
            Ok(e) => e,
            Err(_) => continue,
        };
        let name = entry.name().to_ascii_lowercase();
        if name == "smodel.json" || name == "dmodel.xml" || name == "modelinfo.xml" {
            let mut buf = Vec::new();
            let _ = entry.by_ref().take(4 * 1024 * 1024).read_to_end(&mut buf);
            let raw = decode_bytes(&buf);
            if name.ends_with(".json") {
                extract_json_strings(&raw, &mut out, cap);
            } else {
                let txt = extract_xml_text_and_attrs(&raw, cap.saturating_sub(out.len()));
                out.push_str(&txt);
                out.push('\n');
            }
        }
        if out.len() >= cap {
            break;
        }
    }
    out
}

fn extract_ole2(path: &Path, ext: &str, cap: usize) -> String {
    let mut out = String::new();
    if let Ok(mut comp) = cfb::open(path) {
        let stream_paths: Vec<String> = comp
            .walk()
            .filter(|e| e.is_stream())
            .map(|e| e.path().to_string_lossy().to_string())
            .collect();

        // Include meaningful SolidWorks / OLE2 stream names
        if ext.starts_with(".sld") {
            for sp in &stream_paths {
                let clean = sp.replace('/', " ");
                if clean.len() > 2 && !clean.contains("Preview") && !clean.contains("Icon") {
                    out.push_str(&clean);
                    out.push(' ');
                }
            }
        }

        for sp in stream_paths {
            let low = sp.to_ascii_lowercase();
            let interesting = low.contains("summaryinformation")
                || low.contains("worddocument")
                || low.contains("powerpoint document")
                || low.contains("substg1.0_0037") // MSG Subject
                || low.contains("substg1.0_1000") // MSG Body
                || low.contains("substg1.0_0c1a") // MSG Sender
                || low.contains("substg1.0_0e04") // MSG To
                || low.contains("config")
                || low.contains("contents")
                || low.contains("properties")
                || low.contains("header")
                || low.contains("custom");
            if !interesting {
                continue;
            }
            if let Ok(mut s) = comp.open_stream(&sp) {
                let mut buf = Vec::new();
                let _ = s.by_ref().take(512 * 1024).read_to_end(&mut buf);
                extract_readable_runs(&buf, &mut out, cap);
            }
            if out.len() >= cap {
                break;
            }
        }
    }
    // Fallback: if OLE2 parsing got very little, scan raw header/readable UTF-16LE runs
    if out.len() < 40 {
        let bytes = read_capped(path, 512 * 1024);
        extract_readable_runs(&bytes, &mut out, cap);
    }
    out
}

/// Pull readable UTF-16LE and ASCII/CJK text runs from legacy binary streams (.doc/.ppt/.msg/.mat/.sld*).
fn extract_readable_runs(bytes: &[u8], out: &mut String, cap: usize) {
    // Pass 1: UTF-16LE printable runs (length >= 4 chars)
    let mut i = 0;
    let mut run = Vec::<u16>::new();
    while i + 1 < bytes.len() && out.len() < cap {
        let u = u16::from_le_bytes([bytes[i], bytes[i + 1]]);
        let printable = (0x20..=0x7E).contains(&u)
            || (0x4E00..=0x9FFF).contains(&u)
            || (0x3000..=0x303F).contains(&u)
            || (0xFF00..=0xFFEF).contains(&u)
            || u == b'\n' as u16;
        if printable {
            run.push(u);
        } else {
            if run.len() >= 4 {
                let s = String::from_utf16_lossy(&run);
                let t = s.trim();
                if t.len() >= 4 && has_word_chars(t) {
                    out.push_str(t);
                    out.push(' ');
                }
            }
            run.clear();
        }
        i += 2;
    }
    // Pass 2: ASCII printable runs (length >= 6 chars)
    let mut arun = Vec::<u8>::new();
    for &b in bytes {
        if out.len() >= cap {
            break;
        }
        if (0x20..=0x7E).contains(&b) {
            arun.push(b);
        } else {
            if arun.len() >= 6 {
                let s = String::from_utf8_lossy(&arun);
                let t = s.trim();
                if t.len() >= 6 && t.chars().any(|c| c.is_ascii_alphabetic()) {
                    out.push_str(t);
                    out.push(' ');
                }
            }
            arun.clear();
        }
    }
}

fn has_word_chars(s: &str) -> bool {
    s.chars().any(|c| c.is_alphanumeric() || ('\u{4E00}'..='\u{9FFF}').contains(&c))
}

fn parse_dxf(content: &str) -> String {
    let mut out = String::new();
    let mut lines = content.lines();
    static MTEXT_CLEAN: Lazy<Regex> =
        Lazy::new(|| Regex::new(r"\\[A-Za-z][^;]*;|\\P|\{|\}").unwrap());
    while let (Some(code_line), Some(val_line)) = (lines.next(), lines.next()) {
        let code = code_line.trim();
        if matches!(code, "1" | "2" | "3" | "304") {
            let v = val_line.trim();
            if v.is_empty() {
                continue;
            }
            let cleaned = MTEXT_CLEAN.replace_all(v, " ");
            let t = cleaned.trim();
            if !t.is_empty() && !t.starts_with("ACAD_") {
                out.push_str(t);
                out.push(' ');
            }
        }
    }
    out
}

fn parse_step(content: &str) -> String {
    static STEP_STR: Lazy<Regex> = Lazy::new(|| Regex::new(r"'([^']{2,160})'").unwrap());
    static X2_ESC: Lazy<Regex> = Lazy::new(|| Regex::new(r"\\X2\\([0-9A-Fa-f]+)\\X0\\").unwrap());
    let mut out = String::new();
    let mut seen = HashSet::new();
    for cap in STEP_STR.captures_iter(content) {
        let raw = &cap[1];
        if raw.chars().all(|c| c.is_ascii_digit() || c == '.' || c == '-' || c == ' ') {
            continue;
        }
        let decoded = X2_ESC.replace_all(raw, |ec: &regex::Captures| {
            let hex_s = &ec[1];
            let mut u16s = Vec::new();
            let bs = hex_s.as_bytes();
            let mut i = 0;
            while i + 3 < bs.len() {
                if let Ok(part) = std::str::from_utf8(&bs[i..i + 4]) {
                    if let Ok(val) = u16::from_str_radix(part, 16) {
                        u16s.push(val);
                    }
                }
                i += 4;
            }
            String::from_utf16_lossy(&u16s)
        });
        let s = decoded.trim().to_string();
        if s.len() >= 2 && seen.insert(s.clone()) {
            out.push_str(&s);
            out.push(' ');
        }
    }
    out
}

fn parse_iges(content: &str) -> String {
    let mut out = String::new();
    for line in content.lines() {
        if line.len() >= 73 {
            let section = line.as_bytes()[72];
            if section == b'S' || section == b'G' {
                out.push_str(line[..72].trim());
                out.push(' ');
            }
        }
    }
    out
}

fn parse_obj(content: &str) -> String {
    let mut out = String::new();
    for line in content.lines() {
        let t = line.trim();
        if t.starts_with("o ")
            || t.starts_with("g ")
            || t.starts_with("usemtl ")
            || t.starts_with("mtllib ")
            || t.starts_with("# ")
        {
            out.push_str(t);
            out.push('\n');
        }
    }
    out
}

fn parse_stl(path: &Path) -> String {
    let bytes = read_capped(path, 64 * 1024);
    if bytes.is_empty() {
        return String::new();
    }
    if bytes.starts_with(b"solid ") {
        let txt = decode_bytes(&bytes);
        let solids: Vec<&str> = txt.lines().filter(|l| l.trim().starts_with("solid ")).collect();
        if !solids.is_empty() {
            return solids.join("\n");
        }
    }
    // Binary STL: first 80 bytes are header string
    let hdr_len = bytes.len().min(80);
    decode_bytes(&bytes[..hdr_len]).trim_end_matches('\0').to_string()
}

fn parse_ply_header(content: &str) -> String {
    let mut out = String::new();
    for line in content.lines() {
        let t = line.trim();
        if t == "end_header" {
            break;
        }
        if t.starts_with("comment ") || t.starts_with("obj_info ") {
            out.push_str(t);
            out.push('\n');
        }
    }
    out
}

fn extract_matlab_mat(path: &Path, cap: usize) -> String {
    let bytes = read_capped(path, 512 * 1024);
    let mut out = String::new();
    if bytes.len() >= 116 {
        // MATLAB v5 header is first 116 bytes ASCII text
        let hdr = String::from_utf8_lossy(&bytes[..116]);
        let t = hdr.trim_matches(|c: char| c == '\0' || c.is_whitespace());
        if !t.is_empty() {
            out.push_str(t);
            out.push('\n');
        }
    }
    extract_readable_runs(&bytes[bytes.len().min(128)..], &mut out, cap);
    out
}

fn extract_eml(path: &Path, cap: usize) -> String {
    let bytes = read_capped(path, TEXT_READ_CAP);
    if let Ok(parsed) = mailparse::parse_mail(&bytes) {
        let mut out = String::new();
        for hdr in ["Subject", "From", "To", "Cc", "Date"] {
            if let Some(val) = parsed
                .headers
                .iter()
                .find(|h| h.get_key().eq_ignore_ascii_case(hdr))
                .map(|h| h.get_value())
            {
                out.push_str(&format!("{}: {}\n", hdr, val));
            }
        }
        fn collect_body(part: &mailparse::ParsedMail, out: &mut String, cap: usize) {
            if out.len() >= cap {
                return;
            }
            if part.subparts.is_empty() {
                let ctype = part.ctype.mimetype.to_ascii_lowercase();
                if ctype.starts_with("text/plain") {
                    if let Ok(body) = part.get_body() {
                        out.push_str(&body);
                        out.push('\n');
                    }
                } else if ctype.starts_with("text/html") {
                    if let Ok(body) = part.get_body() {
                        out.push_str(&extract_xml_text_and_attrs(&body, cap.saturating_sub(out.len())));
                        out.push('\n');
                    }
                }
            } else {
                for sp in &part.subparts {
                    collect_body(sp, out, cap);
                }
            }
        }
        collect_body(&parsed, &mut out, cap);
        return out;
    }
    decode_bytes(&bytes)
}

fn strip_rtf(raw: &str) -> String {
    static RTF_CTRL: Lazy<Regex> =
        Lazy::new(|| Regex::new(r"\\[a-zA-Z]+-?\d* ?|\\'([0-9a-fA-F]{2})|\{|\}").unwrap());
    let s = RTF_CTRL.replace_all(raw, " ");
    s.into_owned()
}

fn extract_zip_archive(path: &Path, cap: usize) -> String {
    let f = match File::open(path) {
        Ok(f) => f,
        Err(_) => return String::new(),
    };
    let mut archive = match zip::ZipArchive::new(BufReader::new(f)) {
        Ok(a) => a,
        Err(_) => return String::new(),
    };
    let mut out = String::new();
    let mut budget = ARCHIVE_TEXT_BUDGET;
    let total = archive.len();
    for i in 0..total.min(500) {
        let mut entry = match archive.by_index(i) {
            Ok(e) => e,
            Err(_) => continue,
        };
        let name = entry.name().to_string();
        out.push_str(&name);
        out.push('\n');
        if i < ARCHIVE_ENTRY_LIMIT && !entry.is_dir() && budget > 0 && entry.size() < 512 * 1024 {
            let inner_ext = lower_ext(Path::new(&name));
            if TEXT_EXTS.contains(inner_ext.as_str()) {
                let mut buf = Vec::new();
                let _ = entry.by_ref().take(64 * 1024).read_to_end(&mut buf);
                let txt = decode_bytes(&buf);
                let take = txt.len().min(budget);
                out.push_str(&truncate_utf8(&txt, take));
                out.push('\n');
                budget = budget.saturating_sub(take);
            }
        }
        if out.len() >= cap {
            break;
        }
    }
    out
}

fn extract_tar_or_gz(path: &Path, ext: &str, cap: usize) -> String {
    let f = match File::open(path) {
        Ok(f) => f,
        Err(_) => return String::new(),
    };
    let name_low = path.to_string_lossy().to_ascii_lowercase();
    let mut out = String::new();
    if ext == ".tar" {
        let mut ar = tar::Archive::new(BufReader::new(f));
        if let Ok(entries) = ar.entries() {
            for e in entries.flatten().take(300) {
                if let Ok(p) = e.path() {
                    out.push_str(&p.to_string_lossy());
                    out.push('\n');
                }
                if out.len() >= cap {
                    break;
                }
            }
        }
    } else if ext == ".tgz" || name_low.ends_with(".tar.gz") {
        let gz = GzDecoder::new(BufReader::new(f));
        let mut ar = tar::Archive::new(gz);
        if let Ok(entries) = ar.entries() {
            for e in entries.flatten().take(300) {
                if let Ok(p) = e.path() {
                    out.push_str(&p.to_string_lossy());
                    out.push('\n');
                }
                if out.len() >= cap {
                    break;
                }
            }
        }
    } else {
        let gz = GzDecoder::new(BufReader::new(f));
        let mut buf = Vec::new();
        let _ = gz.take(cap as u64).read_to_end(&mut buf);
        out.push_str(&decode_bytes(&buf));
    }
    out
}

fn extract_external_archive(
    path: &Path,
    ext: &str,
    cap: usize,
    cancel: Option<&AtomicBool>,
) -> String {
    let cmd = if ext == ".rar" {
        if let Some(unrar) = runtime::find_unrar() {
            let mut c = Command::new(unrar);
            c.args(["lb"]).arg(path);
            c
        } else if let Some(sz) = runtime::find_7zip() {
            let mut c = Command::new(sz);
            c.args(["l", "-ba"]).arg(path);
            c
        } else {
            return String::new();
        }
    } else if let Some(sz) = runtime::find_7zip() {
        let mut c = Command::new(sz);
        c.args(["l", "-ba"]).arg(path);
        c
    } else {
        return String::new();
    };
    match run_cmd_with_cancel_timeout(cmd, cancel, Duration::from_secs(12)) {
        Some(out) => truncate_utf8(&decode_bytes(&out), cap),
        None => String::new(),
    }
}

fn extract_dwg(path: &Path, cap: usize, cancel: Option<&AtomicBool>) -> String {
    let (tool, exe) = match runtime::find_dwg_converter() {
        Some(t) => t,
        None => return String::new(),
    };
    if tool == "LibreDWG" {
        let tmp_dxf = std::env::temp_dir().join(format!(
            "ss_dwg_{}_{}.dxf",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let mut cmd = Command::new(&exe);
        cmd.args(["-o"]).arg(&tmp_dxf).arg(path);
        let res = run_cmd_with_cancel_timeout(cmd, cancel, Duration::from_secs(15));
        let txt = if res.is_some() && tmp_dxf.is_file() {
            let b = read_capped(&tmp_dxf, TEXT_READ_CAP);
            parse_dxf(&decode_bytes(&b))
        } else {
            String::new()
        };
        let _ = std::fs::remove_file(&tmp_dxf);
        return truncate_utf8(&txt, cap);
    }
    String::new()
}

fn run_tesseract_ocr(path: &Path, cancel: Option<&AtomicBool>) -> String {
    let tess = match runtime::find_tesseract() {
        Some(p) => p,
        None => return String::new(),
    };
    let mut cmd = Command::new(tess);
    cmd.arg(path).arg("stdout");
    if let Some(td) = runtime::find_tessdata() {
        cmd.arg("--tessdata-dir").arg(&td);
        if td.join("chi_sim.traineddata").is_file() {
            cmd.args(["-l", "chi_sim+eng"]);
        } else {
            cmd.args(["-l", "eng"]);
        }
    }
    match run_cmd_with_cancel_timeout(cmd, cancel, Duration::from_secs(20)) {
        Some(out) => String::from_utf8_lossy(&out).into_owned(),
        None => String::new(),
    }
}
