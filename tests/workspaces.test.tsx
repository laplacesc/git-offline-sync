import { beforeEach, describe, expect, it } from "vitest";
import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import type { AppError, WorkspaceStatus } from "@/bindings";
import { toasts } from "@/app/runtime";
import { Workspaces } from "@/features/workspaces/Workspaces";
import { environment, mockCommands, renderUI, resetApp } from "./helpers";

const status = (w: Partial<WorkspaceStatus> & Pick<WorkspaceStatus, "name" | "kind" | "path">): WorkspaceStatus => ({
  backend: "ovnfs",
  checkoutId: null,
  branch: null,
  currentBranch: null,
  base: null,
  stale: false,
  changes: [],
  changeCount: 0,
  head: null,
  ahead: null,
  unharvested: null,
  diverged: false,
  ...w,
});

const list: WorkspaceStatus[] = [
  status({ name: "开发仓库", kind: "main", backend: "worktree", path: "/dev", branch: "main" }),
  status({ name: "wt-1", kind: "external", path: "/checkouts/wt-1", checkoutId: "c-1", branch: "feature/x", currentBranch: "feature/x", unharvested: 2 }),
];

function setup(extra: Record<string, (args: Record<string, unknown>) => unknown> = {}) {
  return mockCommands({
    environment: () => environment(),
    list_workspaces: () => list,
    harvest_workspace: () => ({ branch: "feature/x", old: null, new: "a".repeat(40), commits: 2, uncommitted: 0 }),
    ...extra,
  });
}

describe("工作区页：外部 ovnfs checkout", () => {
  beforeEach(resetApp);

  it("显示外部徽标，没有删除项，收回按 checkout ID 调用", async () => {
    const calls = setup();
    const user = userEvent.setup();
    renderUI(<Workspaces projectId="p2" root="/ws" />);

    const row = (await screen.findByText("wt-1")).closest("li")!;
    expect(within(row).getByText("外部")).toBeTruthy();
    await user.click(within(row).getByRole("button", { name: "更多操作" }));
    expect(await screen.findByRole("menuitem", { name: /复制路径/ })).toBeTruthy();
    expect(screen.getByRole("menuitem", { name: /更新 origin/ })).toBeTruthy();
    expect(screen.queryByRole("menuitem", { name: /删除工作区/ })).toBeNull();
    await user.keyboard("{Escape}");

    await user.click(within(row).getByRole("button", { name: /收回提交/ }));
    await waitFor(() => expect(calls.harvest_workspace).toHaveLength(1));
    expect(calls.harvest_workspace[0]).toMatchObject({ projectId: "p2", target: { kind: "external", checkoutId: "c-1" } });
  });

  it("打开目录与终端经后端校验，失败时显示错误", async () => {
    const denied: AppError = { kind: "invalid", message: "路径不属于当前项目：/checkouts/wt-1", detail: null };
    const failed: AppError = { kind: "invalid", message: "无法启动终端 Otty：本机未安装，请在设置中重新选择终端", detail: null };
    const calls = setup({
      open_path: () => {
        throw denied;
      },
      open_terminal: () => {
        throw failed;
      },
    });
    const user = userEvent.setup();
    renderUI(<Workspaces projectId="p2" root="/ws" />);

    const row = (await screen.findByText("wt-1")).closest("li")!;
    await user.click(within(row).getByRole("button", { name: "打开目录" }));
    await waitFor(() => expect(calls.open_path).toHaveLength(1));
    expect(calls.open_path[0]).toMatchObject({ projectId: "p2", path: "/checkouts/wt-1", reveal: false });
    await waitFor(() => expect(toasts.get().some((t) => t.detail?.includes("路径不属于当前项目"))).toBe(true));

    await user.click(within(row).getByRole("button", { name: "在终端打开" }));
    await waitFor(() => expect(calls.open_terminal).toHaveLength(1));
    expect(calls.open_terminal[0]).toMatchObject({ projectId: "p2", path: "/checkouts/wt-1" });
    await waitFor(() => expect(toasts.get().some((t) => t.detail?.includes("Otty"))).toBe(true));
  });
});

describe("工作区页：外部 git worktree", () => {
  beforeEach(resetApp);

  it("显示同名工作树，允许打开但不提供写操作", async () => {
    const worktree = status({ name: "wt-1", kind: "external", backend: "worktree", path: "/outside/wt-1" });
    const calls = setup({
      list_workspaces: () => [...list, worktree],
      open_path: () => null,
      open_terminal: () => null,
    });
    const user = userEvent.setup();
    renderUI(<Workspaces projectId="p2" root="/ws" />);

    const row = (await screen.findByText(worktree.path)).closest("li")!;
    expect(within(row).getByText("外部")).toBeTruthy();
    expect(within(row).getByText("未检出分支")).toBeTruthy();
    expect(within(row).queryByRole("button", { name: "收回提交" })).toBeNull();
    await user.click(within(row).getByRole("button", { name: "更多操作" }));
    expect(await screen.findByRole("menuitem", { name: /复制路径/ })).toBeTruthy();
    expect(screen.queryByRole("menuitem", { name: /删除工作区|更新 origin/ })).toBeNull();
    await user.keyboard("{Escape}");

    await user.click(within(row).getByRole("button", { name: "打开目录" }));
    await user.click(within(row).getByRole("button", { name: "在终端打开" }));
    expect(calls.open_path).toEqual([{ projectId: "p2", path: worktree.path, reveal: false }]);
    expect(calls.open_terminal).toEqual([{ projectId: "p2", path: worktree.path }]);
  });
});
