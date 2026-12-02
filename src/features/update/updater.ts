import { check, type Update } from "@tauri-apps/plugin-updater";
import { relaunch } from "@tauri-apps/plugin-process";
import { createStore } from "@/lib/store";

/**
 * 应用更新：对照 GitHub Releases 上由 CI 签名生成的 latest.json。
 *  - 启动 15 秒后自动检查，之后每 6 小时一次；自动检查失败保持安静（内网离线很常见）。
 *  - 手动检查失败显示原因与发布页链接。
 *  - 下载显示进度并校验签名；有修改操作运行时不允许重启。
 */
export const RELEASES_URL = "https://github.com/laplacesc/git-offline-sync/releases/latest";

const AUTO_DELAY_MS = 15_000;
const AUTO_INTERVAL_MS = 6 * 60 * 60 * 1000;
const AUTO_TIMEOUT_MS = 8_000;
const MANUAL_TIMEOUT_MS = 15_000;

type UpdateStatus = "idle" | "checking" | "upToDate" | "available" | "downloading" | "downloaded" | "installed" | "error";

export interface UpdateState {
  status: UpdateStatus;
  version?: string;
  notes?: string;
  /** 0–100；服务器没给总大小时为空。 */
  progress?: number;
  error?: string;
}

export const updateState = createStore<UpdateState>({ status: "idle" });
let pending: Update | null = null;

const patch = (p: Partial<UpdateState>) => updateState.set((s) => ({ ...s, ...p }));

/** 有可操作的更新（导航栏显示提示）。 */
export function hasUpdate(s: UpdateState): boolean {
  return s.status === "available" || s.status === "downloading" || s.status === "downloaded" || s.status === "installed";
}

/** 把插件的英文错误转成中文说明；无法识别时保留原文。 */
export function describeUpdateError(e: unknown): string {
  const raw = e instanceof Error ? e.message : String(e);
  if (/Could not fetch a valid release JSON/i.test(raw)) {
    return "最新发布中没有应用内更新信息（latest.json），请打开发布页手动下载。";
  }
  if (/error sending request|timed out|timeout|dns|connect|network/i.test(raw)) {
    return "无法连接到更新服务器，请检查网络。内网离线环境无法检查更新。";
  }
  if (/signature/i.test(raw)) {
    return "更新包签名校验失败，已停止更新，请从发布页手动下载安装。";
  }
  return raw;
}

function replacePending(next: Update | null) {
  if (pending && pending !== next) void pending.close().catch(() => undefined);
  pending = next;
}

export async function checkForUpdates(manual = false): Promise<void> {
  const { status } = updateState.get();
  if (status === "checking" || status === "downloading" || status === "downloaded" || status === "installed") return;
  patch({ status: "checking", error: undefined });
  try {
    const update = await check({ timeout: manual ? MANUAL_TIMEOUT_MS : AUTO_TIMEOUT_MS });
    replacePending(update);
    updateState.set(
      update
        ? { status: "available", version: update.version, notes: update.body?.trim() || undefined }
        : { status: "upToDate" },
    );
  } catch (e) {
    if (manual) {
      patch({ status: "error", error: describeUpdateError(e) });
    } else {
      // 自动检查失败保持安静；之前发现的新版本仍保留。
      patch({ status: pending ? "available" : "idle", error: undefined });
    }
  }
}

export async function downloadUpdate(): Promise<void> {
  if (!pending || updateState.get().status !== "available") return;
  const update = pending;
  let total = 0;
  let received = 0;
  patch({ status: "downloading", progress: 0, error: undefined });
  try {
    await update.download((event) => {
      if (event.event === "Started") {
        total = event.data.contentLength ?? 0;
        patch({ progress: total ? 0 : undefined });
      } else if (event.event === "Progress") {
        received += event.data.chunkLength;
        if (total) patch({ progress: Math.min(99, Math.round((received / total) * 100)) });
      }
    });
    patch({ status: "downloaded", progress: 100 });
  } catch (e) {
    patch({ status: "available", progress: undefined, error: `下载失败：${describeUpdateError(e)}` });
  }
}

/** 安装并重启。调用方负责在有操作运行时禁用。 */
export async function installAndRestart(): Promise<void> {
  const { status } = updateState.get();
  try {
    if (status === "downloaded" && pending) {
      await pending.install();
      pending = null;
      patch({ status: "installed" });
    }
    if (updateState.get().status === "installed") await relaunch();
  } catch (e) {
    patch({ error: `${status === "installed" ? "重启" : "安装"}失败：${describeUpdateError(e)}` });
  }
}

/** 启动后台定时检查；返回停止函数。开发模式不启动。 */
export function startAutoCheck(): () => void {
  if (import.meta.env.DEV) return () => {};
  const tick = () => void checkForUpdates(false);
  const first = setTimeout(tick, AUTO_DELAY_MS);
  const every = setInterval(tick, AUTO_INTERVAL_MS);
  return () => {
    clearTimeout(first);
    clearInterval(every);
  };
}
