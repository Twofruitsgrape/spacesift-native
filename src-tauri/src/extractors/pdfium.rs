use std::ffi::{c_char, c_int, c_void, CString};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use libloading::Library;
use once_cell::sync::Lazy;

use crate::runtime;

// Minimal C-ABI bindings to pdfium.dll (optional runtime component, BSD-3-Clause)
type FnInitLibrary = unsafe extern "C" fn();
type FnLoadDocument = unsafe extern "C" fn(*const c_char, *const c_char) -> *mut c_void;
type FnCloseDocument = unsafe extern "C" fn(*mut c_void);
type FnGetPageCount = unsafe extern "C" fn(*mut c_void) -> c_int;
type FnLoadPage = unsafe extern "C" fn(*mut c_void, c_int) -> *mut c_void;
type FnClosePage = unsafe extern "C" fn(*mut c_void);
type FnTextLoadPage = unsafe extern "C" fn(*mut c_void) -> *mut c_void;
type FnTextClosePage = unsafe extern "C" fn(*mut c_void);
type FnTextCountChars = unsafe extern "C" fn(*mut c_void) -> c_int;
type FnTextGetText = unsafe extern "C" fn(*mut c_void, c_int, c_int, *mut u16) -> c_int;

struct PdfiumApi {
    _lib: Library,
    load_document: FnLoadDocument,
    close_document: FnCloseDocument,
    get_page_count: FnGetPageCount,
    load_page: FnLoadPage,
    close_page: FnClosePage,
    text_load_page: FnTextLoadPage,
    text_close_page: FnTextClosePage,
    text_count_chars: FnTextCountChars,
    text_get_text: FnTextGetText,
}

// PDFium requires single-threaded access
unsafe impl Send for PdfiumApi {}

static PDFIUM: Lazy<Mutex<Option<PdfiumApi>>> = Lazy::new(|| {
    let path = match runtime::find_pdfium() {
        Some(p) => p,
        None => return Mutex::new(None),
    };
    unsafe {
        let lib = match Library::new(&path) {
            Ok(l) => l,
            Err(_) => return Mutex::new(None),
        };
        let init: FnInitLibrary = match lib.get(b"FPDF_InitLibrary\0") {
            Ok(s) => *s,
            Err(_) => return Mutex::new(None),
        };
        let load_document: FnLoadDocument = match lib.get(b"FPDF_LoadDocument\0") {
            Ok(s) => *s,
            Err(_) => return Mutex::new(None),
        };
        let close_document: FnCloseDocument = match lib.get(b"FPDF_CloseDocument\0") {
            Ok(s) => *s,
            Err(_) => return Mutex::new(None),
        };
        let get_page_count: FnGetPageCount = match lib.get(b"FPDF_GetPageCount\0") {
            Ok(s) => *s,
            Err(_) => return Mutex::new(None),
        };
        let load_page: FnLoadPage = match lib.get(b"FPDF_LoadPage\0") {
            Ok(s) => *s,
            Err(_) => return Mutex::new(None),
        };
        let close_page: FnClosePage = match lib.get(b"FPDF_ClosePage\0") {
            Ok(s) => *s,
            Err(_) => return Mutex::new(None),
        };
        let text_load_page: FnTextLoadPage = match lib.get(b"FPDFText_LoadPage\0") {
            Ok(s) => *s,
            Err(_) => return Mutex::new(None),
        };
        let text_close_page: FnTextClosePage = match lib.get(b"FPDFText_ClosePage\0") {
            Ok(s) => *s,
            Err(_) => return Mutex::new(None),
        };
        let text_count_chars: FnTextCountChars = match lib.get(b"FPDFText_CountChars\0") {
            Ok(s) => *s,
            Err(_) => return Mutex::new(None),
        };
        let text_get_text: FnTextGetText = match lib.get(b"FPDFText_GetText\0") {
            Ok(s) => *s,
            Err(_) => return Mutex::new(None),
        };

        init();
        Mutex::new(Some(PdfiumApi {
            _lib: lib,
            load_document,
            close_document,
            get_page_count,
            load_page,
            close_page,
            text_load_page,
            text_close_page,
            text_count_chars,
            text_get_text,
        }))
    }
});

pub fn is_ready() -> bool {
    PDFIUM.lock().map(|g| g.is_some()).unwrap_or(false)
}

/// Extract text from a PDF using PDFium. Returns `(text, page_count)`.
/// On Windows, pass UTF-8 path (PDFium builds on Windows accept UTF-8 file paths).
/// If non-ASCII path fails, copy to an ASCII temp file transparently.
#[allow(dead_code)]
pub fn extract_text(path: &Path, max_chars: usize) -> Option<(String, usize)> {
    extract_text_cancellable(path, max_chars, None)
}

pub fn extract_text_cancellable(
    path: &Path,
    max_chars: usize,
    cancel: Option<&AtomicBool>,
) -> Option<(String, usize)> {
    if cancel.map(|c| c.load(Ordering::Relaxed)).unwrap_or(false) {
        return None;
    }
    let guard = PDFIUM.lock().ok()?;
    let api = guard.as_ref()?;

    let path_str = path.to_string_lossy().to_string();
    let mut temp_copy: Option<std::path::PathBuf> = None;

    let open_path = if path_str.is_ascii() {
        path_str.clone()
    } else {
        // Windows PDFium may use narrow fopen internally on some builds; fallback via temp ASCII path
        let tmp = std::env::temp_dir().join(format!(
            "ss_pdf_{}_{}.pdf",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        if std::fs::copy(path, &tmp).is_ok() {
            let s = tmp.to_string_lossy().to_string();
            temp_copy = Some(tmp);
            s
        } else {
            path_str.clone()
        }
    };

    let c_path = CString::new(open_path).ok()?;
    let mut out = String::new();
    let mut pages = 0usize;

    unsafe {
        let doc = (api.load_document)(c_path.as_ptr(), std::ptr::null());
        if !doc.is_null() {
            let n = (api.get_page_count)(doc);
            pages = n.max(0) as usize;
            let limit_pages = n.min(200);
            for i in 0..limit_pages {
                if cancel.map(|c| c.load(Ordering::Relaxed)).unwrap_or(false) {
                    break;
                }
                if out.len() >= max_chars {
                    break;
                }
                let page = (api.load_page)(doc, i);
                if page.is_null() {
                    continue;
                }
                let tp = (api.text_load_page)(page);
                if !tp.is_null() {
                    let count = (api.text_count_chars)(tp);
                    if count > 0 {
                        let to_read = count.min((max_chars.saturating_sub(out.len()) + 64) as i32);
                        let mut buf = vec![0u16; (to_read + 2) as usize];
                        let written = (api.text_get_text)(tp, 0, to_read, buf.as_mut_ptr());
                        if written > 1 {
                            let slice = &buf[..(written as usize - 1)];
                            let chunk = String::from_utf16_lossy(slice);
                            let cleaned = chunk.replace('\0', " ").replace('\r', "");
                            if !cleaned.trim().is_empty() {
                                if !out.is_empty() {
                                    out.push('\n');
                                }
                                out.push_str(cleaned.trim());
                            }
                        }
                    }
                    (api.text_close_page)(tp);
                }
                (api.close_page)(page);
            }
            (api.close_document)(doc);
        }
    }

    if let Some(tmp) = temp_copy {
        let _ = std::fs::remove_file(tmp);
    }

    if out.is_empty() {
        None
    } else {
        Some((out, pages))
    }
}
