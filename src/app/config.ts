import { useQuery } from "@tanstack/react-query";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { commands, type AppConfig, type LoadedConfig, type Project, type Theme } from "@/bindings";
import { queryClient } from "./runtime";

export const keys = {
  config: ["config"] as const,
  environment: ["environment"] as const,
  project: (id: string, part: string) => ["project", id, part] as const,
};

export const useLoadedConfig = () => useQuery({ queryKey: keys.config, queryFn: () => commands.loadConfig(), staleTime: Infinity });
export const useEnvironment = () => useQuery({ queryKey: keys.environment, queryFn: () => commands.environment(), staleTime: 60_000 });

/** 保存配置（后端校验），成功后刷新缓存。失败时抛出 AppError。 */
export async function saveConfig(config: AppConfig): Promise<void> {
  await commands.saveConfig(config);
  queryClient.setQueryData<LoadedConfig>(keys.config, (prev) => (prev ? { ...prev, config } : prev));
  void queryClient.invalidateQueries({ queryKey: keys.environment });
}

export function activeProject(config: AppConfig): Project | undefined {
  return config.projects.find((p) => p.id === config.activeProject) ?? config.projects[0];
}

const THEME_KEY = "app-shell-theme";

/** 应用主题到页面与原生标题栏；记住偏好供下次启动首帧使用。 */
export function applyTheme(theme: Theme) {
  const dark = theme === "dark" || (theme === "system" && matchMedia("(prefers-color-scheme: dark)").matches);
  const root = document.documentElement;
  root.dataset.theme = dark ? "dark" : "light";
  root.style.colorScheme = dark ? "dark" : "light";
  root.style.backgroundColor = dark ? "#09090b" : "#fafafa";
  try {
    localStorage.setItem(THEME_KEY, theme);
  } catch {
    // 无痕/受限存储：首帧可能闪一次，不影响功能。
  }
  if ("__TAURI_INTERNALS__" in window) {
    void getCurrentWindow()
      .setTheme(theme === "system" ? null : theme)
      .catch(() => undefined);
  }
}
