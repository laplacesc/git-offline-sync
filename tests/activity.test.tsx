import { beforeEach, describe, expect, it } from "vitest";
import { act, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import type { ActivityRecord, LogEvent } from "@/bindings";
import { appendLog, LOG_LIMIT, logs, operation, outputOf, runOps, trimLogs, type LogLine } from "@/app/runtime";
import { ActivityPage } from "@/features/activity/ActivityPage";
import { mockCommands, renderUI, resetApp } from "./helpers";

const ev = (op: number | null, cmd: number | null, kind: LogEvent["kind"], text: string): LogEvent => ({ kind, text, ts: 0, op, cmd, code: null, durationMs: null });

const record = (over: Partial<ActivityRecord>): ActivityRecord => ({
  id: "r1",
  label: "导出更新包",
  startedAt: Date.now(),
  durationMs: 1200,
  outcome: "ok",
  error: null,
  commands: [],
  detail: null,
  ...over,
});

beforeEach(() => {
  resetApp();
  logs.set([]);
  runOps.set({});
});

describe("日志存储", () => {
  it("丢弃 op 为空的查询事件，并按操作与命令分组", () => {
    appendLog(ev(null, null, "cmd", "git status"));
    appendLog(ev(1, 0, "cmd", "git fetch"));
    appendLog(ev(1, 0, "stderr", "warn"));
    appendLog(ev(1, 1, "cmd", "git bundle"));
    appendLog(ev(1, null, "error", "boom"));
    appendLog(ev(2, 0, "cmd", "git push"));
    expect(logs.get()).toHaveLength(5);
    const out = outputOf(logs.get(), 1);
    expect([...out.byCmd.keys()]).toEqual([0, 1]);
    expect(out.byCmd.get(0)?.map((l) => l.text)).toEqual(["git fetch", "warn"]);
    expect(out.other.map((l) => l.text)).toEqual(["boom"]);
  });

  it("超过上限时从最旧的行丢起，但不截断当前操作", () => {
    const line = (op: number, i: number): LogLine => ({ ...ev(op, 0, "stdout", `l${i}`), op, seq: i });
    const old = Array.from({ length: LOG_LIMIT }, (_, i) => line(1, i));
    const current = Array.from({ length: 50 }, (_, i) => line(2, LOG_LIMIT + i));
    const trimmed = trimLogs([...old, ...current], 2);
    expect(trimmed).toHaveLength(LOG_LIMIT);
    expect(trimmed.filter((l) => l.op === 2)).toHaveLength(50);
    expect(trimmed[0].text).toBe("l50");

    // 当前操作自身超限时不丢它的行。
    const huge = Array.from({ length: LOG_LIMIT + 10 }, (_, i) => line(3, i));
    expect(trimLogs(huge, 3)).toHaveLength(LOG_LIMIT + 10);
  });
});

describe("活动页", () => {
  const failed = record({
    id: "f1",
    label: "推送到 GitLab",
    outcome: "failed",
    error: "remote rejected",
    commands: [
      { text: "git ls-remote origin", code: 0, durationMs: 40 },
      { text: "git push origin x", code: 1, durationMs: 90 },
    ],
  });

  it("失败的命令自动展开并显示本次运行输出，成功的折叠", async () => {
    mockCommands({ list_activity: () => [failed] });
    runOps.set({ f1: 5 });
    logs.set([
      { ...ev(5, 0, "stdout", "ok-output"), op: 5, seq: 1 },
      { ...ev(5, 1, "stderr", "rejected by hook"), op: 5, seq: 2 },
    ]);
    renderUI(<ActivityPage projectId="p1" />);
    expect(await screen.findByText("rejected by hook")).toBeTruthy();
    expect(screen.queryByText("ok-output")).toBeNull();
    expect(screen.getByText("退出码 1")).toBeTruthy();
  });

  it("重启后的记录提示原始输出不可用", async () => {
    mockCommands({ list_activity: () => [failed] });
    renderUI(<ActivityPage projectId="p1" />);
    expect((await screen.findAllByText(/原始输出仅在当次运行中可见/)).length).toBeGreaterThan(0);
  });

  it("“失败”筛选只保留失败与未确认的操作", async () => {
    mockCommands({
      list_activity: () => [failed, record({ id: "o1", label: "导入更新包" }), record({ id: "u1", label: "同步开发仓库", outcome: "unconfirmed" })],
    });
    const user = userEvent.setup();
    renderUI(<ActivityPage projectId="p1" />);
    await screen.findByText("导入更新包");
    await user.click(screen.getByRole("radio", { name: "失败" }));
    expect(screen.queryByText("导入更新包")).toBeNull();
    expect(screen.getByText("同步开发仓库")).toBeTruthy();
  });

  it("复制的文本含摘要、命令、退出码与本次输出", async () => {
    mockCommands({ list_activity: () => [{ ...failed, detail: { summary: "feature/a · 未确认", facts: [{ label: "分支", value: "feature/a" }] } }] });
    runOps.set({ f1: 5 });
    logs.set([{ ...ev(5, 1, "stderr", "rejected by hook"), op: 5, seq: 1 }]);
    const user = userEvent.setup();
    renderUI(<ActivityPage projectId="p1" />);
    await user.click(await screen.findByRole("button", { name: "复制日志" }));
    const text = await navigator.clipboard.readText();
    expect(text).toContain("推送到 GitLab · 失败");
    expect(text).toContain("分支：feature/a");
    expect(text).toContain("$ git push origin x");
    expect(text).toContain("退出码 1");
    expect(text).toContain("rejected by hook");
  });

  it("运行中的操作实时显示输出", async () => {
    mockCommands({ list_activity: () => [] });
    operation.set({ id: 9, label: "导出更新包" });
    renderUI(<ActivityPage projectId="p1" />);
    await screen.findByText("正在导出更新包…");
    act(() => appendLog(ev(9, 0, "stdout", "counting objects")));
    expect(screen.getByText("counting objects")).toBeTruthy();
  });
});
