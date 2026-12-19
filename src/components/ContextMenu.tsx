import React, { useEffect, useRef } from "react";
import { Copy, ExternalLink, Eye, FolderOpen, Trash2 } from "lucide-react";
import type { LangMode } from "../types";

export interface ContextMenuTarget {
  x: number;
  y: number;
  path: string;
  name: string;
  isDir: boolean;
  size: number;
  ext: string;
}

interface Props {
  target: ContextMenuTarget | null;
  lang: LangMode;
  onClose: () => void;
  onOpen: (target: ContextMenuTarget) => void;
  onLocate: (path: string) => void;
  onPreview: (path: string) => void;
  onCopyPath: (path: string) => void;
  onTrash: (target: ContextMenuTarget) => void;
}

export const ContextMenu: React.FC<Props> = ({
  target,
  lang,
  onClose,
  onOpen,
  onLocate,
  onPreview,
  onCopyPath,
  onTrash,
}) => {
  const menuRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!target) return;
    const handleClick = (e: MouseEvent) => {
      if (menuRef.current && !menuRef.current.contains(e.target as Node)) {
        onClose();
      }
    };
    const handleKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") onClose();
    };
    const handleScroll = () => onClose();
    window.addEventListener("mousedown", handleClick);
    window.addEventListener("keydown", handleKey);
    window.addEventListener("wheel", handleScroll, { passive: true });
    return () => {
      window.removeEventListener("mousedown", handleClick);
      window.removeEventListener("keydown", handleKey);
      window.removeEventListener("wheel", handleScroll);
    };
  }, [target, onClose]);

  if (!target) return null;

  const menuW = 216;
  const menuH = target.isDir ? 156 : 196;
  const left = Math.max(8, Math.min(target.x, window.innerWidth - menuW - 8));
  const top = Math.max(8, Math.min(target.y, window.innerHeight - menuH - 8));

  const btnStyle: React.CSSProperties = {
    color: "var(--text-primary)",
  };

  return (
    <div
      ref={menuRef}
      onContextMenu={(e) => e.preventDefault()}
      className="fixed z-50 w-[216px] overflow-hidden rounded-xl p-1.5 backdrop-blur-xl"
      style={{
        left,
        top,
        background: "var(--bg-surface)",
        border: "1px solid var(--border-strong)",
        boxShadow: "var(--shadow-elevated)",
      }}
    >
      <div
        className="mb-1 truncate border-b px-2.5 pb-1.5 pt-1 text-[11px] font-semibold"
        style={{ borderColor: "var(--border-subtle)", color: "var(--text-muted)" }}
        title={target.path}
      >
        {target.name}
      </div>

      <button
        onClick={() => {
          onOpen(target);
          onClose();
        }}
        className="flex w-full items-center gap-2.5 rounded-lg px-2.5 py-1.5 text-left text-[12.5px] transition-colors hover:bg-blue-500/10"
        style={btnStyle}
      >
        <ExternalLink size={14} style={{ color: "var(--accent-primary)" }} />
        <span>{target.isDir ? (lang === "zh" ? "打开文件夹" : "Open folder") : (lang === "zh" ? "打开文件" : "Open file")}</span>
      </button>

      <button
        onClick={() => {
          onLocate(target.path);
          onClose();
        }}
        className="flex w-full items-center gap-2.5 rounded-lg px-2.5 py-1.5 text-left text-[12.5px] transition-colors hover:bg-blue-500/10"
        style={btnStyle}
      >
        <FolderOpen size={14} style={{ color: "var(--accent-cyan)" }} />
        <span>{lang === "zh" ? "打开文件所在文件夹" : "Show in Explorer"}</span>
      </button>

      {!target.isDir && (
        <button
          onClick={() => {
            onPreview(target.path);
            onClose();
          }}
          className="flex w-full items-center gap-2.5 rounded-lg px-2.5 py-1.5 text-left text-[12.5px] transition-colors hover:bg-blue-500/10"
          style={btnStyle}
        >
          <Eye size={14} style={{ color: "var(--text-secondary)" }} />
          <span>{lang === "zh" ? "预览文件内容" : "Preview content"}</span>
        </button>
      )}

      <button
        onClick={() => {
          onCopyPath(target.path);
          onClose();
        }}
        className="flex w-full items-center gap-2.5 rounded-lg px-2.5 py-1.5 text-left text-[12.5px] transition-colors hover:bg-blue-500/10"
        style={btnStyle}
      >
        <Copy size={14} style={{ color: "var(--text-secondary)" }} />
        <span>{lang === "zh" ? "复制完整路径" : "Copy full path"}</span>
      </button>

      <div className="my-1 border-t" style={{ borderColor: "var(--border-subtle)" }} />

      <button
        onClick={() => {
          onTrash(target);
          onClose();
        }}
        className="flex w-full items-center gap-2.5 rounded-lg px-2.5 py-1.5 text-left text-[12.5px] transition-colors hover:bg-red-500/12"
        style={{ color: "var(--danger-text)" }}
      >
        <Trash2 size={14} />
        <span>{lang === "zh" ? "移至回收站" : "Move to Recycle Bin"}</span>
      </button>
    </div>
  );
};
