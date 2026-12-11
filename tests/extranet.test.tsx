import { beforeEach, describe, expect, it } from "vitest";
import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import type { ExtranetOverview as Overview, ExtranetSide, ImportPreview, Manifest, PackageEntry, Project, ReturnBranch, Verdict } from "@/bindings";
import { ExtranetOverview } from "@/features/extranet/ExtranetOverview";
import { ReturnExport } from "@/features/returns/ReturnExport";
import { environment, extranetProject, mockCommands, renderUI, resetApp } from "./helpers";
import { toasts } from "@/app/runtime";

const project = extranetProject as Project & { side: ExtranetSide };

function manifest(seq: number, kind: Manifest["kind"] = "incr", series = "11111111-aaaa"): Manifest {
  return {
    format: 3,
    kind,
    project: "core",
    repoId: "r",
    mainline: "main",
    series,
    seq,
    createdAt: 1_700_000_000 + seq,
    tool: "3.0.0",
    payload: { file: `core-${kind}-${seq}.bundle`, size: 1024, sha256: "0".repeat(64) },
    refs: [],
  };
}

const entry = (m: Manifest): PackageEntry => ({ file: m.payload.file, path: `/t/${m.payload.file}`, size: 1024, modified: m.createdAt, manifest: m, problem: null });

function overview(queue: { m: Manifest; verdict: Verdict }[]): Overview {
  return {
    mirror: { ready: true, series: "11111111-aaaa", seq: 3, kind: "incr", payload: "x", importedAt: 1_700_000_000, backSeq: 0, branches: 2, tags: 0 },
    dev: { ready: true, problem: null, currentBranch: "main", dirty: [], behindMirror: false },
    queue: queue.map(({ m, verdict }) => ({ package: entry(m), verdict })),
    returns: [],
  };
}

describe("外网概览", () => {
  beforeEach(resetApp);

  it("把下一个可导入的包放在首屏，并按判定展示队列", async () => {
    mockCommands({
      environment: () => environment(),
      extranet_overview: () =>
        overview([
          { m: manifest(3), verdict: { verdict: "imported" } },
          { m: manifest(4), verdict: { verdict: "next" } },
          { m: manifest(6), verdict: { verdict: "gap", missing: [5] } },
          { m: manifest(9, "full", "22222222-bbbb"), verdict: { verdict: "needsConfirm", reason: "newSeries" } },
        ]),
    });
    renderUI(<ExtranetOverview project={project} />);

    expect(await screen.findByRole("button", { name: /导入下一包 #4/ })).toHaveProperty("disabled", false);
    const rows = screen.getAllByRole("row");
    expect(within(rows[3]).getByText("缺口")).toBeTruthy();
    expect(within(rows[3]).getByText("缺少 #5")).toBeTruthy();
    expect(within(rows[3]).queryByRole("button", { name: /导入|确认/ })).toBeNull();
    expect(within(rows[4]).getByRole("button", { name: "查看并确认" })).toBeTruthy();
    expect(within(rows[4]).getByText("开始新的序号组")).toBeTruthy();
  });

  it("需要确认的包必须经过对话框，并把确认凭据原样传给导入命令", async () => {
    const m = manifest(9, "full", "22222222-bbbb");
    const confirmation = { manifestDigest: "d", stateSeries: "11111111-aaaa", stateSeq: 3, mirrorRefs: "h" };
    const preview: ImportPreview = {
      file: m.payload.file,
      manifest: m,
      verdict: { verdict: "needsConfirm", reason: "newSeries" },
      changes: [{ name: "refs/heads/main", old: "a".repeat(40), new: "b".repeat(40) }],
      confirmation,
    };
    const calls = mockCommands({
      environment: () => environment(),
      extranet_overview: () => overview([{ m, verdict: { verdict: "needsConfirm", reason: "newSeries" } }]),
      preview_import: () => preview,
      import_package: () => ({ outcome: { file: m.payload.file, seq: 9, series: m.series!, kind: "full", added: 0, updated: 1, deleted: 0 }, devSyncError: null }),
    });
    const user = userEvent.setup();
    renderUI(<ExtranetOverview project={project} />);

    expect(await screen.findByRole("button", { name: /导入下一包/ })).toHaveProperty("disabled", true);
    await user.click(await screen.findByRole("button", { name: "查看并确认" }));
    const dialog = await screen.findByRole("dialog");
    expect(within(dialog).getByText("开始新的序号组")).toBeTruthy();
    expect(within(dialog).getByText("main")).toBeTruthy();
    await user.click(within(dialog).getByRole("button", { name: "确认导入" }));

    await waitFor(() => expect(calls.import_package).toHaveLength(1));
    expect(calls.import_package[0]).toMatchObject({ projectId: "p2", file: m.payload.file, confirmation });
  });

  it("被拒绝或有缺口的包在对话框中不能导入", async () => {
    const m = manifest(6);
    mockCommands({
      environment: () => environment(),
      extranet_overview: () => overview([{ m, verdict: { verdict: "next" } }]),
      preview_import: () => ({ file: m.payload.file, manifest: m, verdict: { verdict: "gap", missing: [5] }, changes: [], confirmation: null }),
    });
    const user = userEvent.setup();
    renderUI(<ExtranetOverview project={project} />);
    await screen.findByRole("button", { name: /导入下一包 #6/ });
    await user.click(screen.getByRole("button", { name: /导入下一包/ }));
    const dialog = await screen.findByRole("dialog");
    expect(await within(dialog).findByText("请先导入 #5。")).toBeTruthy();
    expect(within(dialog).getByRole("button", { name: "导入" })).toHaveProperty("disabled", true);
  });

  it("未找到 Git 时禁用导入", async () => {
    mockCommands({
      environment: () => environment(false),
      extranet_overview: () => overview([{ m: manifest(4), verdict: { verdict: "next" } }]),
    });
    renderUI(<ExtranetOverview project={project} />);
    await waitFor(() => expect(screen.getByRole("button", { name: /导入下一包/ })).toHaveProperty("disabled", true));
    expect(await screen.findByRole("button", { name: "导入" })).toHaveProperty("disabled", true);
  });
});

describe("回传导出", () => {
  beforeEach(resetApp);

  it("显示全部时仍只导出有提交的分支，收回后的分支可被选择", async () => {
    const user = userEvent.setup();
    const target = { kind: "external", checkoutId: "checkout-42" } as const;
    const main: ReturnBranch = { branch: "main", base: "main", baseSource: "recorded", commits: 0, head: null, workspace: null, unharvested: 0, harvestTarget: null };
    let feature: ReturnBranch = { ...main, branch: "feature/ext", workspace: "ext", unharvested: 2, harvestTarget: target };
    const calls = mockCommands({
      environment: () => environment(),
      extranet_overview: () => overview([]),
      return_branches: ({ all }) => all ? [feature, main] : [feature],
      harvest_workspace: () => {
        feature = { ...feature, commits: 2, unharvested: 0, harvestTarget: null };
        return { branch: feature.branch, old: null, new: "a".repeat(40), commits: 2, uncommitted: 0 };
      },
      export_return: () => ({ file: "core-back-0001.bundle", seq: 1, branches: [feature.branch], commits: 2, warnings: [] }),
    });
    renderUI(<ReturnExport project={project} />);

    expect(await screen.findByRole("checkbox", { name: "选择 feature/ext" })).toHaveProperty("disabled", true);
    expect(screen.queryByRole("checkbox", { name: "选择 main" })).toBeNull();
    await user.click(screen.getByRole("checkbox", { name: "显示全部分支" }));
    expect(await screen.findByRole("checkbox", { name: "选择 main" })).toHaveProperty("disabled", true);
    await user.click(screen.getByRole("button", { name: "先收回" }));
    expect(calls.harvest_workspace).toEqual([{ projectId: project.id, target, expectedBranch: "feature/ext" }]);
    await waitFor(() => expect(screen.getByRole("checkbox", { name: "选择 feature/ext" })).toHaveProperty("disabled", false));
    await user.click(screen.getByRole("checkbox", { name: "全选可回传分支" }));
    await user.click(screen.getByRole("button", { name: "导出回传包 #1" }));
    expect(calls.export_return).toEqual([{ projectId: project.id, branches: ["feature/ext"] }]);
  });

  it("分支名可复制且不改变勾选；按主线推断的基准带提醒", async () => {
    const user = userEvent.setup();
    const hotfix: ReturnBranch = { branch: "hotfix/648383", base: "CT_REL", baseSource: "workspace", commits: 1, head: null, workspace: "yong-hu-guan-li", unharvested: 0, harvestTarget: null };
    const orphan: ReturnBranch = { ...hotfix, branch: "orphan", base: "main", baseSource: "mainline", workspace: null };
    mockCommands({
      environment: () => environment(),
      extranet_overview: () => overview([]),
      return_branches: () => [hotfix, orphan],
    });
    renderUI(<ReturnExport project={project} />);

    const box = await screen.findByRole("checkbox", { name: "选择 hotfix/648383" });
    await user.click(screen.getByRole("button", { name: "复制分支名 hotfix/648383" }));
    expect(await navigator.clipboard.readText()).toBe("hotfix/648383");
    expect(box.getAttribute("aria-checked")).toBe("false");
    await waitFor(() => expect(toasts.get().some((t) => t.title === "已复制分支名")).toBe(true));

    expect(screen.getAllByLabelText("按主线推断")).toHaveLength(1);
    const row = screen.getByRole("checkbox", { name: "选择 orphan" }).closest("tr")!;
    expect(within(row).getByLabelText("按主线推断")).toBeTruthy();
  });
});
