import { QueryClient } from "@tanstack/react-query";
import { commands, events, type LogEvent } from "@/bindings";
import { createStore } from "@/lib/store";
import { errorText, isAppError } from "@/lib/format";

/** 当前修改操作（后端单一执行槽的镜像）。 */
export const operation = createStore<{ id: number | null; label: string | null }>({ id: null, label: null });

export type LogLine = LogEvent & { seq: number; op: number };
export const LOG_LIMIT = 2000;
let logSeq = 0;
/** 本次运行内修改操作的输出，按 `op` → `cmd` 归属；只读查询的日志不进入。 */
export const logs = createStore<LogLine[]>([]);
/** 活动记录 id → 本次运行内的操作号。操作号重启后会重复，所以只信结束事件里的映射。 */
export const runOps = createStore<Record<string, number>>({});

/** 超出上限时从最旧的行丢起，但保留 `keepOp`（当前操作）的全部输出。 */
export function trimLogs(lines: LogLine[], keepOp: number | null): LogLine[] {
  let excess = lines.length - LOG_LIMIT;
  if (excess <= 0) return lines;
  return lines.filter((l) => (excess > 0 && l.op !== keepOp ? (excess--, false) : true));
}

export function appendLog(e: LogEvent) {
  if (e.op == null) return;
  const line: LogLine = { ...e, op: e.op, seq: ++logSeq };
  logs.set((prev) => trimLogs([...prev, line], operation.get().id));
}

/** 某个操作的输出：按命令序号分组，`other` 为不属于任何命令的行（错误、提示）。 */
export function outputOf(lines: LogLine[], op: number): { byCmd: Map<number, LogLine[]>; other: LogLine[] } {
  const byCmd = new Map<number, LogLine[]>();
  const other: LogLine[] = [];
  for (const l of lines) {
    if (l.op !== op) continue;
    if (l.cmd == null) other.push(l);
    else byCmd.set(l.cmd, [...(byCmd.get(l.cmd) ?? []), l]);
  }
  return { byCmd, other };
}

type Toast = { id: number; tone: "success" | "error" | "warning" | "info"; title: string; detail?: string; logs?: boolean };
let toastSeq = 0;
export const toasts = createStore<Toast[]>([]);

export function toast(tone: Toast["tone"], title: string, detail?: string, logs?: boolean) {
  const id = ++toastSeq;
  toasts.set((prev) => [...prev.slice(-3), { id, tone, title, detail, logs }]);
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
      const { finished } = e.payload;
      const ended = operation.get().id;
      if (finished && ended !== null) runOps.set((prev) => ({ ...prev, [finished.recordId]: ended }));
      // 每个修改操作都会写记录；结束事件没带记录说明写盘失败（操作结果不受影响）。
      if (e.payload.id === null && ended !== null && !finished) toast("warning", "活动记录保存失败，操作结果不受影响");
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
    toast("error", `${label}失败：${errorText(e)}`, detail, true);
    return undefined;
  } finally {
    void queryClient.invalidateQueries();
  }
}
