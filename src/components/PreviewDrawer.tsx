import React, { useMemo } from "react";
import { ExternalLink, FolderOpen, X, CheckCircle2, Sparkles } from "lucide-react";
import type { LangMode, PreviewResponse } from "../types";
import { buildHighlights, formatBytes, formatDate, splitHighlightTerms } from "../utils/format";
import { t } from "../utils/i18n";
import { FileBadge } from "./FileBadge";

interface Props {
  preview: PreviewResponse | null;
  loading: boolean;
  query: string;
  lang: LangMode;
  onClose: () => void;
  onOpenFile: (path: string) => void;
  onLocate: (path: string) => void;
}

export const PreviewDrawer: React.FC<Props> = ({
  preview,
  loading,
  query,
  lang,
  onClose,
  onOpenFile,
  onLocate,
}) => {
  const tr = t(lang);
  const terms = useMemo(() => splitHighlightTerms(query), [query]);
  const parts = useMemo(() => {
    if (!preview?.text) return [];
    return buildHighlights(preview.text, terms);
  }, [preview?.text, terms]);

  if (!preview && !loading) return null;

  return (
    <div
      className="fixed inset-y-0 right-0 z-40 flex w-[480px] max-w-[92vw] flex-col"
      style={{
        background: "var(--bg-surface)",
        borderLeft: "1px solid var(--border-strong)",
        boxShadow: "var(--shadow-elevated)",
      }}
    >
      {/* Header */}
      <div
        className="flex items-center justify-between gap-3 px-4 py-3"
        style={{ borderBottom: "1px solid var(--border-subtle)" }}
      >
        <div className="flex min-w-0 items-center gap-2.5">
          {preview && <FileBadge ext={preview.ext} size="md" />}
          <div className="min-w-0">
            <div className="truncate text-sm font-semibold" style={{ color: "var(--text-primary)" }}>
              {loading ? "Loading…" : preview?.name}
            </div>
            <div className="truncate text-[11.5px]" style={{ color: "var(--text-muted)" }}>
              {preview?.ext || "file"} · {preview ? formatBytes(preview.size) : ""}
            </div>
          </div>
        </div>
        <button
          onClick={onClose}
          className="flex h-7 w-7 items-center justify-center rounded-lg transition-colors hover:opacity-80"
          style={{ background: "var(--bg-surface-subtle)", color: "var(--text-secondary)" }}
        >
          <X size={15} />
        </button>
      </div>

      {preview && (
        <div className="flex min-h-0 flex-1 flex-col overflow-y-auto p-4">
          {/* Action Buttons */}
          <div className="mb-3 flex items-center gap-2">
            <button
              onClick={() => onOpenFile(preview.path)}
              className="inline-flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-xs font-medium text-white transition-colors"
              style={{ background: "var(--accent-primary)" }}
            >
              <ExternalLink size={13} />
              {tr.openFile}
            </button>
            <button
              onClick={() => onLocate(preview.path)}
              className="inline-flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-xs font-medium transition-colors"
              style={{
                background: "var(--bg-surface-subtle)",
                border: "1px solid var(--border-subtle)",
                color: "var(--text-primary)",
              }}
            >
              <FolderOpen size={13} />
              {tr.locateInExplorer}
            </button>
            <span
              className="ml-auto inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-[11px] font-medium"
              style={{
                background: preview.indexed ? "var(--success-bg)" : "var(--bg-active-pill)",
                color: preview.indexed ? "var(--success-text)" : "var(--accent-text)",
              }}
            >
              {preview.indexed ? <CheckCircle2 size={11} /> : <Sparkles size={11} />}
              {preview.indexed ? tr.indexedYes : tr.indexedNo}
            </span>
          </div>

          {/* Metadata Card */}
          <div
            className="mb-4 grid grid-cols-2 gap-x-4 gap-y-2 rounded-xl p-3 text-xs"
            style={{ background: "var(--bg-surface-subtle)", border: "1px solid var(--border-subtle)" }}
          >
            <div className="col-span-2">
              <div className="text-[10.5px] uppercase tracking-wider" style={{ color: "var(--text-muted)" }}>
                {tr.path}
              </div>
              <div className="selectable mt-0.5 break-all font-mono text-[11px]" style={{ color: "var(--text-secondary)" }}>
                {preview.path}
              </div>
            </div>
            <div>
              <div className="text-[10.5px] uppercase tracking-wider" style={{ color: "var(--text-muted)" }}>
                {tr.size}
              </div>
              <div className="mt-0.5 font-medium tabular-nums">{formatBytes(preview.size)}</div>
            </div>
            <div>
              <div className="text-[10.5px] uppercase tracking-wider" style={{ color: "var(--text-muted)" }}>
                {tr.modified}
              </div>
              <div className="mt-0.5 font-medium tabular-nums">{formatDate(preview.modified)}</div>
            </div>
            <div>
              <div className="text-[10.5px] uppercase tracking-wider" style={{ color: "var(--text-muted)" }}>
                {tr.format}
              </div>
              <div className="mt-0.5 font-medium">{preview.category} ({preview.ext || "—"})</div>
            </div>
            <div>
              <div className="text-[10.5px] uppercase tracking-wider" style={{ color: "var(--text-muted)" }}>
                {tr.engine}
              </div>
              <div className="mt-0.5 font-mono text-[11px]">{preview.extractor}</div>
            </div>
          </div>

          {/* Extracted Text Preview */}
          <div className="mb-1.5 flex items-center justify-between">
            <span className="text-xs font-semibold" style={{ color: "var(--text-primary)" }}>
              {tr.contentPreview}
            </span>
            {preview.truncated && (
              <span className="text-[10.5px]" style={{ color: "var(--text-muted)" }}>
                {tr.truncatedNote}
              </span>
            )}
          </div>
          <div
            className="selectable min-h-[220px] flex-1 whitespace-pre-wrap break-words rounded-xl p-3 font-mono text-[12px] leading-relaxed"
            style={{
              background: "var(--bg-surface-subtle)",
              border: "1px solid var(--border-subtle)",
              color: "var(--text-secondary)",
            }}
          >
            {preview.error ? (
              <span style={{ color: "var(--danger-text)" }}>{preview.error}</span>
            ) : parts.length === 0 ? (
              <span style={{ color: "var(--text-muted)" }}>—</span>
            ) : (
              parts.map((p, idx) =>
                p.hit ? (
                  <mark key={idx} className="kw-hit">
                    {p.text}
                  </mark>
                ) : (
                  <React.Fragment key={idx}>{p.text}</React.Fragment>
                )
              )
            )}
          </div>
        </div>
      )}
    </div>
  );
};
