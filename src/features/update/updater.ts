import { commands, events } from "@/bindings";
import { createStore } from "@/lib/store";

/**
 * 应用更新：对照 GitHub 上的最新正式发布，下载后按校验文件核对 SHA-256（见 core/update.rs）。
 *  - 启动 15 秒后自动检查，之后每 6 小时一次；自动检查失败保持安静（内网离线很常见）。
 *  - 手动检查失败显示原因与发布页链接。
 *  - 有修改操作运行时不允许安装重启。
 */
export const RELEASES_URL = "https://github.com/laplacesc/git-offline-sync/releases/latest";

const AUTO_DELAY_MS = 15_000;
const AUTO_INTERVAL_MS = 6 * 60 * 60 * 1000;

type UpdateStatus = "idle" | "checking" | "upToDate" | "available" | "downloading" | "downloaded" | "error";

export interface UpdateState {
  status: UpdateStatus;
  version?: string;
  notes?: string;
  /** 0–100。 */
  progress?: number;
  error?: string;
}

export const updateState = createStore<UpdateState>({ status: "idle" });

const patch = (p: Partial<UpdateState>) => updateState.set((s) => ({ ...s, ...p }));

/** 有可操作的更新（导航栏显示提示）。 */
export function hasUpdate(s: UpdateState): boolean {
  return s.status === "available" || s.status === "downloading" || s.status === "downloaded";
}

/** 后端错误已是中文说明。 */
const reason = (e: unknown) => (e as { message?: string }).message ?? String(e);

export async function checkForUpdates(manual = false): Promise<void> {
  const before = updateState.get();
  if (before.status === "checking" || before.status === "downloading" || before.status === "downloaded") return;
  patch({ status: "checking", error: undefined });
  try {
    const update = await commands.checkUpdate(manual);
    updateState.set(update ? { status: "available", version: update.version, notes: update.notes || undefined } : { status: "upToDate" });
  } catch (e) {
    if (manual) {
      patch({ status: "error", error: reason(e) });
    } else {
      // 自动检查失败保持安静；之前发现的新版本仍保留。
      patch({ status: before.status === "available" ? "available" : "idle", error: undefined });
    }
  }
}

export async function downloadUpdate(): Promise<void> {
  if (updateState.get().status !== "available") return;
  patch({ status: "downloading", progress: 0, error: undefined });
  const unlisten = await events.updateProgress.listen((e) => patch({ progress: e.payload }));
  try {
    await commands.downloadUpdate();
    patch({ status: "downloaded", progress: 100 });
  } catch (e) {
    patch({ status: "available", progress: undefined, error: `下载失败：${reason(e)}` });
  } finally {
    unlisten();
  }
}

/** 安装并重启；成功时应用随即退出。调用方负责在有操作运行时禁用。 */
export async function installAndRestart(): Promise<void> {
  try {
    await commands.installUpdate();
  } catch (e) {
    patch({ error: `安装失败：${reason(e)}` });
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
