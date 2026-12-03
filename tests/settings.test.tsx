import { beforeEach, describe, expect, it } from "vitest";
import { act, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import type { AppConfig, TerminalOptions } from "@/bindings";
import { applyTheme } from "@/app/config";
import { LogPanel } from "@/app/LogPanel";
import { logs } from "@/app/runtime";
import { SettingsPage } from "@/features/settings/SettingsPage";
import { config, environment, extranetProject, mockCommands, renderUI, resetApp } from "./helpers";

const options: TerminalOptions = {
  system: "Terminal",
  presets: [
    { id: "terminal", name: "Terminal", available: true },
    { id: "otty", name: "Otty", available: false },
    { id: "tern", name: "Tern", available: true },
  ],
};

describe("终端设置", () => {
  beforeEach(resetApp);

  it("未安装的预设不可选，选择预设后保存对应配置", async () => {
    const calls = mockCommands({
      environment: () => environment(),
      terminal_options: () => options,
      load_config: () => ({ config: config([extranetProject]), path: "/cfg/config.v3.json", legacyDetected: false }),
      save_config: () => null,
    });
    const user = userEvent.setup();
    renderUI(<SettingsPage config={config([extranetProject])} />);

    const select = await screen.findByRole("combobox", { name: "终端" });
    await waitFor(() => expect(select.textContent).toContain("系统默认（Terminal）"));
    await user.click(select);
    const list = await screen.findByRole("listbox");
    expect(within(list).getByRole("option", { name: "Otty（未安装）" }).getAttribute("aria-disabled")).toBe("true");
    await user.click(within(list).getByRole("option", { name: "Tern" }));
    await user.click(screen.getByRole("button", { name: "保存终端设置" }));

    await waitFor(() => expect(calls.save_config).toHaveLength(1));
    expect((calls.save_config[0].config as AppConfig).terminal).toEqual({ kind: "preset", id: "tern" });
  });
});

describe("日志面板", () => {
  beforeEach(() => {
    resetApp();
    logs.set([]);
  });

  it("切换主题后保留已有日志", async () => {
    mockCommands({ environment: () => environment() });
    logs.set([
      { seq: 1, kind: "cmd", text: "git fetch origin", ts: 0 },
      { seq: 2, kind: "stderr", text: "warning: x", ts: 0 },
    ]);
    renderUI(<LogPanel />);
    expect(await screen.findByText("$ git fetch origin")).toBeTruthy();

    act(() => applyTheme("dark"));
    expect(document.documentElement.dataset.theme).toBe("dark");
    act(() => applyTheme("light"));
    expect(document.documentElement.dataset.theme).toBe("light");
    expect(screen.getByText("$ git fetch origin")).toBeTruthy();
    expect(screen.getByText("warning: x")).toBeTruthy();
  });
});
