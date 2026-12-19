import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { open } from "@tauri-apps/plugin-dialog";
import type {
  AppSettings,
  BuildProgress,
  CleanupResult,
  DriveInfo,
  ExtStat,
  IndexInfo,
  PreviewResponse,
  RuntimeCaps,
  ScanProgressEvent,
  ScanResult,
  SearchResponse,
} from "../types";

export const isTauri = () => typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

export async function pickFolderDialog(): Promise<string | null> {
  if (!isTauri()) return null;
  const res = await open({ directory: true, multiple: false });
  return typeof res === "string" ? res : null;
}

export async function listDrives(): Promise<DriveInfo[]> {
  if (!isTauri()) {
    return [
      { name: "Local Disk (C:)", mountPoint: "C:\\", totalBytes: 256e9, usedBytes: 142e9, availableBytes: 114e9, fileSystem: "NTFS" },
      { name: "Data Drive (D:)", mountPoint: "D:\\", totalBytes: 1000e9, usedBytes: 612e9, availableBytes: 388e9, fileSystem: "NTFS" },
      { name: "Projects (E:)", mountPoint: "E:\\", totalBytes: 512e9, usedBytes: 280e9, availableBytes: 232e9, fileSystem: "NTFS" },
    ];
  }
  return invoke<DriveInfo[]>("list_drives");
}

export async function scanDirectory(path: string): Promise<ScanResult> {
  return invoke<ScanResult>("scan_directory", { path });
}

export async function startScan(path: string): Promise<void> {
  return invoke("start_scan", { path });
}

export async function cancelScan(): Promise<void> {
  return invoke("cancel_scan");
}

export async function onScanProgress(cb: (ev: ScanProgressEvent) => void): Promise<UnlistenFn> {
  return listen<ScanProgressEvent>("scan-progress", (e) => cb(e.payload));
}

export async function listIndexExtensions(): Promise<ExtStat[]> {
  if (!isTauri()) return [];
  return invoke<ExtStat[]>("list_index_extensions");
}

export async function startContentIndex(root: string): Promise<void> {
  return invoke("start_content_index", { root });
}

export async function cancelContentIndex(): Promise<void> {
  return invoke("cancel_content_index");
}

export async function getBuildProgress(): Promise<BuildProgress> {
  return invoke<BuildProgress>("get_build_progress");
}

export async function searchFiles(args: {
  root: string;
  query: string;
  mode: string;
  scope: string;
  extFilter?: string[] | null;
  limit?: number;
}): Promise<SearchResponse> {
  return invoke<SearchResponse>("search_files", {
    root: args.root,
    query: args.query,
    mode: args.mode,
    scope: args.scope,
    extFilter: args.extFilter ?? null,
    limit: args.limit ?? 200,
  });
}

export async function previewFile(path: string): Promise<PreviewResponse> {
  return invoke<PreviewResponse>("preview_file", { path });
}

export async function listIndexes(): Promise<IndexInfo[]> {
  if (!isTauri()) return [];
  return invoke<IndexInfo[]>("list_indexes");
}

export async function deleteIndex(dbPath: string): Promise<void> {
  return invoke("delete_index", { dbPath });
}

export async function getRuntimeCaps(): Promise<RuntimeCaps> {
  if (!isTauri()) {
    return {
      pdfiumReady: true,
      pdfiumPath: null,
      dwgReady: true,
      dwgTool: "LibreDWG",
      ocrReady: false,
      ocrTool: null,
      tessdataReady: true,
      archiveReady: true,
      archiveTool: "7z.exe",
      libreofficeReady: false,
      indexDir: "AppData\\Local\\SpaceSift",
      supportedExtensions: [],
      totalExtensions: 155,
    };
  }
  return invoke<RuntimeCaps>("get_runtime_caps");
}

export async function getSettings(): Promise<AppSettings> {
  if (!isTauri()) {
    return {
      indexDir: "data",
      ocrImages: false,
      ocrScannedPdf: true,
      maxOcrPages: 120,
      maxFileMb: 256,
      storeCapKb: 64,
      perfMode: "balanced",
    };
  }
  return invoke<AppSettings>("get_settings");
}

export async function saveSettings(settings: AppSettings): Promise<void> {
  return invoke("save_settings", { settings });
}

export async function trashFiles(paths: string[]): Promise<CleanupResult> {
  return invoke<CleanupResult>("trash_files", { paths });
}

export async function openInExplorer(path: string): Promise<void> {
  return invoke("open_in_explorer", { path });
}

export async function openFileDefault(path: string): Promise<void> {
  return invoke("open_file_default", { path });
}
