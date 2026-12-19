import React, { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import {
  Search,
  HardDrive,
  Trash2,
  Database,
  Settings,
  LayoutDashboard,
  Sun,
  Moon,
  Minus,
  Square,
  X,
  FolderSearch,
  ArrowUp,
  Home,
  RefreshCw,
  StopCircle,
  CheckCircle2,
  AlertCircle,
  FolderOpen,
  ExternalLink,
  Check,
  Sparkles,
  FileText,
} from "lucide-react";

import logoLight from "./assets/logo-horizontal-light.svg";
import logoDark from "./assets/logo-horizontal-dark.svg";

import type {
  AppSettings,
  BuildProgress,
  DriveInfo,
  ExtStat,
  FileNode,
  IndexInfo,
  LangMode,
  NavTab,
  PreviewResponse,
  RuntimeCaps,
  ScanResult,
  SearchHit,
  SearchMode,
  SearchScope,
  ThemeMode,
} from "./types";
import * as api from "./utils/api";
import {
  buildHighlights,
  formatBytes,
  formatDate,
  splitHighlightTerms,
} from "./utils/format";
import { t } from "./utils/i18n";
import { collectExtStatsFromNode, filterTreeByExt, Treemap } from "./components/Treemap";
import { FileBadge } from "./components/FileBadge";
import { PreviewDrawer } from "./components/PreviewDrawer";
import { ContextMenu, type ContextMenuTarget } from "./components/ContextMenu";

export function App() {
  const [theme, setTheme] = useState<ThemeMode>(
    () => (localStorage.getItem("ss-theme") as ThemeMode) || "light"
  );
  const [lang, setLang] = useState<LangMode>(
    () => (localStorage.getItem("ss-lang") as LangMode) || "zh"
  );
  const [tab, setTab] = useState<NavTab>("search");

  const [drives, setDrives] = useState<DriveInfo[]>([]);
  const [rootPath, setRootPath] = useState<string>("");
  const [scanResult, setScanResult] = useState<ScanResult | null>(null);
  const [rootExtStats, setRootExtStats] = useState<ExtStat[]>([]);
  const [indexExtStats, setIndexExtStats] = useState<ExtStat[]>([]);
  const [scanning, setScanning] = useState(false);
  const [activeDirs, setActiveDirs] = useState<string[]>([]);
  const [scanCurrentPath, setScanCurrentPath] = useState<string>("");
  const [scanLiveStats, setScanLiveStats] = useState<{ files: number; size: number; speed: number } | undefined>(undefined);
  const [drillStack, setDrillStack] = useState<FileNode[]>([]);

  const [searchMode, setSearchMode] = useState<SearchMode>("content");
  const [searchScope, setSearchScope] = useState<SearchScope>("current");
  const [activeExt, setActiveExt] = useState<string | null>(null);
  const [query, setQuery] = useState<string>("");
  const [hits, setHits] = useState<SearchHit[]>([]);
  const [searchElapsed, setSearchElapsed] = useState<number>(0);
  const [searchNotice, setSearchNotice] = useState<string | null>(null);
  const [searching, setSearching] = useState(false);
  const [coveringRoot, setCoveringRoot] = useState<string | null>(null);

  const [selectedMap, setSelectedMap] = useState<Map<string, SearchHit>>(new Map());
  const [preview, setPreview] = useState<PreviewResponse | null>(null);
  const [previewLoading, setPreviewLoading] = useState(false);

  const [indexes, setIndexes] = useState<IndexInfo[]>([]);
  const [progress, setProgress] = useState<BuildProgress | null>(null);
  const [caps, setCaps] = useState<RuntimeCaps | null>(null);
  const [settings, setSettings] = useState<AppSettings | null>(null);
  const [savedToast, setSavedToast] = useState(false);
  const [confirmTrash, setConfirmTrash] = useState(false);
  const [contextMenu, setContextMenu] = useState<ContextMenuTarget | null>(null);
  const [toastMsg, setToastMsg] = useState<string | null>(null);

  const searchInputRef = useRef<HTMLInputElement>(null);
  const tr = t(lang);

  useEffect(() => {
    document.documentElement.setAttribute("data-theme", theme);
    localStorage.setItem("ss-theme", theme);
  }, [theme]);

  useEffect(() => {
    localStorage.setItem("ss-lang", lang);
  }, [lang]);

  // Global Ctrl+K shortcut to focus search bar
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "k") {
        e.preventDefault();
        searchInputRef.current?.focus();
        searchInputRef.current?.select();
      } else if (e.key === "Escape") {
        setPreview(null);
        setConfirmTrash(false);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  const showToast = useCallback((msg: string) => {
    setToastMsg(msg);
    setTimeout(() => setToastMsg((prev) => (prev === msg ? null : prev)), 3200);
  }, []);

  const refreshIndexes = useCallback(async () => {
    const list = await api.listIndexes();
    setIndexes(list);
    const exts = await api.listIndexExtensions();
    setIndexExtStats(exts);
  }, []);

  useEffect(() => {
    api.listDrives().then(setDrives).catch(() => {});
    api.getRuntimeCaps().then(setCaps).catch(() => {});
    api.getSettings().then(setSettings).catch(() => {});
    refreshIndexes().catch(() => {});
  }, [refreshIndexes]);

  // Subscribe to SpaceSniffer-style live streaming scan events from Rust
  useEffect(() => {
    if (!api.isTauri()) return;
    let unlisten: (() => void) | undefined;
    api.onScanProgress((ev) => {
      setScanResult({
        root: ev.root,
        totalSize: ev.totalSize,
        totalFiles: ev.totalFiles,
        totalDirs: ev.totalDirs,
        elapsedMs: ev.elapsedMs,
        tree: ev.tree,
        categoryStats: ev.categoryStats,
      });
      setRootExtStats(ev.extStats);
      setActiveDirs(ev.activeDirs);
      setScanCurrentPath(ev.currentPath);
      setScanLiveStats({
        files: ev.totalFiles,
        size: ev.totalSize,
        speed: ev.filesPerSec,
      });
      setScanning(!ev.done);
      if (ev.done) {
        if (ev.error) {
          showToast(ev.error);
        } else {
          showToast(
            `${ev.cancelled ? "Stopped · " : ""}${ev.totalFiles.toLocaleString()} files · ${formatBytes(ev.totalSize)} · ${(ev.elapsedMs / 1000).toFixed(1)}s`
          );
        }
      }
    }).then((fn) => {
      unlisten = fn;
    });
    return () => {
      if (unlisten) unlisten();
    };
  }, [showToast]);

  // Poll indexing progress while busy
  useEffect(() => {
    if (!api.isTauri()) return;
    let timer: number | undefined;
    const poll = async () => {
      try {
        const p = await api.getBuildProgress();
        setProgress(p);
        if (p.busy) {
          timer = window.setTimeout(poll, 350);
        } else if (p.phase === "done") {
          refreshIndexes();
        }
      } catch {
        // ignore
      }
    };
    if (progress?.busy) {
      timer = window.setTimeout(poll, 300);
    }
    return () => {
      if (timer) window.clearTimeout(timer);
    };
  }, [progress?.busy, refreshIndexes]);

  const activeNode = useMemo(() => {
    if (!scanResult) return null;
    if (drillStack.length === 0) return scanResult.tree;
    return drillStack[drillStack.length - 1];
  }, [scanResult, drillStack]);

  // Dynamic extension pills based on scope & current drill-down folder (sorted by size desc)
  const visibleExtStats = useMemo<ExtStat[]>(() => {
    if (searchScope === "all") return indexExtStats;
    if (!activeNode) return [];
    if (drillStack.length === 0) return rootExtStats;
    return collectExtStatsFromNode(activeNode);
  }, [searchScope, indexExtStats, activeNode, drillStack.length, rootExtStats]);

  // Treemap tree synchronized with selected extension pill
  const displayTreeNode = useMemo<FileNode | null>(() => {
    if (!activeNode) return null;
    if (!activeExt) return activeNode;
    return (
      filterTreeByExt(activeNode, activeExt) ?? {
        ...activeNode,
        size: 0,
        fileCount: 0,
        children: [],
      }
    );
  }, [activeNode, activeExt]);

  const handleScan = useCallback(
    async (targetPath?: string) => {
      const p = targetPath ?? rootPath;
      if (!p || !api.isTauri()) return;
      setRootPath(p);
      setDrillStack([]);
      setActiveExt(null);
      setScanning(true);
      setScanCurrentPath(p);
      setTab("search");
      try {
        await api.startScan(p);
      } catch (err) {
        setScanning(false);
        showToast(String(err));
      }
    },
    [rootPath, showToast]
  );

  const handlePickFolder = useCallback(async () => {
    const picked = await api.pickFolderDialog();
    if (picked) {
      setRootPath(picked);
      await handleScan(picked);
    }
  }, [handleScan]);

  const handleBuildIndex = useCallback(
    async (target?: string) => {
      const r = target ?? rootPath;
      if (!r) {
        showToast(lang === "zh" ? "请先选择一个目录" : "Please pick a folder first");
        return;
      }
      try {
        await api.startContentIndex(r);
        const p = await api.getBuildProgress();
        setProgress(p);
      } catch (err) {
        showToast(String(err));
      }
    },
    [rootPath, lang, showToast]
  );

  const handleRunSearch = useCallback(
    async (overrideExt?: string | null, overrideMode?: SearchMode, overrideScope?: SearchScope) => {
      if (!api.isTauri()) return;
      const extVal = overrideExt !== undefined ? overrideExt : activeExt;
      const m = overrideMode ?? searchMode;
      const s = overrideScope ?? searchScope;
      if (!query.trim() && !extVal && s === "current" && !rootPath) {
        return;
      }
      setSearching(true);
      try {
        const res = await api.searchFiles({
          root: rootPath,
          query: query.trim(),
          mode: m,
          scope: s,
          extFilter: extVal ? [extVal] : null,
          limit: 200,
        });
        setHits(res.hits);
        setSearchElapsed(res.elapsedMs);
        setSearchNotice(res.notice);
        setCoveringRoot(res.coveringRoot);
      } catch (err) {
        showToast(String(err));
      } finally {
        setSearching(false);
      }
    },
    [activeExt, searchMode, searchScope, query, rootPath, showToast]
  );

  const handlePreview = useCallback(async (path: string) => {
    setPreviewLoading(true);
    try {
      const p = await api.previewFile(path);
      setPreview(p);
    } catch (err) {
      showToast(String(err));
    } finally {
      setPreviewLoading(false);
    }
  }, [showToast]);

  const toggleSelectHit = useCallback((hit: SearchHit) => {
    setSelectedMap((prev) => {
      const next = new Map(prev);
      if (next.has(hit.path)) next.delete(hit.path);
      else next.set(hit.path, hit);
      return next;
    });
  }, []);

  const selectedBytes = useMemo(() => {
    let sum = 0;
    selectedMap.forEach((v) => (sum += v.size));
    return sum;
  }, [selectedMap]);

  const handleExecuteTrash = useCallback(async () => {
    const paths = Array.from(selectedMap.keys());
    if (paths.length === 0) return;
    setConfirmTrash(false);
    try {
      const res = await api.trashFiles(paths);
      setSelectedMap(new Map());
      setHits((prev) => prev.filter((h) => !paths.includes(h.path)));
      showToast(
        lang === "zh"
          ? `已移入回收站 ${res.movedCount} 项，释放 ${formatBytes(res.freedBytes)}`
          : `Moved ${res.movedCount} items to Recycle Bin (${formatBytes(res.freedBytes)})`
      );
      if (res.failed.length > 0) {
        showToast(`${res.failed.length} failed`);
      }
    } catch (err) {
      showToast(String(err));
    }
  }, [selectedMap, lang, showToast]);

  const handleSaveSettings = useCallback(async () => {
    if (!settings) return;
    try {
      await api.saveSettings(settings);
      setSavedToast(true);
      setTimeout(() => setSavedToast(false), 2000);
      api.getRuntimeCaps().then(setCaps).catch(() => {});
    } catch (err) {
      showToast(String(err));
    }
  }, [settings, showToast]);

  const queryTerms = useMemo(() => splitHighlightTerms(query), [query]);

  // Native window control handlers
  const winMin = () => api.isTauri() && getCurrentWindow().minimize();
  const winMax = () => api.isTauri() && getCurrentWindow().toggleMaximize();
  const winClose = () => api.isTauri() && getCurrentWindow().close();

  const totalIndexedDocs = useMemo(() => indexes.reduce((a, b) => a + b.docs, 0), [indexes]);
  const pct =
    progress && progress.seen > 0
      ? Math.min(100, Math.round((progress.done / progress.seen) * 100))
      : 0;

  return (
    <div
      onContextMenu={(e) => e.preventDefault()}
      className="flex h-screen w-screen flex-col overflow-hidden"
      style={{ background: "var(--bg-window)", color: "var(--text-primary)" }}
    >
      {/* Frameless Windows 11 Fluent 2 Titlebar */}
      <header
        data-tauri-drag-region
        className="flex h-[56px] shrink-0 items-center justify-between gap-4 px-3"
        style={{
          background: "var(--bg-mica)",
          borderBottom: "1px solid var(--border-subtle)",
        }}
      >
        {/* Top-left: User's Horizontal SVG Logo (auto light/dark transparent) */}
        <div
          data-tauri-drag-region
          className="flex w-[224px] shrink-0 items-center pl-1"
        >
          <img
            src={theme === "dark" ? logoDark : logoLight}
            alt="SpaceSift"
            className="pointer-events-none h-[34px] w-auto select-none object-contain"
          />
        </div>

        {/* Center Search Bar */}
        <div className="flex max-w-[680px] flex-1 items-center gap-2">
          <div
            className="flex h-[36px] flex-1 items-center rounded-full pl-3.5 pr-1 transition-all focus-within:ring-2"
            style={{
              background: "var(--bg-surface)",
              border: "1px solid var(--border-strong)",
              boxShadow: "0 1px 2px rgba(15,23,42,0.03)",
              ["--tw-ring-color" as string]: "rgba(37,99,235,0.28)",
            }}
          >
            <Search size={15} className="mr-2 shrink-0" style={{ color: "var(--text-muted)" }} />
            <input
              ref={searchInputRef}
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter") {
                  setTab("search");
                  handleRunSearch();
                }
              }}
              placeholder={tr.searchPlaceholder}
              className="selectable h-full w-full bg-transparent text-[13px] outline-none"
              style={{ color: "var(--text-primary)" }}
            />
            {query && (
              <button
                onClick={() => setQuery("")}
                className="mr-1 rounded-full p-1 hover:opacity-80"
                style={{ color: "var(--text-muted)" }}
              >
                <X size={13} />
              </button>
            )}
            <div
              className="flex shrink-0 items-center rounded-full p-0.5 text-[11.5px] font-medium"
              style={{ background: "var(--bg-surface-subtle)", border: "1px solid var(--border-subtle)" }}
            >
              <button
                onClick={() => {
                  setSearchMode("name");
                  if (query.trim() || activeExt) handleRunSearch(activeExt, "name");
                }}
                className="rounded-full px-2.5 py-0.5 transition-all"
                style={{
                  background: searchMode === "name" ? "var(--bg-active-pill)" : "transparent",
                  color: searchMode === "name" ? "var(--accent-text)" : "var(--text-muted)",
                }}
              >
                {tr.modeName}
              </button>
              <button
                onClick={() => {
                  setSearchMode("content");
                  if (query.trim() || activeExt) handleRunSearch(activeExt, "content");
                }}
                className="rounded-full px-2.5 py-0.5 transition-all"
                style={{
                  background: searchMode === "content" ? "var(--bg-active-pill)" : "transparent",
                  color: searchMode === "content" ? "var(--accent-text)" : "var(--text-muted)",
                }}
              >
                {tr.modeContent}
              </button>
            </div>
          </div>
          <button
            onClick={() => {
              setTab("search");
              handleRunSearch();
            }}
            className="h-[36px] shrink-0 rounded-full px-4 text-[12.5px] font-medium text-white transition-colors"
            style={{ background: "var(--accent-primary)" }}
          >
            {searching ? "…" : lang === "zh" ? "搜索" : "Search"}
          </button>
        </div>

        {/* Right Toolbar: EN/中 + Theme Toggle + Native Windows Controls */}
        <div className="flex shrink-0 items-center gap-1.5">
          <button
            onClick={() => setLang((l) => (l === "zh" ? "en" : "zh"))}
            className="h-8 rounded-lg px-2.5 text-[12px] font-semibold transition-colors hover:opacity-85"
            style={{
              background: "var(--bg-surface)",
              border: "1px solid var(--border-subtle)",
              color: "var(--text-secondary)",
            }}
            title="Switch language"
          >
            {lang === "zh" ? "EN / 中" : "中 / EN"}
          </button>
          <button
            onClick={() => setTheme((th) => (th === "light" ? "dark" : "light"))}
            className="flex h-8 w-8 items-center justify-center rounded-lg transition-colors hover:opacity-85"
            style={{
              background: "var(--bg-surface)",
              border: "1px solid var(--border-subtle)",
              color: "var(--text-secondary)",
            }}
            title={theme === "light" ? "Switch to dark theme" : "Switch to light theme"}
          >
            {theme === "light" ? <Moon size={15} /> : <Sun size={15} />}
          </button>
          <div className="ml-2 flex items-center">
            <button
              onClick={winMin}
              className="flex h-8 w-9 items-center justify-center rounded-md transition-colors hover:bg-black/10"
              style={{ color: "var(--text-secondary)" }}
            >
              <Minus size={14} />
            </button>
            <button
              onClick={winMax}
              className="flex h-8 w-9 items-center justify-center rounded-md transition-colors hover:bg-black/10"
              style={{ color: "var(--text-secondary)" }}
            >
              <Square size={11} />
            </button>
            <button
              onClick={winClose}
              className="flex h-8 w-9 items-center justify-center rounded-md transition-colors hover:bg-red-500 hover:text-white"
              style={{ color: "var(--text-secondary)" }}
            >
              <X size={14} />
            </button>
          </div>
        </div>
      </header>

      {/* Main Shell */}
      <div className="flex min-h-0 flex-1 overflow-hidden">
        {/* Left Mica Navigation Sidebar */}
        <aside
          className="flex w-[228px] shrink-0 flex-col justify-between p-3"
          style={{
            background: "var(--bg-mica)",
            borderRight: "1px solid var(--border-subtle)",
          }}
        >
          <nav className="flex flex-col gap-1">
            {(
              [
                { id: "overview", icon: LayoutDashboard, label: tr.navOverview },
                { id: "search", icon: FolderSearch, label: tr.navSearch },
                { id: "cleanup", icon: Trash2, label: tr.navCleanup, badge: selectedMap.size || undefined },
                { id: "indexes", icon: Database, label: tr.navIndexes, badge: indexes.length || undefined },
                { id: "settings", icon: Settings, label: tr.navSettings },
              ] as const
            ).map((item) => {
              const Icon = item.icon;
              const active = tab === item.id;
              return (
                <button
                  key={item.id}
                  onClick={() => setTab(item.id)}
                  className="relative flex items-center gap-2.5 rounded-lg px-3 py-2 text-[13px] font-medium transition-all"
                  style={{
                    background: active ? "var(--bg-active-pill)" : "transparent",
                    color: active ? "var(--accent-text)" : "var(--text-secondary)",
                  }}
                >
                  {active && (
                    <span
                      className="absolute left-0 top-1/2 h-4 w-[3px] -translate-y-1/2 rounded-r-full"
                      style={{ background: "var(--accent-primary)" }}
                    />
                  )}
                  <Icon size={16} />
                  <span className="truncate">{item.label}</span>
                  {"badge" in item && item.badge ? (
                    <span
                      className="ml-auto rounded-full px-1.5 py-0.5 text-[10.5px] font-semibold tabular-nums"
                      style={{
                        background: active ? "var(--accent-primary)" : "var(--bg-surface)",
                        color: active ? "#fff" : "var(--text-muted)",
                        border: active ? "none" : "1px solid var(--border-subtle)",
                      }}
                    >
                      {item.badge}
                    </span>
                  ) : null}
                </button>
              );
            })}
          </nav>

          {/* Drives List */}
          <div className="mt-4 border-t pt-3" style={{ borderColor: "var(--border-subtle)" }}>
            <div
              className="mb-2 px-1 text-[11px] font-semibold uppercase tracking-wider"
              style={{ color: "var(--text-muted)" }}
            >
              {tr.drives}
            </div>
            <div className="flex flex-col gap-2">
              {drives.map((d) => {
                const ratio = d.totalBytes > 0 ? Math.min(100, Math.round((d.usedBytes / d.totalBytes) * 100)) : 0;
                const active = rootPath.toLowerCase().startsWith(d.mountPoint.toLowerCase());
                return (
                  <button
                    key={d.mountPoint}
                    onClick={() => handleScan(d.mountPoint)}
                    className="rounded-lg p-2 text-left transition-colors"
                    style={{
                      background: active ? "var(--bg-surface)" : "transparent",
                      border: `1px solid ${active ? "var(--border-strong)" : "transparent"}`,
                    }}
                  >
                    <div className="flex items-center justify-between text-[12px]">
                      <span className="flex items-center gap-1.5 font-medium" style={{ color: "var(--text-primary)" }}>
                        <HardDrive size={13} style={{ color: "var(--accent-cyan)" }} />
                        <span className="truncate">{d.name}</span>
                      </span>
                      <span className="text-[10.5px] tabular-nums" style={{ color: "var(--text-muted)" }}>
                        {ratio}%
                      </span>
                    </div>
                    <div
                      className="mt-1.5 h-1.5 w-full overflow-hidden rounded-full"
                      style={{ background: "var(--border-subtle)" }}
                    >
                      <div
                        className="h-full rounded-full transition-all"
                        style={{
                          width: `${ratio}%`,
                          background: "linear-gradient(90deg, var(--accent-primary), var(--accent-cyan))",
                        }}
                      />
                    </div>
                    <div className="mt-1 flex justify-between text-[10.5px] tabular-nums" style={{ color: "var(--text-muted)" }}>
                      <span>{formatBytes(d.usedBytes)} used</span>
                      <span>{formatBytes(d.totalBytes)}</span>
                    </div>
                  </button>
                );
              })}
            </div>
          </div>
        </aside>

        {/* Main Workspace Area */}
        <main className="flex min-w-0 flex-1 flex-col overflow-hidden p-3">
          {/* Live Indexing Progress Banner */}
          {progress && (progress.busy || progress.phase === "done" || progress.phase === "cancelled") && (
            <div
              className="fluent-card mb-3 flex shrink-0 items-center gap-3 rounded-xl px-3.5 py-2 text-xs"
            >
              {progress.busy ? (
                <RefreshCw size={14} className="animate-spin shrink-0" style={{ color: progress.cancelling ? "var(--warn-text)" : "var(--accent-primary)" }} />
              ) : (
                <CheckCircle2 size={14} className="shrink-0" style={{ color: progress.phase === "cancelled" ? "var(--warn-text)" : "var(--success-text)" }} />
              )}
              <div className="min-w-0 flex-1">
                <div className="flex items-center justify-between gap-2">
                  <span className="truncate font-medium">
                    {progress.busy
                      ? progress.cancelling
                        ? (lang === "zh" ? "正在停止并保存已完成的索引…" : "Stopping & saving completed batch…")
                        : progress.phase === "counting"
                          ? tr.counting
                          : `${tr.extracting} (${progress.done.toLocaleString()}/${progress.seen.toLocaleString()})${
                              progress.filesPerSec > 0 ? ` · ${progress.filesPerSec.toFixed(0)}/s` : ""
                            }${
                              progress.etaSecs !== null && progress.etaSecs > 0
                                ? ` · ETA ${progress.etaSecs >= 60 ? `${Math.floor(progress.etaSecs / 60)}m${progress.etaSecs % 60}s` : `${progress.etaSecs}s`}`
                                : ""
                            }${progress.currentFile ? ` · ${progress.currentFile}` : ""}`
                      : progress.phase === "cancelled"
                        ? `${lang === "zh" ? "已停止" : "Cancelled"} · ${tr.parsed} ${progress.parsed} · ${tr.skipped} ${progress.skipped} (${(progress.elapsedMs / 1000).toFixed(1)}s)`
                        : `${tr.indexDone} · ${tr.parsed} ${progress.parsed} · ${tr.skipped} ${progress.skipped} · ${tr.failed} ${progress.failed} (${(progress.elapsedMs / 1000).toFixed(1)}s)`}
                  </span>
                  {progress.busy && <span className="tabular-nums font-semibold" style={{ color: "var(--accent-text)" }}>{pct}%</span>}
                </div>
                {progress.busy && (
                  <div className="mt-1.5 h-1.5 w-full overflow-hidden rounded-full" style={{ background: "var(--border-subtle)" }}>
                    <div
                      className="h-full rounded-full transition-all"
                      style={{
                        width: `${pct}%`,
                        background: progress.cancelling
                          ? "var(--warn-text)"
                          : "linear-gradient(90deg, var(--accent-primary), var(--accent-cyan))",
                      }}
                    />
                  </div>
                )}
              </div>
              {progress.busy ? (
                <button
                  disabled={progress.cancelling}
                  onClick={async () => {
                    setProgress((prev) => (prev ? { ...prev, cancelling: true } : prev));
                    await api.cancelContentIndex();
                  }}
                  className="inline-flex shrink-0 items-center gap-1 rounded-lg px-2.5 py-1 font-medium disabled:opacity-55"
                  style={{ background: "var(--danger-bg)", color: "var(--danger-text)" }}
                >
                  <StopCircle size={13} />
                  {progress.cancelling ? (lang === "zh" ? "停止中…" : "Stopping…") : tr.stopIndexBtn}
                </button>
              ) : (
                <button
                  onClick={() => setProgress(null)}
                  className="rounded p-1 hover:opacity-70"
                  style={{ color: "var(--text-muted)" }}
                >
                  <X size={13} />
                </button>
              )}
            </div>
          )}

          {/* TAB: CONTENT SEARCH (DEFAULT STYLE A SPLIT: CENTER TREEMAP + RIGHT RESULTS) */}
          {tab === "search" && (
            <div className="flex min-h-0 flex-1 gap-3 overflow-hidden">
              {/* Center Pane: Filter Bar + Directory Actions + Treemap */}
              <section className="fluent-card flex min-w-0 flex-[1.2] flex-col overflow-hidden rounded-2xl p-3">
                {/* Dynamic Extension Pills (sorted by size desc, wraps cleanly) & Scope Toggle */}
                <div className="mb-2.5 flex items-start justify-between gap-2">
                  <div className="flex max-h-[96px] min-w-0 flex-1 flex-wrap items-center gap-1.5 overflow-y-auto pr-1">
                    <button
                      onClick={() => {
                        setActiveExt(null);
                        if (query.trim()) handleRunSearch(null);
                        else setHits([]);
                      }}
                      className="rounded-full px-2.5 py-1 text-[11.5px] font-medium transition-all"
                      style={{
                        background: activeExt === null ? "var(--accent-primary)" : "var(--bg-surface-subtle)",
                        color: activeExt === null ? "#fff" : "var(--text-secondary)",
                        border: `1px solid ${activeExt === null ? "var(--accent-primary)" : "var(--border-subtle)"}`,
                      }}
                    >
                      {lang === "zh" ? "全部" : "All"}
                    </button>
                    {visibleExtStats.map((es) => {
                      const active = activeExt === es.ext;
                      return (
                        <button
                          key={es.ext}
                          onClick={() => {
                            const next = active ? null : es.ext;
                            setActiveExt(next);
                            handleRunSearch(next);
                          }}
                          title={`${es.ext} · ${formatBytes(es.size)} · ${es.count.toLocaleString()} files`}
                          className="inline-flex items-center gap-1 rounded-full px-2.5 py-1 text-[11px] font-medium transition-all"
                          style={{
                            background: active ? "var(--accent-primary)" : "var(--bg-surface-subtle)",
                            color: active ? "#fff" : "var(--text-secondary)",
                            border: `1px solid ${active ? "var(--accent-primary)" : "var(--border-subtle)"}`,
                          }}
                        >
                          <span className="font-mono">{es.ext}</span>
                          <span
                            className="text-[10px] tabular-nums opacity-70"
                            style={{ color: active ? "#e0f2fe" : "var(--text-muted)" }}
                          >
                            {es.count}
                          </span>
                        </button>
                      );
                    })}
                  </div>
                  <div
                    className="flex shrink-0 items-center rounded-full p-0.5 text-[11.5px] font-medium"
                    style={{ background: "var(--bg-surface-subtle)", border: "1px solid var(--border-subtle)" }}
                  >
                    <button
                      onClick={() => {
                        setSearchScope("current");
                        setActiveExt(null);
                        if (query.trim()) handleRunSearch(null, searchMode, "current");
                      }}
                      className="rounded-full px-2.5 py-0.5 transition-all"
                      style={{
                        background: searchScope === "current" ? "var(--bg-surface)" : "transparent",
                        color: searchScope === "current" ? "var(--text-primary)" : "var(--text-muted)",
                        boxShadow: searchScope === "current" ? "var(--shadow-card)" : "none",
                      }}
                    >
                      {tr.scopeCurrent}
                    </button>
                    <button
                      onClick={() => {
                        setSearchScope("all");
                        setActiveExt(null);
                        api.listIndexExtensions().then(setIndexExtStats).catch(() => {});
                        if (query.trim()) handleRunSearch(null, searchMode, "all");
                      }}
                      className="rounded-full px-2.5 py-0.5 transition-all"
                      style={{
                        background: searchScope === "all" ? "var(--bg-surface)" : "transparent",
                        color: searchScope === "all" ? "var(--text-primary)" : "var(--text-muted)",
                        boxShadow: searchScope === "all" ? "var(--shadow-card)" : "none",
                      }}
                    >
                      {tr.scopeAll}
                    </button>
                  </div>
                </div>

                {/* Folder Path Bar + Scan / Build Index Actions */}
                <div
                  className="mb-2.5 flex items-center gap-2 rounded-xl px-2.5 py-1.5"
                  style={{ background: "var(--bg-surface-subtle)", border: "1px solid var(--border-subtle)" }}
                >
                  <button
                    onClick={handlePickFolder}
                    className="inline-flex shrink-0 items-center gap-1 rounded-lg px-2.5 py-1 text-[12px] font-medium transition-colors"
                    style={{
                      background: "var(--bg-surface)",
                      border: "1px solid var(--border-strong)",
                      color: "var(--text-primary)",
                    }}
                  >
                    <FolderOpen size={13} />
                    {tr.pickFolder}
                  </button>
                  <input
                    value={rootPath}
                    onChange={(e) => setRootPath(e.target.value)}
                    placeholder="D:\Projects"
                    className="selectable min-w-0 flex-1 bg-transparent font-mono text-[12px] outline-none"
                    style={{ color: "var(--text-secondary)" }}
                  />
                  {scanning ? (
                    <button
                      onClick={() => api.cancelScan()}
                      className="inline-flex shrink-0 items-center gap-1 rounded-lg px-2.5 py-1 text-[12px] font-medium transition-colors"
                      style={{
                        background: "var(--danger-bg)",
                        color: "var(--danger-text)",
                      }}
                    >
                      <StopCircle size={12} />
                      {tr.stopIndexBtn}
                    </button>
                  ) : (
                    <button
                      onClick={() => handleScan()}
                      disabled={!rootPath}
                      className="inline-flex shrink-0 items-center gap-1 rounded-lg px-2.5 py-1 text-[12px] font-medium transition-colors disabled:opacity-45"
                      style={{
                        background: "var(--bg-surface)",
                        border: "1px solid var(--border-subtle)",
                        color: "var(--text-primary)",
                      }}
                    >
                      <RefreshCw size={12} />
                      {tr.scanBtn}
                    </button>
                  )}
                  <button
                    onClick={() => handleBuildIndex()}
                    disabled={!rootPath || Boolean(progress?.busy)}
                    className="inline-flex shrink-0 items-center gap-1 rounded-lg px-2.5 py-1 text-[12px] font-medium text-white transition-colors disabled:opacity-45"
                    style={{ background: "var(--accent-primary)" }}
                  >
                    <Sparkles size={12} />
                    {tr.buildIndexBtn}
                  </button>
                </div>

                {/* Treemap Header / Breadcrumb */}
                {scanResult && (
                  <div className="mb-1.5 flex items-center justify-between text-[11.5px]" style={{ color: "var(--text-muted)" }}>
                    <div className="flex min-w-0 items-center gap-1.5 truncate font-mono">
                      <span className="truncate">{activeNode?.path}</span>
                      <span className="shrink-0 tabular-nums">
                        · {formatBytes(activeNode?.size ?? 0)} · {(activeNode?.fileCount ?? 0).toLocaleString()} files
                      </span>
                    </div>
                    {drillStack.length > 0 && (
                      <div className="flex shrink-0 items-center gap-1">
                        <button
                          onClick={() => setDrillStack((s) => s.slice(0, -1))}
                          className="inline-flex items-center gap-1 rounded px-2 py-0.5 hover:opacity-80"
                          style={{ background: "var(--bg-surface-subtle)", color: "var(--text-secondary)" }}
                        >
                          <ArrowUp size={11} />
                          {tr.upOneLevel}
                        </button>
                        <button
                          onClick={() => setDrillStack([])}
                          className="inline-flex items-center gap-1 rounded px-2 py-0.5 hover:opacity-80"
                          style={{ background: "var(--bg-surface-subtle)", color: "var(--text-secondary)" }}
                        >
                          <Home size={11} />
                          {tr.backToRoot}
                        </button>
                      </div>
                    )}
                  </div>
                )}

                {/* Interactive Squarified Nested Treemap Canvas */}
                <div className="min-h-0 flex-1 overflow-hidden rounded-xl">
                  {displayTreeNode ? (
                    <Treemap
                      node={displayTreeNode}
                      theme={theme}
                      activeExt={activeExt}
                      scanning={scanning}
                      activeDirs={activeDirs}
                      scanPath={scanCurrentPath}
                      scanStats={scanLiveStats}
                      onStopScan={() => api.cancelScan()}
                      onDrillDown={(node) => setDrillStack((s) => [...s, node])}
                      onSelectFile={(node) => handlePreview(node.path)}
                      onContextMenuNode={(e, node) =>
                        setContextMenu({
                          x: e.clientX,
                          y: e.clientY,
                          path: node.path,
                          name: node.name,
                          isDir: node.isDir,
                          size: node.size,
                          ext: node.ext,
                        })
                      }
                    />
                  ) : (
                    <div
                      className="flex h-full flex-col items-center justify-center rounded-xl border border-dashed p-8 text-center"
                      style={{ borderColor: "var(--border-strong)", background: "var(--bg-surface-subtle)" }}
                    >
                      <HardDrive size={36} className="mb-3 opacity-50" style={{ color: "var(--accent-primary)" }} />
                      <div className="text-sm font-semibold" style={{ color: "var(--text-primary)" }}>
                        {tr.emptyTreemapTitle}
                      </div>
                      <div className="mt-1.5 max-w-sm text-xs leading-relaxed" style={{ color: "var(--text-muted)" }}>
                        {tr.emptyTreemapSub}
                      </div>
                      <button
                        onClick={handlePickFolder}
                        className="mt-4 inline-flex items-center gap-1.5 rounded-full px-4 py-2 text-xs font-medium text-white"
                        style={{ background: "var(--accent-primary)" }}
                      >
                        <FolderOpen size={14} />
                        {tr.pickFolder}
                      </button>
                    </div>
                  )}
                </div>
              </section>

              {/* Right Pane: Two-line Highlighted Search Results + Sticky Clean Selected */}
              <section className="fluent-card flex w-[410px] shrink-0 flex-col overflow-hidden rounded-2xl">
                <div
                  className="flex shrink-0 items-center justify-between px-4 py-3"
                  style={{ borderBottom: "1px solid var(--border-subtle)" }}
                >
                  <div>
                    <h2 className="text-[14px] font-semibold" style={{ color: "var(--text-primary)" }}>
                      {tr.searchResults}
                    </h2>
                    <div className="mt-0.5 text-[11.5px] tabular-nums" style={{ color: "var(--text-muted)" }}>
                      {hits.length} {tr.hits} · {searchElapsed} ms
                      {coveringRoot && searchScope === "current" && (
                        <span className="ml-1.5 opacity-80">({coveringRoot})</span>
                      )}
                    </div>
                  </div>
                  {hits.length > 0 && (
                    <div className="flex items-center gap-1.5 text-[11.5px]">
                      <button
                        onClick={() => {
                          const next = new Map(selectedMap);
                          hits.forEach((h) => next.set(h.path, h));
                          setSelectedMap(next);
                        }}
                        className="rounded-md px-2 py-1 hover:opacity-80"
                        style={{ background: "var(--bg-surface-subtle)", color: "var(--text-secondary)" }}
                      >
                        {tr.selectAll}
                      </button>
                      <button
                        onClick={() => setSelectedMap(new Map())}
                        className="rounded-md px-2 py-1 hover:opacity-80"
                        style={{ background: "var(--bg-surface-subtle)", color: "var(--text-secondary)" }}
                      >
                        {tr.clearSelection}
                      </button>
                    </div>
                  )}
                </div>

                {/* Result Cards List */}
                <div className="min-h-0 flex-1 overflow-y-auto p-2.5">
                  {searchNotice && hits.length === 0 && (
                    <div
                      className="mb-2 flex items-start gap-2 rounded-xl p-3 text-xs"
                      style={{ background: "var(--warn-bg)", color: "var(--warn-text)" }}
                    >
                      <AlertCircle size={15} className="mt-0.5 shrink-0" />
                      <span>{searchNotice}</span>
                    </div>
                  )}

                  {hits.length === 0 ? (
                    <div className="flex h-full flex-col items-center justify-center px-6 text-center">
                      <FileText size={32} className="mb-2.5 opacity-40" style={{ color: "var(--accent-cyan)" }} />
                      <div className="text-[13px] font-semibold" style={{ color: "var(--text-primary)" }}>
                        {tr.emptySearchTitle}
                      </div>
                      <div className="mt-1.5 text-[11.5px] leading-relaxed" style={{ color: "var(--text-muted)" }}>
                        {tr.emptySearchSub}
                      </div>
                    </div>
                  ) : (
                    <div className="flex flex-col gap-2">
                      {hits.map((hit) => {
                        const checked = selectedMap.has(hit.path);
                        const parts = buildHighlights(hit.snippet || hit.dir, queryTerms);
                        return (
                          <div
                            key={hit.path}
                            onClick={() => handlePreview(hit.path)}
                            onContextMenu={(e) => {
                              e.preventDefault();
                              e.stopPropagation();
                              setContextMenu({
                                x: e.clientX,
                                y: e.clientY,
                                path: hit.path,
                                name: hit.name,
                                isDir: false,
                                size: hit.size,
                                ext: hit.ext,
                              });
                            }}
                            className="group flex cursor-pointer items-start gap-2.5 rounded-xl p-2.5 transition-all"
                            style={{
                              background: checked ? "var(--bg-active-pill)" : "var(--bg-surface-subtle)",
                              border: `1px solid ${checked ? "var(--accent-primary)" : "var(--border-subtle)"}`,
                            }}
                          >
                            <button
                              onClick={(e) => {
                                e.stopPropagation();
                                toggleSelectHit(hit);
                              }}
                              className="mt-0.5 flex h-4 w-4 shrink-0 items-center justify-center rounded border transition-colors"
                              style={{
                                background: checked ? "var(--accent-primary)" : "var(--bg-surface)",
                                borderColor: checked ? "var(--accent-primary)" : "var(--border-strong)",
                              }}
                            >
                              {checked && <Check size={11} className="text-white" strokeWidth={3} />}
                            </button>
                            <div className="min-w-0 flex-1">
                              <div className="flex items-center gap-2">
                                <FileBadge ext={hit.ext} />
                                <span
                                  className="min-w-0 flex-1 truncate text-[12.5px] font-semibold"
                                  style={{ color: "var(--text-primary)" }}
                                >
                                  {hit.name}
                                </span>
                                <span
                                  className="shrink-0 text-[11px] font-medium tabular-nums"
                                  style={{ color: "var(--text-muted)" }}
                                >
                                  {formatBytes(hit.size)}
                                </span>
                              </div>
                              <div
                                className="mt-1.5 line-clamp-2 text-[11.5px] leading-snug"
                                style={{ color: "var(--text-secondary)" }}
                              >
                                {parts.map((p, i) =>
                                  p.hit ? (
                                    <mark key={i} className="kw-hit">
                                      {p.text}
                                    </mark>
                                  ) : (
                                    <React.Fragment key={i}>{p.text}</React.Fragment>
                                  )
                                )}
                              </div>
                            </div>
                          </div>
                        );
                      })}
                    </div>
                  )}
                </div>

                {/* Sticky Bottom Action Bar */}
                <div
                  className="flex shrink-0 items-center justify-between px-4 py-3"
                  style={{
                    borderTop: "1px solid var(--border-subtle)",
                    background: "var(--bg-surface)",
                  }}
                >
                  <div className="text-[12px] font-medium tabular-nums" style={{ color: "var(--text-secondary)" }}>
                    {selectedMap.size} {tr.selected} · {formatBytes(selectedBytes)}
                  </div>
                  <button
                    disabled={selectedMap.size === 0}
                    onClick={() => setConfirmTrash(true)}
                    className="rounded-xl px-4 py-2 text-[12.5px] font-medium text-white transition-all disabled:opacity-40"
                    style={{ background: "var(--accent-primary)" }}
                  >
                    {tr.cleanSelected}
                  </button>
                </div>
              </section>
            </div>
          )}

          {/* TAB: DISK OVERVIEW */}
          {tab === "overview" && (
            <div className="flex min-h-0 flex-1 flex-col gap-3 overflow-y-auto">
              <div className="grid grid-cols-4 gap-3">
                {[
                  { label: tr.totalScanned, val: formatBytes(scanResult?.totalSize ?? 0), accent: "var(--accent-primary)" },
                  { label: tr.totalFiles, val: (scanResult?.totalFiles ?? 0).toLocaleString(), accent: "var(--accent-cyan)" },
                  { label: tr.scanTime, val: `${scanResult?.elapsedMs ?? 0} ms`, accent: "#10b981" },
                  { label: tr.indexedCount, val: totalIndexedDocs.toLocaleString(), accent: "#6366f1" },
                ].map((k) => (
                  <div key={k.label} className="fluent-card rounded-2xl p-4">
                    <div className="text-xs font-medium" style={{ color: "var(--text-muted)" }}>
                      {k.label}
                    </div>
                    <div className="mt-1.5 text-2xl font-bold tabular-nums" style={{ color: k.accent }}>
                      {k.val}
                    </div>
                  </div>
                ))}
              </div>
              <div className="fluent-card rounded-2xl p-4">
                <h3 className="mb-3 text-sm font-semibold">{tr.categoryBreakdown}</h3>
                {scanResult && scanResult.categoryStats.length > 0 ? (
                  <div className="flex flex-col gap-2.5">
                    {scanResult.categoryStats.map((cs) => {
                      const ratio = scanResult.totalSize > 0 ? (cs.size / scanResult.totalSize) * 100 : 0;
                      return (
                        <div key={cs.category}>
                          <div className="mb-1 flex items-center justify-between text-xs">
                            <span className="font-medium">{cs.category}</span>
                            <span className="tabular-nums" style={{ color: "var(--text-muted)" }}>
                              {formatBytes(cs.size)} · {cs.count.toLocaleString()} files ({ratio.toFixed(1)}%)
                            </span>
                          </div>
                          <div className="h-2 overflow-hidden rounded-full" style={{ background: "var(--bg-surface-subtle)" }}>
                            <div
                              className="h-full rounded-full"
                              style={{
                                width: `${Math.max(1, ratio)}%`,
                                background: "linear-gradient(90deg, var(--accent-primary), var(--accent-cyan))",
                              }}
                            />
                          </div>
                        </div>
                      );
                    })}
                  </div>
                ) : (
                  <div className="py-8 text-center text-xs" style={{ color: "var(--text-muted)" }}>
                    {tr.emptyTreemapTitle}
                  </div>
                )}
              </div>
            </div>
          )}

          {/* TAB: CLEANUP QUEUE */}
          {tab === "cleanup" && (
            <div className="fluent-card flex min-h-0 flex-1 flex-col overflow-hidden rounded-2xl p-4">
              <div className="mb-3 flex items-center justify-between">
                <div>
                  <h2 className="text-base font-semibold">{tr.cleanupTitle}</h2>
                  <p className="mt-0.5 text-xs" style={{ color: "var(--text-muted)" }}>{tr.cleanupSub}</p>
                </div>
                <button
                  disabled={selectedMap.size === 0}
                  onClick={() => setConfirmTrash(true)}
                  className="rounded-xl px-4 py-2 text-xs font-medium text-white disabled:opacity-40"
                  style={{ background: "var(--accent-primary)" }}
                >
                  {tr.cleanSelected} ({formatBytes(selectedBytes)})
                </button>
              </div>
              <div className="min-h-0 flex-1 overflow-y-auto">
                {selectedMap.size === 0 ? (
                  <div className="flex h-full items-center justify-center text-xs" style={{ color: "var(--text-muted)" }}>
                    {tr.noCleanupItems}
                  </div>
                ) : (
                  <div className="flex flex-col gap-2">
                    {Array.from(selectedMap.values()).map((item) => (
                      <div
                        key={item.path}
                        className="flex items-center gap-3 rounded-xl px-3 py-2"
                        style={{ background: "var(--bg-surface-subtle)", border: "1px solid var(--border-subtle)" }}
                      >
                        <FileBadge ext={item.ext} />
                        <div className="min-w-0 flex-1">
                          <div className="truncate text-xs font-semibold">{item.name}</div>
                          <div className="truncate font-mono text-[11px]" style={{ color: "var(--text-muted)" }}>{item.path}</div>
                        </div>
                        <span className="text-xs font-medium tabular-nums">{formatBytes(item.size)}</span>
                        <button
                          onClick={() => toggleSelectHit(item)}
                          className="rounded-lg p-1 hover:opacity-70"
                          style={{ color: "var(--text-muted)" }}
                        >
                          <X size={14} />
                        </button>
                      </div>
                    ))}
                  </div>
                )}
              </div>
            </div>
          )}

          {/* TAB: INDEX MANAGER */}
          {tab === "indexes" && (
            <div className="fluent-card flex min-h-0 flex-1 flex-col overflow-hidden rounded-2xl p-4">
              <div className="mb-4 flex items-center justify-between">
                <div>
                  <h2 className="text-base font-semibold">{tr.indexManagerTitle}</h2>
                  <p className="mt-0.5 text-xs" style={{ color: "var(--text-muted)" }}>{tr.indexManagerSub}</p>
                </div>
                <button
                  onClick={refreshIndexes}
                  className="inline-flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-xs font-medium"
                  style={{ background: "var(--bg-surface-subtle)", border: "1px solid var(--border-subtle)" }}
                >
                  <RefreshCw size={13} />
                  Refresh
                </button>
              </div>
              <div className="min-h-0 flex-1 overflow-y-auto">
                {indexes.length === 0 ? (
                  <div className="flex h-48 items-center justify-center text-xs" style={{ color: "var(--text-muted)" }}>
                    {tr.noIndexes}
                  </div>
                ) : (
                  <div className="flex flex-col gap-2.5">
                    {indexes.map((idx) => (
                      <div
                        key={idx.dbPath}
                        className="flex items-center justify-between gap-4 rounded-xl p-3.5"
                        style={{ background: "var(--bg-surface-subtle)", border: "1px solid var(--border-subtle)" }}
                      >
                        <div className="min-w-0 flex-1">
                          <div className="flex items-center gap-2">
                            <Database size={14} style={{ color: "var(--accent-primary)" }} />
                            <span className="truncate font-mono text-[12.5px] font-semibold">{idx.root}</span>
                            {idx.partial && (
                              <span className="rounded-full px-2 py-0.5 text-[10px]" style={{ background: "var(--warn-bg)", color: "var(--warn-text)" }}>
                                Partial
                              </span>
                            )}
                          </div>
                          <div className="mt-1 flex flex-wrap gap-3 text-[11.5px] tabular-nums" style={{ color: "var(--text-muted)" }}>
                            <span>{idx.docs.toLocaleString()} docs</span>
                            <span>{formatBytes(idx.bytes)}</span>
                            <span>{formatDate(idx.builtAt)}</span>
                          </div>
                        </div>
                        <div className="flex shrink-0 items-center gap-2">
                          <button
                            onClick={() => handleBuildIndex(idx.root)}
                            className="rounded-lg px-3 py-1.5 text-xs font-medium text-white"
                            style={{ background: "var(--accent-primary)" }}
                          >
                            {tr.rebuild}
                          </button>
                          <button
                            onClick={async () => {
                              await api.deleteIndex(idx.dbPath);
                              refreshIndexes();
                            }}
                            className="rounded-lg px-3 py-1.5 text-xs font-medium"
                            style={{ background: "var(--danger-bg)", color: "var(--danger-text)" }}
                          >
                            {tr.deleteIdx}
                          </button>
                        </div>
                      </div>
                    ))}
                  </div>
                )}
              </div>
            </div>
          )}

          {/* TAB: FORMATS & SETTINGS */}
          {tab === "settings" && (
            <div className="flex min-h-0 flex-1 flex-col gap-3 overflow-y-auto">
              {/* Settings Card */}
              <div className="fluent-card rounded-2xl p-4">
                <h2 className="text-base font-semibold">{tr.settingsTitle}</h2>
                {settings && (
                  <div className="mt-3 grid grid-cols-2 gap-4 text-xs">
                    <div className="col-span-2">
                      <label className="mb-1 block font-medium" style={{ color: "var(--text-secondary)" }}>
                        {tr.indexDirLabel}
                      </label>
                      <input
                        value={settings.indexDir}
                        onChange={(e) => setSettings({ ...settings, indexDir: e.target.value })}
                        className="selectable w-full rounded-lg px-3 py-2 font-mono text-[12px] outline-none"
                        style={{ background: "var(--bg-surface-subtle)", border: "1px solid var(--border-subtle)" }}
                      />
                    </div>
                    <div>
                      <label className="mb-1 block font-medium" style={{ color: "var(--text-secondary)" }}>
                        {tr.maxFileMbLabel}
                      </label>
                      <input
                        type="number"
                        value={settings.maxFileMb}
                        onChange={(e) => setSettings({ ...settings, maxFileMb: Number(e.target.value) || 256 })}
                        className="w-full rounded-lg px-3 py-2 tabular-nums outline-none"
                        style={{ background: "var(--bg-surface-subtle)", border: "1px solid var(--border-subtle)" }}
                      />
                    </div>
                    <div>
                      <label className="mb-1 block font-medium" style={{ color: "var(--text-secondary)" }}>
                        {tr.storeCapKbLabel}
                      </label>
                      <input
                        type="number"
                        value={settings.storeCapKb}
                        onChange={(e) => setSettings({ ...settings, storeCapKb: Number(e.target.value) || 64 })}
                        className="w-full rounded-lg px-3 py-2 tabular-nums outline-none"
                        style={{ background: "var(--bg-surface-subtle)", border: "1px solid var(--border-subtle)" }}
                      />
                    </div>
                    <div className="col-span-2">
                      <label className="mb-1.5 block font-medium" style={{ color: "var(--text-secondary)" }}>
                        {lang === "zh" ? "索引性能模式（低配电脑推荐「省资源」或「均衡」）" : "Indexing Performance Mode"}
                      </label>
                      <div className="grid grid-cols-3 gap-2">
                        {(
                          [
                            { id: "eco", zh: "省资源（1–2 线程）", en: "Eco (1–2 threads)", descZh: "低配电脑/机械盘前台零卡顿", descEn: "Lowest CPU impact" },
                            { id: "balanced", zh: "均衡（默认推荐）", en: "Balanced (Default)", descZh: "留出半数核心给系统", descEn: "Half CPU cores" },
                            { id: "turbo", zh: "高速（多核全开）", en: "Turbo", descZh: "适合高配 SSD 快速建库", descEn: "Fastest for SSD" },
                          ] as const
                        ).map((m) => {
                          const active = (settings.perfMode || "balanced") === m.id;
                          return (
                            <button
                              key={m.id}
                              type="button"
                              onClick={() => setSettings({ ...settings, perfMode: m.id })}
                              className="rounded-xl p-2.5 text-left transition-all"
                              style={{
                                background: active ? "var(--bg-active-pill)" : "var(--bg-surface-subtle)",
                                border: `1px solid ${active ? "var(--accent-primary)" : "var(--border-subtle)"}`,
                              }}
                            >
                              <div className="font-semibold" style={{ color: active ? "var(--accent-text)" : "var(--text-primary)" }}>
                                {lang === "zh" ? m.zh : m.en}
                              </div>
                              <div className="mt-0.5 text-[10.5px]" style={{ color: "var(--text-muted)" }}>
                                {lang === "zh" ? m.descZh : m.descEn}
                              </div>
                            </button>
                          );
                        })}
                      </div>
                    </div>
                    <label className="col-span-2 flex cursor-pointer items-center gap-2.5 rounded-xl p-3" style={{ background: "var(--bg-surface-subtle)" }}>
                      <input
                        type="checkbox"
                        checked={settings.ocrImages}
                        onChange={(e) => setSettings({ ...settings, ocrImages: e.target.checked })}
                      />
                      <div>
                        <div className="font-medium">{tr.ocrImagesLabel}</div>
                        <div className="text-[11px]" style={{ color: "var(--text-muted)" }}>{tr.ocrImagesDesc}</div>
                      </div>
                    </label>
                    <div className="col-span-2 flex items-center gap-3">
                      <button
                        onClick={handleSaveSettings}
                        className="rounded-xl px-4 py-2 font-medium text-white"
                        style={{ background: "var(--accent-primary)" }}
                      >
                        {tr.saveSettings}
                      </button>
                      {savedToast && (
                        <span className="text-xs font-medium" style={{ color: "var(--success-text)" }}>
                          ✓ {tr.saved}
                        </span>
                      )}
                    </div>
                  </div>
                )}
              </div>

              {/* Format Coverage Matrix */}
              <div className="fluent-card rounded-2xl p-4">
                <div className="mb-3 flex items-baseline justify-between">
                  <div>
                    <h2 className="text-base font-semibold">
                      {tr.formatsTitle} ({caps?.totalExtensions ?? 0}+)
                    </h2>
                    <p className="mt-0.5 text-xs" style={{ color: "var(--text-muted)" }}>{tr.formatsSub}</p>
                  </div>
                </div>
                <div className="grid grid-cols-2 gap-3">
                  {caps?.supportedExtensions.map((g) => (
                    <div
                      key={g.id}
                      className="rounded-xl p-3"
                      style={{ background: "var(--bg-surface-subtle)", border: "1px solid var(--border-subtle)" }}
                    >
                      <div className="flex items-center justify-between gap-2">
                        <span className="text-xs font-semibold">{lang === "zh" ? g.labelZh : g.labelEn}</span>
                        <span
                          className="rounded-full px-2 py-0.5 text-[10.5px] font-medium"
                          style={{
                            background: g.ready ? "var(--success-bg)" : "var(--warn-bg)",
                            color: g.ready ? "var(--success-text)" : "var(--warn-text)",
                          }}
                        >
                          {g.ready ? tr.ready : tr.missingOpt}
                        </span>
                      </div>
                      <div className="mt-1 font-mono text-[10.5px]" style={{ color: "var(--accent-text)" }}>
                        {g.engine}
                      </div>
                      <div className="mt-2 flex flex-wrap gap-1">
                        {g.extensions.slice(0, 18).map((ext) => (
                          <span
                            key={ext}
                            className="rounded px-1.5 py-0.5 font-mono text-[10px]"
                            style={{ background: "var(--bg-surface)", border: "1px solid var(--border-subtle)", color: "var(--text-secondary)" }}
                          >
                            {ext}
                          </span>
                        ))}
                        {g.extensions.length > 18 && (
                          <span className="px-1 py-0.5 text-[10px]" style={{ color: "var(--text-muted)" }}>
                            +{g.extensions.length - 18} more
                          </span>
                        )}
                      </div>
                    </div>
                  ))}
                </div>
              </div>
            </div>
          )}
        </main>
      </div>

      {/* Content Preview Slide-over Drawer */}
      <PreviewDrawer
        preview={preview}
        loading={previewLoading}
        query={query}
        lang={lang}
        onClose={() => setPreview(null)}
        onOpenFile={(p) => api.openFileDefault(p)}
        onLocate={(p) => api.openInExplorer(p)}
      />

      {/* Fluent 2 Right-click Context Menu */}
      <ContextMenu
        target={contextMenu}
        lang={lang}
        onClose={() => setContextMenu(null)}
        onOpen={(tg) => (tg.isDir ? api.openInExplorer(tg.path) : api.openFileDefault(tg.path))}
        onLocate={(p) => api.openInExplorer(p)}
        onPreview={(p) => handlePreview(p)}
        onCopyPath={(p) => {
          navigator.clipboard?.writeText(p).catch(() => {});
          showToast(lang === "zh" ? "已复制路径" : "Path copied");
        }}
        onTrash={(tg) => {
          const hit: SearchHit = {
            path: tg.path,
            name: tg.name,
            dir: "",
            ext: tg.ext,
            category: "",
            size: tg.size,
            modified: 0,
            snippet: "",
            score: 0,
            sourceRoot: rootPath,
            matchedBy: "name",
            extractor: "",
          };
          setSelectedMap((prev) => {
            const next = new Map(prev);
            next.set(hit.path, hit);
            return next;
          });
          setConfirmTrash(true);
        }}
      />

      {/* Recycle Bin Confirmation Modal */}
      {confirmTrash && (
        <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/40 p-4 backdrop-blur-xs">
          <div
            className="w-full max-w-md rounded-2xl p-5"
            style={{ background: "var(--bg-surface)", boxShadow: "var(--shadow-elevated)", border: "1px solid var(--border-subtle)" }}
          >
            <h3 className="text-base font-semibold">{tr.confirmTrashTitle}</h3>
            <p className="mt-1.5 text-xs" style={{ color: "var(--text-secondary)" }}>{tr.confirmTrashMsg}</p>
            <div
              className="mt-3 max-h-48 overflow-y-auto rounded-xl p-2.5 font-mono text-[11px]"
              style={{ background: "var(--bg-surface-subtle)", border: "1px solid var(--border-subtle)" }}
            >
              {Array.from(selectedMap.values()).map((it) => (
                <div key={it.path} className="truncate py-0.5" style={{ color: "var(--text-secondary)" }}>
                  {it.path} ({formatBytes(it.size)})
                </div>
              ))}
            </div>
            <div className="mt-4 flex justify-end gap-2">
              <button
                onClick={() => setConfirmTrash(false)}
                className="rounded-xl px-4 py-2 text-xs font-medium"
                style={{ background: "var(--bg-surface-subtle)", color: "var(--text-primary)" }}
              >
                {tr.cancel}
              </button>
              <button
                onClick={handleExecuteTrash}
                className="rounded-xl px-4 py-2 text-xs font-medium text-white"
                style={{ background: "#dc2626" }}
              >
                {tr.confirmMove}
              </button>
            </div>
          </div>
        </div>
      )}

      {/* Subtle Bottom-center Toast */}
      {toastMsg && (
        <div
          className="pointer-events-none fixed bottom-5 left-1/2 z-50 -translate-x-1/2 rounded-full px-4 py-2 text-xs font-medium text-white shadow-lg"
          style={{ background: "#0f172a" }}
        >
          {toastMsg}
        </div>
      )}
    </div>
  );
}

export default App;
