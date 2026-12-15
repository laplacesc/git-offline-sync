import { DropdownMenu } from "radix-ui";
import { Activity, ArrowDownToLine, Check, ChevronsUpDown, FolderGit2, LayoutDashboard, Plus, Settings, Upload } from "lucide-react";
import type { AppConfig, Project } from "@/bindings";
import { Badge } from "@/ui";
import { cn } from "@/lib/cn";
import { hasUpdate, updateState } from "@/features/update/updater";
import { creatingProject, page, type Page } from "./nav";
import { run } from "./runtime";
import { saveConfig } from "./config";

const NAV: Record<"intranet" | "extranet", { page: Page; label: string; icon: typeof LayoutDashboard }[]> = {
  intranet: [
    { page: "overview", label: "概览", icon: LayoutDashboard },
    { page: "returns", label: "回传", icon: ArrowDownToLine },
    { page: "activity", label: "活动", icon: Activity },
  ],
  extranet: [
    { page: "overview", label: "概览", icon: LayoutDashboard },
    { page: "workspaces", label: "工作区", icon: FolderGit2 },
    { page: "returnExport", label: "回传导出", icon: Upload },
    { page: "activity", label: "活动", icon: Activity },
  ],
};

const roleLabel = { intranet: "内网", extranet: "外网" } as const;

export function Sidebar({ config, project, onNewProject }: { config: AppConfig; project: Project | undefined; onNewProject: () => void }) {
  const current = page.use();
  const update = updateState.use();
  const items = project ? NAV[project.side.role] : [];

  const switchTo = (id: string) => {
    if (id === project?.id) return;
    void run("切换项目", async () => {
      await saveConfig({ ...config, activeProject: id });
      creatingProject.set(null);
      page.set("overview");
    });
  };

  return (
    <aside className="flex w-[220px] shrink-0 flex-col border-r border-border bg-sidebar">
      <div className="p-3">
        <DropdownMenu.Root>
          <DropdownMenu.Trigger
            aria-label="切换项目"
            className="flex w-full items-center gap-2 rounded-lg border border-border bg-card px-3 py-2 text-left hover:border-border-strong"
          >
            <div className="min-w-0 flex-1">
              {project ? (
                <>
                  <p className="flex items-center gap-1.5">
                    <span className="truncate text-body font-semibold">{project.name}</span>
                    <Badge tone="accent">{roleLabel[project.side.role]}</Badge>
                  </p>
                  <p className="truncate font-mono text-caption text-fg-muted">{project.packageName}</p>
                </>
              ) : (
                <p className="text-body text-fg-secondary">未创建项目</p>
              )}
            </div>
            <ChevronsUpDown className="size-4 shrink-0 text-fg-muted" aria-hidden />
          </DropdownMenu.Trigger>
          <DropdownMenu.Portal>
            <DropdownMenu.Content align="start" sideOffset={4} className="z-50 w-[196px] rounded-lg border border-border bg-card p-1 shadow-lg">
              {config.projects.map((p) => (
                <DropdownMenu.Item
                  key={p.id}
                  onSelect={() => switchTo(p.id)}
                  className="flex h-8 cursor-default items-center gap-2 rounded px-2 text-body outline-none data-highlighted:bg-muted"
                >
                  <span className="min-w-0 flex-1 truncate">{p.name}</span>
                  <Badge>{roleLabel[p.side.role]}</Badge>
                  {p.id === project?.id ? <Check className="size-3.5 text-accent" aria-hidden /> : <span className="size-3.5" />}
                </DropdownMenu.Item>
              ))}
              {config.projects.length ? <DropdownMenu.Separator className="my-1 h-px bg-border" /> : null}
              <DropdownMenu.Item onSelect={onNewProject} className="flex h-8 cursor-default items-center gap-2 rounded px-2 text-body text-accent outline-none data-highlighted:bg-muted">
                <Plus className="size-4" aria-hidden />
                新建项目
              </DropdownMenu.Item>
            </DropdownMenu.Content>
          </DropdownMenu.Portal>
        </DropdownMenu.Root>
      </div>
      <nav aria-label="页面" className="flex flex-1 flex-col gap-0.5 px-3">
        {[...items, { page: "settings" as const, label: "设置", icon: Settings }].map((item) => {
          const Icon = item.icon;
          const active = current === item.page;
          return (
            <button
              key={item.page}
              type="button"
              aria-current={active ? "page" : undefined}
              onClick={() => page.set(item.page)}
              className={cn(
                "flex h-9 items-center gap-2.5 rounded-lg px-3 text-body text-fg-secondary hover:bg-muted hover:text-fg",
                active && "border border-border bg-card font-medium text-accent hover:bg-card hover:text-accent",
              )}
            >
              <Icon className="size-4" aria-hidden />
              <span className="flex-1 text-left">{item.label}</span>
              {item.page === "settings" && hasUpdate(update) ? <Badge tone="solid">有更新</Badge> : null}
            </button>
          );
        })}
      </nav>
    </aside>
  );
}
