import type { AppError, Kind } from "@/bindings";

export const shortSha = (oid: string | null | undefined) => (oid ? oid.slice(0, 8) : "—");

const pad = (n: number) => String(n).padStart(2, "0");

/** 秒级时间戳 → `YYYY-MM-DD HH:mm`。 */
export function formatTime(secs: number | null | undefined): string {
  if (!secs) return "—";
  const d = new Date(secs * 1000);
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())} ${pad(d.getHours())}:${pad(d.getMinutes())}`;
}

export function formatAgo(secs: number | null | undefined, now = Date.now()): string {
  if (!secs) return "";
  const diff = Math.max(0, Math.round(now / 1000 - secs));
  if (diff < 60) return "刚刚";
  if (diff < 3600) return `${Math.floor(diff / 60)} 分钟前`;
  if (diff < 86400) return `${Math.floor(diff / 3600)} 小时前`;
  return `${Math.floor(diff / 86400)} 天前`;
}

export function formatSize(bytes: number | null | undefined): string {
  if (bytes == null) return "—";
  const units = ["B", "KB", "MB", "GB"];
  let n = bytes;
  let i = 0;
  while (n >= 1024 && i < units.length - 1) {
    n /= 1024;
    i++;
  }
  return `${i === 0 ? n : n.toFixed(1)} ${units[i]}`;
}

export const kindLabel: Record<Kind, string> = { full: "全量", incr: "增量", back: "回传" };

export const shortSeries = (s: string | null | undefined) => (s ? s.replaceAll("-", "").slice(0, 8) : "—");

export function isAppError(e: unknown): e is AppError {
  return typeof e === "object" && e !== null && "kind" in e && "message" in e;
}

/** 任意错误 → 用户可读的一行文字。 */
export function errorText(e: unknown): string {
  if (isAppError(e)) return e.message;
  if (e instanceof Error) return e.message;
  return String(e);
}
