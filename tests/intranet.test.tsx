import { beforeEach, describe, expect, it } from "vitest";
import { screen, waitFor, within } from "@testing-library/react";
import userEvent, { type UserEvent } from "@testing-library/user-event";
import type { IntranetReturns as Returns, PushPlan } from "@/bindings";
import { IntranetReturns } from "@/features/intranet/IntranetReturns";
import { toasts } from "@/app/runtime";
import { environment, mockCommands, renderUI, resetApp } from "./helpers";

const oid = (c: string) => c.repeat(40);

const returns: Returns = {
  packages: [],
  receipts: [
    {
      key: "k".repeat(64),
      seq: 1,
      file: "core-back-0001.bundle",
      receivedAt: 1_700_000_000,
      items: [
        {
          source: "feature/x",
          local: "review/1/feature/x",
          oid: oid("b"),
          base: "main",
          state: "pending",
          reviewExists: true,
          fastForwarded: false,
          pushed: false,
          commits: [{ sha: oid("b"), author: "a", email: "a@x", date: "2026-12-01T00:00:00Z", subject: "feat" }],
        },
      ],
    },
  ],
};

const plan = (nonFastForward: boolean): PushPlan => ({
  planId: "plan-1",
  branch: "review/1/feature/x",
  sourceOid: oid("b"),
  targetRef: "refs/heads/feature/x",
  remoteUrl: "https://***@gitlab.local/core.git",
  remoteOid: nonFastForward ? oid("c") : null,
  commits: returns.receipts[0].items[0].commits,
  nonFastForward,
});

async function openPush(user: UserEvent) {
  await user.click(await screen.findByRole("button", { name: /推送/ }));
  return screen.findByRole("dialog");
}

describe("内网回传推送确认", () => {
  beforeEach(resetApp);

  it("非快进推送必须勾选覆盖确认，并以 force 执行", async () => {
    const calls = mockCommands({
      environment: () => environment(),
      intranet_returns: () => returns,
      prepare_push: () => plan(true),
      execute_push: () => ({ result: "pushed", target: "refs/heads/feature/x" }),
      discard_push: () => null,
    });
    const user = userEvent.setup();
    renderUI(<IntranetReturns projectId="p1" workDir="/w" />);

    const dialog = await openPush(user);
    expect(calls.prepare_push[0]).toMatchObject({ branch: "review/1/feature/x" });
    expect(within(dialog).getByText(/非快进推送/)).toBeTruthy();
    const push = within(dialog).getByRole("button", { name: "推送" });
    expect(push).toHaveProperty("disabled", true);

    await user.click(within(dialog).getByRole("checkbox"));
    expect(push).toHaveProperty("disabled", false);
    await user.click(push);
    await waitFor(() => expect(calls.execute_push).toHaveLength(1));
    expect(calls.execute_push[0]).toMatchObject({ planId: "plan-1", force: true });
  });

  it("快进推送不需要覆盖确认；结果未知时提示远程状态", async () => {
    const calls = mockCommands({
      environment: () => environment(),
      intranet_returns: () => returns,
      prepare_push: () => plan(false),
      execute_push: () => ({ result: "unknown", remoteOid: oid("d"), detail: "ls-remote 超时" }),
      discard_push: () => null,
    });
    const user = userEvent.setup();
    renderUI(<IntranetReturns projectId="p1" workDir="/w" />);

    const dialog = await openPush(user);
    expect(within(dialog).queryByRole("checkbox")).toBeNull();
    await user.click(within(dialog).getByRole("button", { name: "推送" }));
    await waitFor(() => expect(calls.execute_push?.[0]).toMatchObject({ force: false }));
    await waitFor(() => expect(toasts.get().some((t) => t.title.startsWith("推送结果未知") && t.detail === "ls-remote 超时")).toBe(true));
  });

  it("取消推送会作废计划", async () => {
    const calls = mockCommands({
      environment: () => environment(),
      intranet_returns: () => returns,
      prepare_push: () => plan(false),
      discard_push: () => null,
    });
    const user = userEvent.setup();
    renderUI(<IntranetReturns projectId="p1" workDir="/w" />);
    const dialog = await openPush(user);
    await user.click(within(dialog).getByRole("button", { name: "取消" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(calls.discard_push[0]).toMatchObject({ planId: "plan-1" });
    expect(calls.execute_push).toBeUndefined();
  });
});

describe("内网回传分支名复制", () => {
  beforeEach(resetApp);

  it("复制接收分支与原分支名；接收分支已清理时没有复制按钮", async () => {
    const item = returns.receipts[0].items[0];
    const cleaned = { ...item, source: "feature/y", local: "review/1/feature/y", reviewExists: false, state: "cleaned" as const };
    mockCommands({
      environment: () => environment(),
      intranet_returns: () => ({ ...returns, receipts: [{ ...returns.receipts[0], items: [item, cleaned] }] }),
    });
    const user = userEvent.setup();
    renderUI(<IntranetReturns projectId="p1" workDir="/w" />);

    await user.click(await screen.findByRole("button", { name: "复制分支名 review/1/feature/x" }));
    expect(await navigator.clipboard.readText()).toBe("review/1/feature/x");
    await user.click(screen.getByRole("button", { name: "复制分支名 feature/x" }));
    expect(await navigator.clipboard.readText()).toBe("feature/x");
    expect(screen.getByRole("button", { name: "复制分支名 feature/y" })).toBeTruthy();
    expect(screen.queryByRole("button", { name: "复制分支名 review/1/feature/y" })).toBeNull();
  });
});
