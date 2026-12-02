import { useEffect } from "react";
import { CircleAlert } from "lucide-react";
import type { ExtranetSide, IntranetSide, LoadedConfig, Project } from "@/bindings";
import { Button, Notice } from "@/ui";
import { errorText } from "@/lib/format";
import { ExtranetOverview } from "@/features/extranet/ExtranetOverview";
import { IntranetOverview } from "@/features/intranet/IntranetOverview";
import { IntranetReturns } from "@/features/intranet/IntranetReturns";
import { ReturnExport } from "@/features/returns/ReturnExport";
import { SettingsPage } from "@/features/settings/SettingsPage";
import { Workspaces } from "@/features/workspaces/Workspaces";
import { activeProject, applyTheme, useEnvironment, useLoadedConfig } from "./config";
import { LogPanel, StatusBar } from "./LogPanel";
import { creatingProject, page, type Page } from "./nav";
import { Sidebar } from "./Sidebar";
import { Toasts } from "./Toasts";

const isMac = typeof navigator !== "undefined" && /Mac/.test(navigator.userAgent);

type Intranet = Project & { side: IntranetSide & { role: "intranet" } };
type Extranet = Project & { side: ExtranetSide & { role: "extranet" } };

const isIntranet = (p: Project): p is Intranet => p.side.role === "intranet";
const isExtranet = (p: Project): p is Extranet => p.side.role === "extranet";

/** 当前角色可用的页面；切换角色后不可用的页面回到概览。 */
function resolvePage(p: Project | undefined, current: Page): Page {
  if (!p) return "settings";
  const allowed: Page[] = isIntranet(p) ? ["overview", "returns", "settings"] : ["overview", "workspaces", "returnExport", "settings"];
  return allowed.includes(current) ? current : "overview";
}

function Content({ loaded }: { loaded: LoadedConfig }) {
  const project = activeProject(loaded.config);
  const current = resolvePage(project, page.use());
  if (current === "settings" || !project) return <SettingsPage config={loaded.config} legacyDetected={loaded.legacyDetected} />;
  if (isIntranet(project)) {
    return current === "returns" ? <IntranetReturns projectId={project.id} workDir={project.side.workDir} /> : <IntranetOverview project={project} />;
  }
  if (isExtranet(project)) {
    if (current === "workspaces") return <Workspaces projectId={project.id} root={project.side.workspaceRoot} />;
    if (current === "returnExport") return <ReturnExport project={project} />;
    return <ExtranetOverview project={project} />;
  }
  return null;
}

function GitMissing() {
  const env = useEnvironment();
  if (!env.data || env.data.git.available) return null;
  return (
    <Notice tone="error" icon={<CircleAlert />} title="未找到 Git" className="mb-4">
      <span className="flex items-center justify-between gap-4">
        <span>{env.data.git.problem ?? "所有同步操作已停用。安装 Git 2.36 及以上版本，或在设置中指定 Git 路径。"}</span>
        <Button size="sm" onClick={() => page.set("settings")}>
          打开设置
        </Button>
      </span>
    </Notice>
  );
}

export function App() {
  const q = useLoadedConfig();
  const theme = q.data?.config.theme;

  useEffect(() => {
    if (!theme) return;
    applyTheme(theme);
    if (theme !== "system") return;
    const media = matchMedia("(prefers-color-scheme: dark)");
    const follow = () => applyTheme("system");
    media.addEventListener("change", follow);
    return () => media.removeEventListener("change", follow);
  }, [theme]);

  if (q.error) {
    return (
      <div className="grid h-dvh place-items-center p-8">
        <Notice tone="error" icon={<CircleAlert />} title="无法读取配置">
          {errorText(q.error)}
        </Notice>
      </div>
    );
  }
  if (!q.data) return null;

  const project = activeProject(q.data.config);
  const newProject = () => {
    creatingProject.set(true);
    page.set("settings");
  };

  return (
    <div className="flex h-dvh flex-col">
      {isMac ? <div data-tauri-drag-region className="h-7 shrink-0 border-b border-border bg-sidebar" /> : null}
      <div className="flex min-h-0 flex-1">
        <Sidebar config={q.data.config} project={project} onNewProject={newProject} />
        <main className="min-w-0 flex-1 overflow-y-auto px-6 py-5">
          <div className="mx-auto max-w-[1040px]">
            <GitMissing />
            <Content loaded={q.data} />
          </div>
        </main>
      </div>
      <LogPanel />
      <StatusBar />
      <Toasts />
    </div>
  );
}
