import React, { useEffect, useMemo, useRef, useState } from "react";
import { StopCircle } from "lucide-react";
import type { ExtStat, FileNode, ThemeMode } from "../types";
import { formatBytes } from "../utils/format";

interface LayoutRect {
  node: FileNode;
  x: number;
  y: number;
  w: number;
  h: number;
  colorIndex: number;
}

const LIGHT_FOLDER_PALETTE = [
  { bg: "#e6f0fd", border: "#93b9f5", header: "rgba(37, 99, 235, 0.11)" },
  { bg: "#ddf4ef", border: "#76cdbd", header: "rgba(13, 148, 136, 0.11)" },
  { bg: "#e1f4ff", border: "#7cc8f5", header: "rgba(2, 132, 199, 0.10)" },
  { bg: "#eaeef5", border: "#b9c7da", header: "rgba(71, 85, 105, 0.10)" },
  { bg: "#fef5df", border: "#e7c97a", header: "rgba(217, 119, 6, 0.10)" },
  { bg: "#efeafe", border: "#baa8f3", header: "rgba(124, 58, 237, 0.10)" },
];

const DARK_FOLDER_PALETTE = [
  { bg: "rgba(37, 99, 235, 0.18)", border: "rgba(96, 165, 250, 0.38)", header: "rgba(59, 130, 246, 0.18)" },
  { bg: "rgba(20, 184, 166, 0.16)", border: "rgba(45, 212, 191, 0.34)", header: "rgba(13, 148, 136, 0.18)" },
  { bg: "rgba(6, 182, 212, 0.16)", border: "rgba(34, 211, 238, 0.35)", header: "rgba(8, 145, 178, 0.18)" },
  { bg: "rgba(99, 102, 241, 0.17)", border: "rgba(129, 140, 248, 0.34)", header: "rgba(79, 70, 229, 0.18)" },
  { bg: "rgba(217, 119, 6, 0.15)", border: "rgba(251, 191, 36, 0.32)", header: "rgba(180, 83, 9, 0.18)" },
  { bg: "rgba(100, 116, 139, 0.20)", border: "rgba(148, 163, 184, 0.32)", header: "rgba(71, 85, 105, 0.22)" },
];

function fileFill(ext: string, theme: ThemeMode): { bg: string; border: string } {
  const e = ext.toLowerCase();
  if (theme === "dark") {
    if (e === ".pdf" || e === ".ofd") return { bg: "rgba(239, 68, 68, 0.26)", border: "rgba(248, 113, 113, 0.45)" };
    if ([".doc", ".docx", ".docm", ".wps", ".odt", ".rtf"].includes(e))
      return { bg: "rgba(59, 130, 246, 0.28)", border: "rgba(96, 165, 250, 0.45)" };
    if ([".xls", ".xlsx", ".xlsm", ".xlsb", ".csv", ".ods"].includes(e))
      return { bg: "rgba(16, 185, 129, 0.26)", border: "rgba(52, 211, 153, 0.42)" };
    if ([".dwg", ".dxf", ".step", ".stp", ".sldprt", ".sldasm", ".slddrw", ".mph", ".mat"].includes(e))
      return { bg: "rgba(6, 182, 212, 0.28)", border: "rgba(34, 211, 238, 0.48)" };
    if ([".zip", ".rar", ".7z", ".tar", ".tgz", ".gz"].includes(e))
      return { bg: "rgba(245, 158, 11, 0.26)", border: "rgba(251, 191, 36, 0.44)" };
    if ([".mp4", ".mkv", ".avi", ".mov", ".png", ".jpg", ".jpeg"].includes(e))
      return { bg: "rgba(168, 85, 247, 0.26)", border: "rgba(192, 132, 252, 0.42)" };
    return { bg: "rgba(148, 163, 184, 0.20)", border: "rgba(148, 163, 184, 0.34)" };
  }
  if (e === ".pdf" || e === ".ofd") return { bg: "#fee2e2", border: "#fca5a5" };
  if ([".doc", ".docx", ".docm", ".wps", ".odt", ".rtf"].includes(e))
    return { bg: "#cfe4ff", border: "#93c5fd" };
  if ([".xls", ".xlsx", ".xlsm", ".xlsb", ".csv", ".ods"].includes(e))
    return { bg: "#d1fae5", border: "#6ee7b7" };
  if ([".dwg", ".dxf", ".step", ".stp", ".sldprt", ".sldasm", ".slddrw", ".mph", ".mat"].includes(e))
    return { bg: "#c5f3f9", border: "#67e8f9" };
  if ([".zip", ".rar", ".7z", ".tar", ".tgz", ".gz"].includes(e))
    return { bg: "#fef0c7", border: "#fcd34d" };
  if ([".mp4", ".mkv", ".avi", ".mov", ".png", ".jpg", ".jpeg"].includes(e))
    return { bg: "#ede9fe", border: "#c4b5fd" };
  return { bg: "#ffffff", border: "#cbd5e1" };
}

/** Collect real extension breakdown from a FileNode subtree (used on drill-down). */
export function collectExtStatsFromNode(root: FileNode): ExtStat[] {
  const map = new Map<string, { size: number; count: number }>();
  const walk = (n: FileNode) => {
    if (!n.isDir) {
      const k = (n.ext || "(无后缀)").toLowerCase();
      const prev = map.get(k);
      if (prev) {
        prev.size += n.size;
        prev.count += 1;
      } else {
        map.set(k, { size: n.size, count: 1 });
      }
      return;
    }
    for (const c of n.children) walk(c);
  };
  walk(root);
  return Array.from(map.entries())
    .map(([ext, v]) => ({ ext, size: v.size, count: v.count }))
    .sort((a, b) => b.size - a.size || b.count - a.count);
}

/** Recursively filter a FileNode tree to keep only files matching `ext` (case-insensitive). */
export function filterTreeByExt(node: FileNode, ext: string): FileNode | null {
  const target = ext.toLowerCase();
  if (!node.isDir) {
    const k = (node.ext || "(无后缀)").toLowerCase();
    return k === target ? node : null;
  }
  const kids: FileNode[] = [];
  let sumSize = 0;
  let sumFiles = 0;
  for (const ch of node.children) {
    const kept = filterTreeByExt(ch, target);
    if (kept && kept.size > 0) {
      kids.push(kept);
      sumSize += kept.size;
      sumFiles += kept.fileCount;
    }
  }
  if (kids.length === 0) return null;
  kids.sort((a, b) => b.size - a.size);
  return {
    ...node,
    size: sumSize,
    fileCount: sumFiles,
    children: kids,
  };
}

/**
 * Bruls–Huizing–van Wijk Squarified Treemap layout in real pixel coords
 * so every rectangle maintains balanced, SpaceSniffer-like aspect ratios.
 */
function squarifyLayout(
  items: FileNode[],
  width: number,
  height: number,
  colorOffset = 0
): LayoutRect[] {
  const valid = items.filter((i) => i.size > 0).sort((a, b) => b.size - a.size);
  if (valid.length === 0 || width <= 2 || height <= 2) return [];
  const totalSize = valid.reduce((a, b) => a + b.size, 0);
  if (totalSize <= 0) return [];
  const totalArea = width * height;

  const nodes = valid.map((node, idx) => ({
    node,
    area: (node.size / totalSize) * totalArea,
    colorIndex: (colorOffset + idx) % LIGHT_FOLDER_PALETTE.length,
  }));

  const out: LayoutRect[] = [];
  let rx = 0;
  let ry = 0;
  let rw = width;
  let rh = height;

  const worst = (row: typeof nodes, side: number) => {
    if (row.length === 0 || side <= 0) return Infinity;
    const sum = row.reduce((a, b) => a + b.area, 0);
    let maxA = 0;
    let minA = Infinity;
    for (const r of row) {
      if (r.area > maxA) maxA = r.area;
      if (r.area < minA) minA = r.area;
    }
    const s2 = side * side;
    const sum2 = sum * sum;
    return Math.max((s2 * maxA) / sum2, sum2 / (s2 * Math.max(minA, 1e-6)));
  };

  let row: typeof nodes = [];
  let idx = 0;
  while (idx < nodes.length) {
    const c = nodes[idx];
    const side = Math.min(rw, rh);
    if (row.length === 0 || worst([...row, c], side) <= worst(row, side)) {
      row.push(c);
      idx++;
    } else {
      layoutRow(row);
      row = [];
    }
  }
  if (row.length > 0) layoutRow(row);

  function layoutRow(r: typeof nodes) {
    const rowSum = r.reduce((a, b) => a + b.area, 0);
    if (rw >= rh) {
      // vertical strip along left edge
      const stripW = rh > 0 ? rowSum / rh : 0;
      let curY = ry;
      for (const item of r) {
        const h = stripW > 0 ? item.area / stripW : 0;
        out.push({ node: item.node, x: rx, y: curY, w: stripW, h, colorIndex: item.colorIndex });
        curY += h;
      }
      rx += stripW;
      rw = Math.max(0, rw - stripW);
    } else {
      // horizontal strip along top edge
      const stripH = rw > 0 ? rowSum / rw : 0;
      let curX = rx;
      for (const item of r) {
        const w = stripH > 0 ? item.area / stripH : 0;
        out.push({ node: item.node, x: curX, y: ry, w, h: stripH, colorIndex: item.colorIndex });
        curX += w;
      }
      ry += stripH;
      rh = Math.max(0, rh - stripH);
    }
  }

  return out;
}

interface Props {
  node: FileNode;
  theme: ThemeMode;
  activeExt: string | null;
  scanning: boolean;
  activeDirs: string[];
  scanPath?: string;
  scanStats?: { files: number; size: number; speed: number };
  onStopScan?: () => void;
  onDrillDown: (node: FileNode) => void;
  onSelectFile: (node: FileNode) => void;
  onContextMenuNode?: (e: React.MouseEvent, node: FileNode) => void;
}

export const Treemap: React.FC<Props> = ({
  node,
  theme,
  activeExt,
  scanning,
  activeDirs,
  scanPath,
  scanStats,
  onStopScan,
  onDrillDown,
  onSelectFile,
  onContextMenuNode,
}) => {
  const containerRef = useRef<HTMLDivElement>(null);
  const [dims, setDims] = useState({ w: 680, h: 460 });
  const [hoverInfo, setHoverInfo] = useState<{ node: FileNode; x: number; y: number } | null>(null);
  const hovered = hoverInfo?.node ?? null;

  useEffect(() => {
    const el = containerRef.current;
    if (!el) return;
    const ro = new ResizeObserver((entries) => {
      for (const entry of entries) {
        const { width, height } = entry.contentRect;
        if (width > 10 && height > 10) {
          setDims({ w: width, h: height });
        }
      }
    });
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

  const activeSet = useMemo(
    () => new Set(activeDirs.map((p) => p.toLowerCase())),
    [activeDirs]
  );

  const folderPalette = theme === "dark" ? DARK_FOLDER_PALETTE : LIGHT_FOLDER_PALETTE;
  const totalSize = node.size || 1;

  const renderLevel = (
    items: FileNode[],
    w: number,
    h: number,
    depth: number,
    colorSeed: number
  ): React.ReactNode => {
    if (w < 12 || h < 12 || items.length === 0) return null;
    const maxItems = depth === 0 ? 30 : depth === 1 ? 16 : 10;
    const rects = squarifyLayout(items.slice(0, maxItems), w, h, colorSeed);

    return rects.map((r) => {
      const gap = depth === 0 ? 3 : 2;
      const rw = Math.max(0, r.w - gap * 2);
      const rh = Math.max(0, r.h - gap * 2);
      if (rw < 4 || rh < 4) return null;

      const isHover = hovered?.path === r.node.path;
      const isActiveScan = scanning && r.node.isDir && activeSet.has(r.node.path.toLowerCase());
      const showHeader = rw >= 48 && rh >= 22;
      const headerH = r.node.isDir && showHeader ? 20 : 0;
      const canNest =
        r.node.isDir &&
        depth < 3 &&
        r.node.children.length > 0 &&
        rw >= 76 &&
        rh >= 58;

      if (r.node.isDir) {
        const pal = folderPalette[r.colorIndex];
        return (
          <div
            key={r.node.path}
            className="treemap-tile-morph"
            style={{
              position: "absolute",
              left: r.x + gap,
              top: r.y + gap,
              width: rw,
              height: rh,
            }}
            onMouseEnter={(e) => {
              e.stopPropagation();
              setHoverInfo({ node: r.node, x: e.clientX, y: e.clientY });
            }}
            onMouseMove={(e) => {
              e.stopPropagation();
              setHoverInfo({ node: r.node, x: e.clientX, y: e.clientY });
            }}
            onMouseLeave={(e) => {
              e.stopPropagation();
              setHoverInfo((prev) => (prev?.node.path === r.node.path ? null : prev));
            }}
            onContextMenu={(e) => {
              e.preventDefault();
              e.stopPropagation();
              onContextMenuNode?.(e, r.node);
            }}
            onClick={(e) => {
              e.stopPropagation();
              onDrillDown(r.node);
            }}
          >
            <div
              className={`relative flex h-full w-full cursor-pointer flex-col overflow-hidden rounded-lg ${
                isActiveScan ? "treemap-scanning-active" : ""
              }`}
              style={{
                background: pal.bg,
                border: `1.5px solid ${isHover ? "var(--accent-cyan)" : pal.border}`,
                boxShadow:
                  isHover && !isActiveScan
                    ? "0 0 0 1px var(--accent-cyan), 0 4px 12px rgba(6,182,212,0.18)"
                    : undefined,
              }}
            >
              {isActiveScan && (
                <div className="treemap-scanning-sheen pointer-events-none absolute inset-0 z-10" />
              )}
              {showHeader && (
                <div
                  className="flex shrink-0 items-center justify-between gap-1.5 px-1.5"
                  style={{ height: headerH, background: pal.header }}
                >
                  <span
                    className="truncate text-[11px] font-semibold leading-none"
                    style={{ color: "var(--treemap-text)" }}
                  >
                    {r.node.name}
                  </span>
                  {rw >= 96 && (
                    <span
                      className="shrink-0 text-[10px] font-medium tabular-nums leading-none"
                      style={{ color: "var(--treemap-subtext)" }}
                    >
                      {formatBytes(r.node.size)}
                    </span>
                  )}
                </div>
              )}
              {canNest ? (
                <div className="relative min-h-0 flex-1 overflow-hidden">
                  {renderLevel(
                    r.node.children,
                    Math.max(0, rw - 3),
                    Math.max(0, rh - headerH - 3),
                    depth + 1,
                    r.colorIndex + 1
                  )}
                </div>
              ) : (
                rw >= 52 &&
                rh >= 42 && (
                  <div className="flex flex-1 flex-col justify-end p-1.5">
                    <span
                      className="text-[10.5px] font-medium tabular-nums"
                      style={{ color: "var(--treemap-subtext)" }}
                    >
                      {formatBytes(r.node.size)}
                    </span>
                  </div>
                )
              )}
            </div>
          </div>
        );
      }

      // Leaf file tile (visually distinct solid tint by extension family)
      const ff = fileFill(r.node.ext, theme);
      return (
        <div
          key={r.node.path}
          className="treemap-tile-morph"
          style={{
            position: "absolute",
            left: r.x + gap,
            top: r.y + gap,
            width: rw,
            height: rh,
          }}
          onMouseEnter={(e) => {
            e.stopPropagation();
            setHoverInfo({ node: r.node, x: e.clientX, y: e.clientY });
          }}
          onMouseMove={(e) => {
            e.stopPropagation();
            setHoverInfo({ node: r.node, x: e.clientX, y: e.clientY });
          }}
          onMouseLeave={(e) => {
            e.stopPropagation();
            setHoverInfo((prev) => (prev?.node.path === r.node.path ? null : prev));
          }}
          onContextMenu={(e) => {
            e.preventDefault();
            e.stopPropagation();
            onContextMenuNode?.(e, r.node);
          }}
          onClick={(e) => {
            e.stopPropagation();
            onSelectFile(r.node);
          }}
        >
          <div
            className="flex h-full w-full cursor-pointer flex-col justify-between overflow-hidden rounded-md p-1.5 transition-shadow"
            style={{
              background: ff.bg,
              border: `1px solid ${isHover ? "var(--accent-primary)" : ff.border}`,
              boxShadow: isHover ? "0 0 0 1px var(--accent-primary)" : "none",
            }}
          >
            {rw >= 46 && rh >= 22 && (
              <div
                className="truncate text-[10.5px] font-medium leading-tight"
                style={{ color: "var(--treemap-text)" }}
              >
                {r.node.name}
              </div>
            )}
            {rw >= 54 && rh >= 38 && (
              <div
                className="text-[9.5px] tabular-nums leading-none"
                style={{ color: "var(--treemap-subtext)" }}
              >
                {formatBytes(r.node.size)}
              </div>
            )}
          </div>
        </div>
      );
    });
  };

  return (
    <div ref={containerRef} className="relative h-full w-full overflow-hidden rounded-xl">
      {node.children.length === 0 ? (
        <div
          className="flex h-full items-center justify-center text-xs"
          style={{ color: "var(--text-muted)" }}
        >
          {scanning
            ? "Scanning…"
            : activeExt
              ? `No ${activeExt} files in this directory`
              : "Empty directory"}
        </div>
      ) : (
        renderLevel(node.children, dims.w, dims.h, 0, 0)
      )}

      {/* Live SpaceSniffer Scanning HUD Overlay */}
      {scanning && (
        <div
          className="absolute bottom-2.5 left-2.5 right-2.5 z-30 flex items-center gap-3 rounded-xl px-3 py-2 text-[11.5px] backdrop-blur-md"
          style={{
            background: theme === "dark" ? "rgba(15, 23, 42, 0.90)" : "rgba(255, 255, 255, 0.94)",
            border: "1px solid var(--accent-cyan)",
            boxShadow: "0 4px 18px rgba(6, 182, 212, 0.22)",
          }}
        >
          <span
            className="h-2.5 w-2.5 shrink-0 animate-pulse rounded-full"
            style={{ background: "var(--accent-cyan)" }}
          />
          <div className="min-w-0 flex-1">
            <div className="truncate font-mono text-[11px]" style={{ color: "var(--text-primary)" }}>
              {scanPath || node.path}
            </div>
            {scanStats && (
              <div className="mt-0.5 text-[10.5px] tabular-nums" style={{ color: "var(--text-muted)" }}>
                {scanStats.files.toLocaleString()} files · {formatBytes(scanStats.size)} ·{" "}
                {scanStats.speed.toLocaleString()} files/s
              </div>
            )}
          </div>
          {onStopScan && (
            <button
              onClick={(e) => {
                e.stopPropagation();
                onStopScan();
              }}
              className="inline-flex shrink-0 items-center gap-1 rounded-lg px-2.5 py-1 text-[11px] font-medium"
              style={{ background: "var(--danger-bg)", color: "var(--danger-text)" }}
            >
              <StopCircle size={12} />
              Stop
            </button>
          )}
        </div>
      )}

      {/* Cursor-following smart tooltip (readable even on tiny 4px boxes & while scanning) */}
      {hoverInfo && (() => {
        const tipW = 300;
        const tipH = 74;
        const cx = hoverInfo.x;
        const cy = hoverInfo.y;
        const left = Math.max(8, Math.min(cx + 16, window.innerWidth - tipW - 12));
        const top = cy + 18 + tipH > window.innerHeight ? Math.max(8, cy - tipH - 12) : cy + 18;
        const hnode = hoverInfo.node;
        const pctStr = ((hnode.size / totalSize) * 100).toFixed(1);
        return (
          <div
            className="pointer-events-none fixed z-40 max-w-[320px] rounded-xl px-3 py-2 text-[11.5px] backdrop-blur-md"
            style={{
              left,
              top,
              background: theme === "dark" ? "rgba(15, 23, 42, 0.94)" : "rgba(255, 255, 255, 0.96)",
              border: "1px solid var(--border-strong)",
              boxShadow: "var(--shadow-elevated)",
            }}
          >
            <div className="flex items-center gap-1.5 font-semibold" style={{ color: "var(--text-primary)" }}>
              <span className="truncate">{hnode.name}</span>
              {!hnode.isDir && hnode.ext && (
                <span
                  className="shrink-0 rounded px-1 py-0.5 font-mono text-[9.5px] font-medium"
                  style={{ background: "var(--bg-active-pill)", color: "var(--accent-text)" }}
                >
                  {hnode.ext}
                </span>
              )}
            </div>
            <div className="mt-0.5 flex items-center gap-2 text-[11px] tabular-nums">
              <span className="font-semibold" style={{ color: "var(--accent-text)" }}>
                {formatBytes(hnode.size)} ({pctStr}%)
              </span>
              {hnode.isDir && (
                <span style={{ color: "var(--text-muted)" }}>
                  {hnode.fileCount.toLocaleString()} files
                </span>
              )}
            </div>
            <div className="mt-0.5 truncate font-mono text-[10px]" style={{ color: "var(--text-muted)" }}>
              {hnode.path}
            </div>
          </div>
        );
      })()}
    </div>
  );
};
