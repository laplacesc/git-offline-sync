import { useEffect } from "react";
import { CircleAlert, GitFork, Network, RefreshCw } from "lucide-react";
import type { ExtranetSide, IntranetSide, LoadedConfig, Project } from "@/bindings";
import { Button, Card, CardHeader, Notice, PageHeader } from "@/ui";
import { errorText } from "@/lib/format";
import { ExtranetOverview } from "@/features/extranet/ExtranetOverview";
import { IntranetOverview } from "@/features/intranet/IntranetOverview";
import { IntranetReturns } from "@/features/intranet/IntranetReturns";
import { ReturnExport } from "@/features/returns/ReturnExport";
import { SettingsPage } from "@/features/settings/SettingsPage";
import { Workspaces } from "@/features/workspaces/Workspaces";
import { activeProject, applyTheme, useEnvironment, useLoadedConfig } from "./config";
import { ActivityPage } from "@/features/activity/ActivityPage";
import { StatusBar } from "./StatusBar";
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
  if (!p) return current === "settings" ? "settings" : "overview";
  const allowed: Page[] = isIntranet(p) ? ["overview", "returns", "activity", "settings"] : ["overview", "workspaces", "returnExport", "activity", "settings"];
  return allowed.includes(current) ? current : "overview";
}

function Welcome({ legacyDetected }: { legacyDetected: boolean }) {
  const create = (role: Project["side"]["role"]) => {
    creatingProject.set(role);
    page.set("settings");
  };
  return (
    <div className="space-y-4">
      <PageHeader title="欢迎使用 Git 离线同步" subtitle="按这台电脑的用途创建第一个项目。" />
      {legacyDetected ? (
        <Notice tone="info" title="从 v2 升级">
          v3 不读取 v2 的配置和同步记录。请重新创建项目，并从全量包开始。
        </Notice>
      ) : null}
      <div className="grid grid-cols-2 gap-4">
        <Card>
          <CardHeader icon={<Network />} title="内网端" />
          <div className="space-y-4 p-4">
            <p className="text-fg-secondary">这台电脑能访问内网 GitLab：拉取镜像、导出更新包、接收回传并推送。</p>
            <Button variant="primary" onClick={() => create("intranet")}>创建内网项目</Button>
          </div>
        </Card>
        <Card>
          <CardHeader icon={<GitFork />} title="外网端" />
          <div className="space-y-4 p-4">
            <p className="text-fg-secondary">这台电脑用于开发：导入更新包、管理工作区、导出回传包。</p>
            <Button variant="primary" onClick={() => create("extranet")}>创建外网项目</Button>
          </div>
        </Card>
      </div>
    </div>
  );
}

function Content({ loaded }: { loaded: LoadedConfig }) {
  const project = activeProject(loaded.config);
  const current = resolvePage(project, page.use());
  if (current === "settings") return <SettingsPage config={loaded.config} />;
  if (!project) return <Welcome legacyDetected={loaded.legacyDetected} />;
  if (current === "activity") return <ActivityPage key={project.id} projectId={project.id} />;
  if (isIntranet(project)) {
    return current === "returns" ? <IntranetReturns projectId={project.id} workDir={project.side.workDir} /> : <IntranetOverview project={project} />;
  }
  if (isExtranet(project)) {
    if (current === "workspaces") return <Workspaces projectId={project.id} root={project.side.workspaceRoot} />;
    if (current === "returnExport") return <ReturnExport key={project.id} project={project} />;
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
        <span>{env.data.git.problem ?? "系统 PATH 中没有 Git，请在设置中指定 Git 路径。"} 所有同步操作已禁用。</span>
        <span className="flex shrink-0 gap-2">
          <Button size="sm" loading={env.isFetching} onClick={() => void env.refetch()}>
            <RefreshCw />
            重新检测
          </Button>
          <Button size="sm" onClick={() => page.set("settings")}>打开设置</Button>
        </span>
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
    creatingProject.set("extranet");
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
      <StatusBar />
      <Toasts />
    </div>
  );
}
