export type ThemeMode = "light" | "dark";
export type LangMode = "zh" | "en";
export type NavTab = "overview" | "search" | "cleanup" | "indexes" | "settings";
export type SearchMode = "content" | "name";
export type SearchScope = "current" | "all";

export interface DriveInfo {
  name: string;
  mountPoint: string;
  totalBytes: number;
  usedBytes: number;
  availableBytes: number;
  fileSystem: string;
}

export interface FileNode {
  name: string;
  path: string;
  size: number;
  isDir: boolean;
  ext: string;
  modified: number;
  fileCount: number;
  children: FileNode[];
}

export interface ExtStat {
  ext: string;
  size: number;
  count: number;
}

export interface ScanProgressEvent {
  done: boolean;
  cancelled: boolean;
  root: string;
  totalSize: number;
  totalFiles: number;
  totalDirs: number;
  elapsedMs: number;
  filesPerSec: number;
  currentPath: string;
  activeDirs: string[];
  tree: FileNode;
  extStats: ExtStat[];
  categoryStats: CategoryStat[];
  error: string | null;
}

export interface CategoryStat {
  category: string;
  size: number;
  count: number;
}

export interface ScanResult {
  root: string;
  totalSize: number;
  totalFiles: number;
  totalDirs: number;
  elapsedMs: number;
  tree: FileNode;
  categoryStats: CategoryStat[];
}

export interface SearchHit {
  path: string;
  name: string;
  dir: string;
  ext: string;
  category: string;
  size: number;
  modified: number;
  snippet: string;
  score: number;
  sourceRoot: string;
  matchedBy: string;
  extractor: string;
}

export interface SearchResponse {
  hits: SearchHit[];
  totalHits: number;
  elapsedMs: number;
  query: string;
  mode: string;
  scope: string;
  coveringRoot: string | null;
  notice: string | null;
}

export interface IndexInfo {
  root: string;
  dbPath: string;
  docs: number;
  emptyDocs: number;
  bytes: number;
  builtAt: number;
  partial: boolean;
  stale: boolean;
}

export interface RecentFile {
  name: string;
  path: string;
  size: number;
  ok: boolean;
  extractor: string;
}

export interface BuildProgress {
  busy: boolean;
  cancelling: boolean;
  phase: "idle" | "counting" | "extracting" | "done" | "cancelled" | "error";
  root: string;
  seen: number;
  done: number;
  parsed: number;
  skipped: number;
  failed: number;
  currentFile: string;
  filesPerSec: number;
  etaSecs: number | null;
  recentFiles: RecentFile[];
  elapsedMs: number;
  error: string | null;
  notice: string | null;
}

export interface PreviewResponse {
  path: string;
  name: string;
  ext: string;
  category: string;
  size: number;
  modified: number;
  text: string;
  truncated: boolean;
  extractor: string;
  indexed: boolean;
  error: string | null;
}

export interface ExtensionGroup {
  id: string;
  labelZh: string;
  labelEn: string;
  engine: string;
  extensions: string[];
  ready: boolean;
}

export interface RuntimeCaps {
  pdfiumReady: boolean;
  pdfiumPath: string | null;
  dwgReady: boolean;
  dwgTool: string | null;
  ocrReady: boolean;
  ocrTool: string | null;
  tessdataReady: boolean;
  archiveReady: boolean;
  archiveTool: string | null;
  libreofficeReady: boolean;
  indexDir: string;
  supportedExtensions: ExtensionGroup[];
  totalExtensions: number;
}

export interface CleanupResult {
  movedCount: number;
  freedBytes: number;
  failed: string[];
}

export interface AppSettings {
  indexDir: string;
  ocrImages: boolean;
  ocrScannedPdf: boolean;
  maxOcrPages: number;
  maxFileMb: number;
  storeCapKb: number;
  perfMode: "eco" | "balanced" | "turbo";
}
