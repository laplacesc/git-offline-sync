import { QueryClient } from "@tanstack/react-query";
import { commands, events, type LogEvent } from "@/bindings";
import { createStore } from "@/lib/store";
import { errorText, isAppError } from "@/lib/format";

/** 当前修改操作（后端单一执行槽的镜像）。 */
export const operation = createStore<{ id: number | null; label: string | null }>({ id: null, label: null });

type LogLine = LogEvent & { seq: number };
const LOG_LIMIT = 2000;
let logSeq = 0;
export const logs = createStore<LogLine[]>([]);

function appendLog(e: LogEvent) {
  logs.set((prev) => {
    const next = [...prev, { ...e, seq: ++logSeq }];
    return next.length > LOG_LIMIT ? next.slice(next.length - LOG_LIMIT) : next;
  });
}

type Toast = { id: number; tone: "success" | "error" | "warning" | "info"; title: string; detail?: string };
let toastSeq = 0;
export const toasts = createStore<Toast[]>([]);

export function toast(tone: Toast["tone"], title: string, detail?: string) {
  const id = ++toastSeq;
  toasts.set((prev) => [...prev.slice(-3), { id, tone, title, detail }]);
  // 错误需要用户读完，手动关闭；其余自动消失。
  if (tone !== "error") setTimeout(() => dismissToast(id), 6000);
}

export function dismissToast(id: number) {
  toasts.set((prev) => prev.filter((t) => t.id !== id));
}

export const queryClient = new QueryClient({
  defaultOptions: {
    queries: { retry: false, refetchOnWindowFocus: true, staleTime: 2000 },
  },
});

/** 订阅后端事件；返回取消订阅函数。 */
export async function connectEvents(): Promise<() => void> {
  const offs = await Promise.all([
    events.gitLog.listen((e) => appendLog(e.payload)),
    events.operationChanged.listen((e) => {
      operation.set({ id: e.payload.id, label: e.payload.label });
      // 操作结束后刷新所有页面数据。
      if (e.payload.id === null) void queryClient.invalidateQueries();
    }),
  ]);
  const current = await commands.activeOperation();
  operation.set({ id: current.id, label: current.label });
  return () => offs.forEach((off) => off());
}

/**
 * 执行一个修改操作：失败时弹出错误并返回 `undefined`。
 * 前端只做体验上的单飞，真正的互斥由后端执行槽保证。
 */
export async function run<T>(label: string, action: () => Promise<T>): Promise<T | undefined> {
  try {
    return await action();
  } catch (e) {
    const detail = isAppError(e) ? (e.detail ?? undefined) : undefined;
    toast("error", `${label}失败：${errorText(e)}`, detail);
    return undefined;
  } finally {
    void queryClient.invalidateQueries();
  }
}
