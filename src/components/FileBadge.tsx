import React from "react";
import { badgeStyleForExt } from "../utils/format";

interface Props {
  ext: string;
  size?: "sm" | "md";
}

export const FileBadge: React.FC<Props> = ({ ext, size = "sm" }) => {
  const { label, bg, fg } = badgeStyleForExt(ext);
  return (
    <span
      className={`inline-flex shrink-0 items-center justify-center rounded-md font-bold tracking-tight ${
        size === "sm" ? "h-6 min-w-[30px] px-1 text-[9.5px]" : "h-9 min-w-[42px] px-1.5 text-[11px]"
      }`}
      style={{ background: bg, color: fg }}
    >
      {label}
    </span>
  );
};
