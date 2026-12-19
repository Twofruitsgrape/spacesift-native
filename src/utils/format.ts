export function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return "0 B";
  const units = ["B", "KB", "MB", "GB", "TB"];
  const idx = Math.min(Math.floor(Math.log(bytes) / Math.log(1024)), units.length - 1);
  const val = bytes / Math.pow(1024, idx);
  return idx === 0 ? `${Math.round(val)} B` : `${val >= 100 ? val.toFixed(0) : val >= 10 ? val.toFixed(1) : val.toFixed(2)} ${units[idx]}`;
}

export function formatDate(unixSec: number): string {
  if (!unixSec) return "—";
  const d = new Date(unixSec * 1000);
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())} ${pad(d.getHours())}:${pad(d.getMinutes())}`;
}

export function formatShortDate(unixSec: number): string {
  if (!unixSec) return "—";
  const d = new Date(unixSec * 1000);
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
}

export function splitHighlightTerms(query: string): string[] {
  return query
    .split(/\s+/)
    .map((s) => s.trim())
    .filter((s) => s.length > 0 && !s.toLowerCase().startsWith("ext:"))
    .sort((a, b) => b.length - a.length);
}

export interface HighlightPart {
  text: string;
  hit: boolean;
}

export function buildHighlights(text: string, terms: string[]): HighlightPart[] {
  if (!text || terms.length === 0) return [{ text, hit: false }];
  const escaped = terms.map((t) => t.replace(/[.*+?^${}()|[\]\\]/g, "\\$&"));
  const re = new RegExp(`(${escaped.join("|")})`, "gi");
  const parts: HighlightPart[] = [];
  let last = 0;
  let m: RegExpExecArray | null;
  while ((m = re.exec(text)) !== null) {
    if (m.index > last) {
      parts.push({ text: text.slice(last, m.index), hit: false });
    }
    parts.push({ text: m[0], hit: true });
    last = m.index + m[0].length;
    if (m[0].length === 0) break;
  }
  if (last < text.length) {
    parts.push({ text: text.slice(last), hit: false });
  }
  return parts;
}

export function badgeStyleForExt(ext: string): { label: string; bg: string; fg: string } {
  const e = ext.toLowerCase().replace(/^\./, "");
  switch (e) {
    case "pdf":
    case "ofd":
      return { label: e.toUpperCase(), bg: "#fee2e2", fg: "#dc2626" };
    case "doc":
    case "docx":
    case "docm":
    case "dotx":
    case "wps":
    case "odt":
    case "rtf":
      return { label: e.toUpperCase().slice(0, 4), bg: "#dbeafe", fg: "#2563eb" };
    case "xls":
    case "xlsx":
    case "xlsm":
    case "xlsb":
    case "et":
    case "ods":
    case "csv":
    case "tsv":
      return { label: e.toUpperCase().slice(0, 4), bg: "#dcfce7", fg: "#16a34a" };
    case "ppt":
    case "pptx":
    case "pptm":
    case "dps":
    case "odp":
      return { label: e.toUpperCase().slice(0, 4), bg: "#ffedd5", fg: "#ea580c" };
    case "dwg":
    case "dxf":
      return { label: e.toUpperCase(), bg: "#ccfbf1", fg: "#0d9488" };
    case "step":
    case "stp":
    case "iges":
    case "igs":
    case "sldprt":
    case "sldasm":
    case "slddrw":
    case "stl":
    case "obj":
    case "3mf":
    case "ply":
      return { label: e.toUpperCase().slice(0, 4), bg: "#ede9fe", fg: "#7c3aed" };
    case "mph":
    case "mat":
    case "slx":
    case "mlx":
    case "inp":
    case "cdb":
    case "wbpj":
      return { label: e.toUpperCase().slice(0, 4), bg: "#cffafe", fg: "#0891b2" };
    case "zip":
    case "rar":
    case "7z":
    case "tar":
    case "tgz":
    case "gz":
      return { label: e.toUpperCase().slice(0, 4), bg: "#fef3c7", fg: "#d97706" };
    case "eml":
    case "msg":
      return { label: e.toUpperCase(), bg: "#e0e7ff", fg: "#4f46e5" };
    case "png":
    case "jpg":
    case "jpeg":
    case "bmp":
    case "tif":
    case "tiff":
    case "webp":
      return { label: e.toUpperCase().slice(0, 4), bg: "#fce7f3", fg: "#db2777" };
    default:
      return { label: (e || "FILE").toUpperCase().slice(0, 4), bg: "#e2e8f0", fg: "#334155" };
  }
}

export const FILTER_PRESETS: { id: string; labelZh: string; labelEn: string; exts: string[] | null }[] = [
  { id: "all", labelZh: "全部", labelEn: "All", exts: null },
  { id: "pdf", labelZh: "PDF/OFD", labelEn: "PDF/OFD", exts: [".pdf", ".ofd"] },
  {
    id: "office",
    labelZh: "Office",
    labelEn: "Office",
    exts: [".doc", ".docx", ".docm", ".dotx", ".xls", ".xlsx", ".xlsm", ".xlsb", ".ppt", ".pptx", ".pptm", ".odt", ".ods", ".odp", ".wps", ".et", ".dps", ".rtf"],
  },
  { id: "cad", labelZh: "CAD", labelEn: "CAD", exts: [".dxf", ".dwg", ".ctb", ".stb", ".lsp", ".scr"] },
  {
    id: "3d",
    labelZh: "三维模型",
    labelEn: "3D",
    exts: [".step", ".stp", ".iges", ".igs", ".obj", ".stl", ".ply", ".3mf", ".sldprt", ".sldasm", ".slddrw"],
  },
  {
    id: "eng",
    labelZh: "工程仿真",
    labelEn: "CAE",
    exts: [".mph", ".mat", ".mlx", ".mdl", ".slx", ".slxc", ".mldatx", ".inp", ".cdb", ".anf", ".wbpj", ".dat", ".sta", ".jnl", ".rpy"],
  },
  {
    id: "code",
    labelZh: "文本/代码",
    labelEn: "Code",
    exts: [".txt", ".md", ".csv", ".tsv", ".log", ".json", ".xml", ".yaml", ".yml", ".toml", ".ini", ".py", ".js", ".ts", ".tsx", ".rs", ".go", ".c", ".cpp", ".h", ".java", ".cs", ".html", ".css", ".sql", ".ipynb"],
  },
  {
    id: "archive",
    labelZh: "压缩包",
    labelEn: "Archive",
    exts: [".zip", ".rar", ".7z", ".tar", ".tgz", ".gz"],
  },
];
