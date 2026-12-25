import { beforeEach, describe, expect, it } from "vitest";
import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import type { AppConfig, AppError, LoadedConfig } from "@/bindings";
import { App } from "@/app/App";
import { page } from "@/app/nav";
import { operation } from "@/app/runtime";
import { UpdateCard } from "@/features/settings/SettingsPage";
import { updateState } from "@/features/update/updater";
import { config, environment, extranetProject, intranetProject, mockCommands, renderUI, resetApp } from "./helpers";

const loaded = (c: AppConfig, legacyDetected = false): LoadedConfig => ({ config: c, path: "/cfg/config.v3.json", legacyDetected });

const emptyIntranet = {
  mirror: { ready: true, branches: 1, tags: 0, fetchedAt: null, lastExport: null, changes: null, pendingExport: false },
  exports: [],
};
const emptyExtranet = {
  mirror: { ready: false, series: null, seq: 0, kind: null, payload: null, importedAt: null, backSeq: 0, branches: 0, tags: 0 },
  dev: { ready: false, problem: null, currentBranch: null, dirty: [], behindMirror: false },
  queue: [],
  returns: [],
};

describe("应用外壳", () => {
  beforeEach(() => {
    resetApp();
    page.set("overview");
  });

  it("只有 v2 配置时显示升级提示，角色入口预选对应的项目表单", async () => {
    const user = userEvent.setup();
    mockCommands({ load_config: () => loaded(config([]), true), environment: () => environment(), terminal_options: () => ({ system: "Terminal", presets: [] }) });
    renderUI(<App />);
    expect(await screen.findByText("从 v2 升级")).toBeTruthy();
    await user.click(screen.getByRole("button", { name: "创建内网项目" }));
    expect(screen.getByRole("textbox", { name: "GitLab 地址" })).toBeTruthy();
    await user.click(screen.getByRole("button", { name: "取消" }));
    await user.click(screen.getByRole("button", { name: "创建外网项目" }));
    expect(screen.getByRole("textbox", { name: "开发仓库" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "创建项目" })).toBeTruthy();
  });

  it("未找到 Git 时提示并禁用同步按钮", async () => {
    mockCommands({
      load_config: () => loaded(config([intranetProject])),
      environment: () => environment(false),
      intranet_overview: () => emptyIntranet,
    });
    renderUI(<App />);
    expect(await screen.findByRole("button", { name: "打开设置" })).toBeTruthy();
    await waitFor(() => expect(screen.getByRole("button", { name: /导出更新包/ })).toHaveProperty("disabled", true));
    expect(screen.getByRole("button", { name: /从 GitLab 拉取/ })).toHaveProperty("disabled", true);
  });

  it("重新检测找到 Git 后恢复同步按钮", async () => {
    let available = false;
    const user = userEvent.setup();
    mockCommands({ load_config: () => loaded(config([intranetProject])), environment: () => environment(available), intranet_overview: () => emptyIntranet });
    renderUI(<App />);
    const retry = await screen.findByRole("button", { name: "重新检测" });
    available = true;
    await user.click(retry);
    await waitFor(() => expect(screen.getByRole("button", { name: /导出更新包/ })).toHaveProperty("disabled", false));
    expect(screen.queryByRole("button", { name: "重新检测" })).toBeNull();
  });

  it("切换到外网项目后导航随角色变化并打开概览", async () => {
    let current = config([intranetProject, extranetProject]);
    const calls = mockCommands({
      load_config: () => loaded(current),
      environment: () => environment(),
      intranet_overview: () => emptyIntranet,
      intranet_returns: () => ({ packages: [], receipts: [] }),
      extranet_overview: () => emptyExtranet,
      save_config: (args) => {
        current = args.config as AppConfig;
        return null;
      },
    });
    const user = userEvent.setup();
    renderUI(<App />);

    const nav = await screen.findByRole("navigation");
    await user.click(within(nav).getByRole("button", { name: /回传/ }));
    expect(await screen.findByRole("heading", { name: /^回传/ })).toBeTruthy();
    expect(within(nav).queryByRole("button", { name: /工作区/ })).toBeNull();

    await user.click(screen.getByRole("button", { name: "切换项目" }));
    await user.click(await screen.findByRole("menuitem", { name: /外网/ }));
    await waitFor(() => expect(calls.save_config?.[0]).toMatchObject({ config: { activeProject: "p2" } }));
    expect(await screen.findByRole("heading", { name: /^概览/ })).toBeTruthy();
    expect(within(screen.getByRole("navigation")).getByRole("button", { name: /工作区/ })).toBeTruthy();
    expect(within(screen.getByRole("navigation")).getByRole("button", { name: /回传导出/ })).toBeTruthy();
  });

  it("保存配置失败时在表单中显示核心层的错误", async () => {
    const error: AppError = { kind: "invalid", message: "项目「外网」的开发仓库与镜像目录不能相互包含", detail: null };
    mockCommands({
      load_config: () => loaded(config([extranetProject])),
      environment: () => environment(),
      save_config: () => {
        throw error;
      },
    });
    page.set("settings");
    const user = userEvent.setup();
    renderUI(<App />);
    await user.click(await screen.findByRole("button", { name: "保存更改" }));
    expect(await screen.findByText(error.message)).toBeTruthy();
  });
});

describe("应用更新", () => {
  beforeEach(resetApp);

  it("有操作运行时不能安装并重启", async () => {
    mockCommands({ environment: () => environment() });
    updateState.set({ status: "downloaded", version: "3.0.1" });
    operation.set({ id: 1, label: "导入更新包" });
    renderUI(<UpdateCard />);
    expect(await screen.findByRole("button", { name: "安装并重启" })).toHaveProperty("disabled", true);
    expect(screen.getByText("有操作正在运行，完成后才能重启")).toBeTruthy();
  });

  it("检查、下载后安装，安装失败时可重试", async () => {
    const calls = mockCommands({
      environment: () => environment(),
      check_update: () => ({ version: "3.0.1", notes: "修复若干问题" }),
      download_update: () => null,
      install_update: () => {
        throw { kind: "io", message: "磁盘已满", detail: null };
      },
    });
    updateState.set({ status: "idle" });
    const user = userEvent.setup();
    renderUI(<UpdateCard />);
    await user.click(await screen.findByRole("button", { name: "检查更新" }));
    expect(await screen.findByText("修复若干问题")).toBeTruthy();
    await user.click(screen.getByRole("button", { name: "下载" }));
    await user.click(await screen.findByRole("button", { name: "安装并重启" }));
    expect(await screen.findByText("安装失败：磁盘已满")).toBeTruthy();
    expect(screen.getByRole("button", { name: "安装并重启" })).toHaveProperty("disabled", false);
    expect(calls.check_update).toEqual([{ manual: true }]);
  });

  it("手动检查失败时显示原因与发布页入口", async () => {
    mockCommands({
      environment: () => environment(),
      check_update: () => {
        throw { kind: "invalid", message: "无法连接到更新服务器，请检查网络。", detail: null };
      },
    });
    updateState.set({ status: "idle" });
    renderUI(<UpdateCard />);
    await userEvent.setup().click(await screen.findByRole("button", { name: "检查更新" }));
    expect(await screen.findByText(/无法连接到更新服务器/)).toBeTruthy();
    expect(screen.getByRole("button", { name: "打开发布页" })).toBeTruthy();
  });
});
