import type { ReactElement } from "react";
import { render } from "@testing-library/react";
import { QueryClientProvider } from "@tanstack/react-query";
import { mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import type { AppConfig, Environment, Project } from "@/bindings";
import { TooltipProvider } from "@/ui";
import { creatingProject } from "@/app/nav";
import { operation, queryClient, toasts } from "@/app/runtime";

export type Handler = (args: Record<string, unknown>) => unknown;

/** 模拟后端命令；未模拟的命令抛出，便于发现遗漏。返回每个命令的调用参数。 */
export function mockCommands(handlers: Record<string, Handler>) {
  mockWindows("main");
  const calls: Record<string, Record<string, unknown>[]> = {};
  mockIPC((cmd, args) => {
    if (cmd.startsWith("plugin:event|") || cmd.startsWith("plugin:window|")) return null;
    const h = handlers[cmd];
    (calls[cmd] ??= []).push((args ?? {}) as Record<string, unknown>);
    if (!h) throw new Error(`unmocked command ${cmd}`);
    return h((args ?? {}) as Record<string, unknown>);
  });
  return calls;
}

export function renderUI(ui: ReactElement) {
  return render(
    <QueryClientProvider client={queryClient}>
      <TooltipProvider>{ui}</TooltipProvider>
    </QueryClientProvider>,
  );
}

export function resetApp() {
  queryClient.clear();
  creatingProject.set(null);
  operation.set({ id: null, label: null });
  toasts.set([]);
}

export const environment = (gitAvailable = true): Environment => ({
  os: "macos",
  version: "3.0.0",
  configPath: "/cfg/config.v3.json",
  git: { available: gitAvailable, version: gitAvailable ? "2.54.0" : null, problem: gitAvailable ? null : "git: command not found" },
  ovnfs: { available: false, path: null, version: null, problem: "未安装" },
});

export const intranetProject: Project = {
  id: "p1",
  name: "主仓库",
  packageName: "core",
  mainline: "main",
  transferDir: "/t",
  mirrorDir: "/m",
  side: { role: "intranet", gitlabUrl: "https://gitlab.local/core.git", workDir: "/w" },
};

export const extranetProject: Project = {
  id: "p2",
  name: "外网",
  packageName: "core",
  mainline: "main",
  transferDir: "/t",
  mirrorDir: "/m",
  side: { role: "extranet", devRepo: "/dev", userName: "a", userEmail: "a@x", workspaceRoot: "/ws" },
};

export const config = (projects: Project[]): AppConfig => ({
  projects,
  activeProject: projects[0]?.id ?? null,
  gitPath: null,
  ovnfsPath: null,
  theme: "system",
});
