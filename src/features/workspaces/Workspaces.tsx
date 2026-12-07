import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { ArrowDownToLine, CircleAlert, Copy, FolderOpen, GitBranch, Layers, MoreHorizontal, Plus, RefreshCw, SquareTerminal, Trash2 } from "lucide-react";
import { DropdownMenu } from "radix-ui";
import { commands, type WorkspaceRef, type WorkspaceStatus } from "@/bindings";
import { Badge, Button, Card, Empty, Mono, Notice, PageHeader, Tooltip } from "@/ui";
import { errorText, shortSha } from "@/lib/format";
import { keys, useEnvironment } from "@/app/config";
import { useBlocked } from "@/app/nav";
import { run, toast } from "@/app/runtime";
import { openTerminal, revealPath } from "../shared";
import { NewWorkspaceDialog } from "./NewWorkspaceDialog";

export function Workspaces({ projectId, root }: { projectId: string; root: string }) {
  const blocked = useBlocked();
  const env = useEnvironment();
  const q = useQuery({ queryKey: keys.project(projectId, "workspaces"), queryFn: () => commands.listWorkspaces(projectId) });
  const [creating, setCreating] = useState(false);
  const ovnfs = env.data?.ovnfs;

  return (
    <div className="space-y-4">
      <PageHeader
        title="工作区"
        tag="EXTRANET"
        subtitle={<span className="break-all">工作区根目录 <Mono>{root}</Mono></span>}
        actions={
          <Tooltip content={blocked}>
            <span>
              <Button variant="primary" disabled={!!blocked} onClick={() => setCreating(true)}>
                <Plus />
                新建工作区
              </Button>
            </span>
          </Tooltip>
        }
      />
      {ovnfs && !ovnfs.available ? (
        <Notice tone="info" title="未检测到 ovnfs">
          只能使用 git worktree 工作区。{ovnfs.problem ? <span className="text-fg-muted">（{ovnfs.problem}）</span> : null}
        </Notice>
      ) : null}
      {q.error ? <Notice tone="error" icon={<CircleAlert />} title="无法读取工作区">{errorText(q.error)}</Notice> : null}

      {q.data && q.data.length <= 1 ? (
        <Card>
          <Empty icon={<Layers />} title="还没有工作区" action={<Button variant="primary" disabled={!!blocked} onClick={() => setCreating(true)}><Plus />新建工作区</Button>}>
            工作区建在 <Mono>{root}</Mono> 下（ovnfs 工作区由 ovnfs 管理位置）。删除工作区不会删除分支。
          </Empty>
        </Card>
      ) : null}

      <ul className="space-y-2" aria-label="工作区">
        {q.data?.map((w) => <WorkspaceRow key={`${w.kind}:${w.checkoutId ?? w.path}`} w={w} projectId={projectId} blocked={blocked} />)}
      </ul>

      {creating ? <NewWorkspaceDialog projectId={projectId} ovnfs={!!ovnfs?.available} onClose={() => setCreating(false)} /> : null}
    </div>
  );
}

/** 命令中引用工作区：应用记录的按名称，外部 checkout 按 checkout ID。 */
function workspaceRef(w: WorkspaceStatus): WorkspaceRef {
  return w.kind === "external" && w.checkoutId ? { kind: "external", checkoutId: w.checkoutId } : { kind: "recorded", name: w.name };
}

function WorkspaceRow({ w, projectId, blocked }: { w: WorkspaceStatus; projectId: string; blocked: string | null }) {
  const branch = w.currentBranch ?? w.branch;
  const main = w.kind === "main";
  const external = w.kind === "external";
  const switched = w.kind === "recorded" && w.branch && w.currentBranch && w.currentBranch !== w.branch;
  const unharvested = w.unharvested ?? 0;
  const harvestable = w.backend === "ovnfs" && !main;

  const harvest = () =>
    run("收回提交", async () => {
      const r = await commands.harvestWorkspace(projectId, workspaceRef(w), w.currentBranch ?? null);
      toast("success", r.commits ? `已收回 ${r.commits} 个提交到开发仓库的 ${r.branch}` : `分支 ${r.branch} 已是最新`);
      if (r.retired) toast("info", `已删除开发仓库中的旧分支 ${r.retired}`);
      if (r.keptReason) toast("warning", `保留旧分支：${r.keptReason}`);
      if (r.uncommitted) toast("warning", `工作区还有 ${r.uncommitted} 个未提交的修改，未包含在收回中`);
    });

  const remove = async () => {
    const risky = !w.stale && (w.changeCount > 0 || unharvested > 0);
    const lost = [w.changeCount ? `${w.changeCount} 个未提交的修改` : "", unharvested ? `${unharvested} 个未收回的提交` : ""].filter(Boolean).join("和");
    const ok = window.confirm(
      risky ? `工作区 ${w.name} 有${lost}，删除后会丢失。仍要删除吗？` : `删除工作区 ${w.name}？分支 ${w.branch ?? ""} 会保留在开发仓库。`,
    );
    if (!ok) return;
    await run("删除工作区", async () => {
      await commands.removeWorkspace(projectId, workspaceRef(w), risky);
      toast("success", `已删除工作区 ${w.name}`);
    });
  };

  const copy = () => void navigator.clipboard.writeText(w.path).then(() => toast("success", "已复制路径"), (e) => toast("error", "无法复制", errorText(e)));

  return (
    <li className="flex items-center gap-4 rounded-lg border border-border bg-card px-4 py-3">
      <div className="min-w-0 flex-1 space-y-1">
        <div className="flex flex-wrap items-center gap-2">
          <span className="text-emphasis font-semibold">{main ? "主工作树" : w.name}</span>
          <Badge tone={w.backend === "ovnfs" ? "info" : "neutral"}>{main ? "开发仓库" : w.backend === "ovnfs" ? "ovnfs" : "worktree"}</Badge>
          {external ? (
            <Tooltip content={w.backend === "worktree"
              ? "在应用外创建的 git worktree：删除请使用 git worktree remove"
              : "在应用外创建的 ovnfs checkout：可以收回和刷新，删除请使用 ovnfs"}>
              <span>
                <Badge tone="neutral">外部</Badge>
              </span>
            </Tooltip>
          ) : null}
          {w.stale ? <Badge tone="error">失效</Badge> : null}
          {unharvested ? <Badge tone="warning">{unharvested} 个提交未收回</Badge> : null}
          {w.diverged ? <Badge tone="error">与开发仓库分叉</Badge> : null}
          {w.changeCount ? <Badge tone="warning">{w.changeCount} 个未提交修改</Badge> : null}
        </div>
        <div className="flex flex-wrap items-center gap-x-4 gap-y-1 text-label text-fg-secondary">
          <span className="flex items-center gap-1">
            <GitBranch className="size-3.5" aria-hidden />
            <Mono>{branch ?? (external && w.backend === "worktree" ? "未检出分支" : "（分离 HEAD）")}</Mono>
            {w.base ? <span className="text-fg-muted">基于 origin/{w.base}</span> : null}
            {w.ahead ? <Badge tone="accent">+{w.ahead}</Badge> : null}
          </span>
          {w.head ? (
            <span className="min-w-0 truncate">
              <Mono className="text-accent">{shortSha(w.head.sha)}</Mono> {w.head.subject}
            </span>
          ) : null}
        </div>
        {switched ? <p className="text-label text-warning">{harvestable ? `将收回到 ${w.currentBranch}（记录的分支：${w.branch}）` : `目录中检出的是 ${w.currentBranch}，与记录的分支 ${w.branch} 不同`}</p> : null}
        <Mono className="block truncate text-caption text-fg-muted" title={w.path}>
          {w.path}
        </Mono>
      </div>

      {w.stale ? (
        <Button size="sm" variant="danger" disabled={!!blocked} onClick={remove}>
          <Trash2 />
          清理记录
        </Button>
      ) : (
        <div className="flex items-center gap-1.5">
          {harvestable ? (
            <Tooltip content={blocked ?? "把工作区的新提交带回开发仓库（回传导出需要）"}>
              <span>
                <Button size="sm" variant={unharvested ? "primary" : "secondary"} disabled={!!blocked || !unharvested || w.diverged} onClick={harvest}>
                  <ArrowDownToLine />
                  收回提交
                </Button>
              </span>
            </Tooltip>
          ) : null}
          <Tooltip content="在文件管理器中打开">
            <Button size="icon" variant="ghost" aria-label="打开目录" onClick={() => revealPath(projectId, w.path)}>
              <FolderOpen />
            </Button>
          </Tooltip>
          <Tooltip content="在终端打开">
            <Button size="icon" variant="ghost" aria-label="在终端打开" onClick={() => openTerminal(projectId, w.path)}>
              <SquareTerminal />
            </Button>
          </Tooltip>
          <DropdownMenu.Root>
            <DropdownMenu.Trigger asChild>
              <Button size="icon" variant="ghost" aria-label="更多操作">
                <MoreHorizontal />
              </Button>
            </DropdownMenu.Trigger>
            <DropdownMenu.Portal>
              <DropdownMenu.Content align="end" sideOffset={4} className="z-50 min-w-44 rounded-lg border border-border bg-card p-1 text-body shadow-lg">
                <MenuItem onSelect={copy} icon={<Copy />}>复制路径</MenuItem>
                {harvestable ? (
                  <MenuItem disabled={!!blocked} onSelect={() => run("刷新工作区", () => commands.refreshWorkspace(projectId, workspaceRef(w)))} icon={<RefreshCw />}>
                    更新 origin/* 引用
                  </MenuItem>
                ) : null}
                {w.kind === "recorded" ? (
                  <MenuItem disabled={!!blocked} onSelect={remove} icon={<Trash2 />} danger>
                    删除工作区
                  </MenuItem>
                ) : null}
              </DropdownMenu.Content>
            </DropdownMenu.Portal>
          </DropdownMenu.Root>
        </div>
      )}
    </li>
  );
}

function MenuItem({ onSelect, icon, children, disabled, danger }: { onSelect: () => void; icon: React.ReactNode; children: React.ReactNode; disabled?: boolean; danger?: boolean }) {
  return (
    <DropdownMenu.Item
      disabled={disabled}
      onSelect={onSelect}
      className={`flex h-8 cursor-default items-center gap-2 rounded-md px-2 outline-none select-none data-[disabled]:opacity-50 data-[highlighted]:bg-muted [&_svg]:size-4 ${danger ? "text-error" : ""}`}
    >
      {icon}
      {children}
    </DropdownMenu.Item>
  );
}
