import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { ArrowDownToLine, CircleAlert, GitBranch, PackagePlus, Send } from "lucide-react";
import { commands } from "@/bindings";
import type { ExtranetSide, Project, WorkspaceRef } from "@/bindings";
import { Badge, Button, Card, CardHeader, Checkbox, Empty, Mono, Notice, PageHeader, Table, Td, Th, Tooltip } from "@/ui";
import { errorText, shortSha } from "@/lib/format";
import { keys } from "@/app/config";
import { useBlocked } from "@/app/nav";
import { run, toast } from "@/app/runtime";
import { BranchName, PackageTable, PathLine } from "../shared";

export function ReturnExport({ project }: { project: Project & { side: ExtranetSide } }) {
  const blocked = useBlocked();
  const [showAll, setShowAll] = useState(false);
  const branches = useQuery({ queryKey: [...keys.project(project.id, "returnBranches"), showAll], queryFn: () => commands.returnBranches(project.id, showAll) });
  const overview = useQuery({ queryKey: keys.project(project.id, "extranet"), queryFn: () => commands.extranetOverview(project.id) });
  const [picked, setPicked] = useState<Set<string>>(new Set());
  const list = branches.data ?? [];
  const eligible = list.filter((b) => b.commits > 0);
  const selected = eligible.filter((b) => picked.has(b.branch));
  const commitCount = selected.reduce((n, b) => n + b.commits, 0);
  const unharvested = selected.filter((b) => b.unharvested > 0);
  const dirty = overview.data?.dev.dirty.length ?? 0;
  const nextSeq = (overview.data?.mirror.backSeq ?? 0) + 1;

  const toggle = (branch: string, on: boolean) =>
    setPicked((prev) => {
      const next = new Set(prev);
      if (on) next.add(branch);
      else next.delete(branch);
      return next;
    });
  const allOn = eligible.length > 0 && selected.length === eligible.length;

  const exportNow = () =>
    run("导出回传包", async () => {
      const r = await commands.exportReturn(project.id, selected.map((b) => b.branch));
      toast("success", `已导出回传包 #${r.seq}：${r.file}`, `${r.branches.length} 个分支，${r.commits} 个提交`);
      r.warnings.forEach((w) => toast("warning", w));
      setPicked(new Set());
    });

  const harvest = (branch: string, target: WorkspaceRef) =>
    run("收回提交", async () => {
      const r = await commands.harvestWorkspace(project.id, target, branch);
      toast("success", r.commits ? `已收回 ${r.commits} 个提交到开发仓库的 ${r.branch}` : `分支 ${r.branch} 已是最新`);
      if (r.uncommitted) toast("warning", `工作区还有 ${r.uncommitted} 个未提交的修改，未包含在收回中`);
    });

  return (
    <div className="space-y-4">
      <PageHeader
        title="回传导出"
        tag="EXTRANET"
        subtitle="把开发仓库中有新提交的分支打包，拷贝回内网接收"
        actions={
          <Tooltip content={blocked ?? (selected.length ? null : "先选择要回传的分支")}>
            <span>
              <Button variant="primary" disabled={!!blocked || !selected.length} onClick={exportNow}>
                <PackagePlus />
                导出回传包 #{nextSeq}
              </Button>
            </span>
          </Tooltip>
        }
      />
      {branches.error ? <Notice tone="error" icon={<CircleAlert />} title="无法读取分支">{errorText(branches.error)}</Notice> : null}
      {unharvested.length ? (
        <Notice tone="warning" title="有 ovnfs 工作区的提交尚未收回">
          {unharvested.map((b) => `${b.branch}（${b.unharvested} 个）`).join("、")} 的未收回提交不会包含在回传包中。要包含这些提交，请先收回。
        </Notice>
      ) : null}
      {dirty ? (
        <Notice tone="info" title={`开发仓库有 ${dirty} 个未提交的修改`}>
          回传只包含已提交的内容。
        </Notice>
      ) : null}

      <Card>
        <CardHeader
          icon={<GitBranch />}
          title={showAll ? "全部本地分支" : "待回传分支"}
          actions={
            <>
              <label className="flex items-center gap-2 text-label">
                <Checkbox checked={showAll} onCheckedChange={(v) => setShowAll(v === true)} />
                显示全部分支
              </label>
              {selected.length ? <Badge tone="accent">已选 {selected.length} 个分支 · {commitCount} 个提交</Badge> : <Badge>{list.length}</Badge>}
            </>
          }
        />
        {list.length ? (
          <Table>
            <thead>
              <tr>
                <Th className="w-10">
                  <Checkbox aria-label="全选可回传分支" disabled={!eligible.length} checked={allOn ? true : selected.length ? "indeterminate" : false} onCheckedChange={(v) => setPicked(v === true ? new Set(eligible.map((b) => b.branch)) : new Set())} />
                </Th>
                <Th>分支</Th>
                <Th className="w-32">基准</Th>
                <Th className="w-16 text-right">提交</Th>
                <Th>最新提交</Th>
                <Th className="w-32">工作区</Th>
              </tr>
            </thead>
            <tbody>
              {list.map((b) => {
                const target = b.harvestTarget;
                return (
                  <tr key={b.branch} className="group hover:bg-muted/50">
                    <Td>
                      <Checkbox aria-label={`选择 ${b.branch}`} disabled={!b.commits} checked={b.commits > 0 && picked.has(b.branch)} onCheckedChange={(v) => toggle(b.branch, v === true)} />
                    </Td>
                    <Td>
                      <BranchName name={b.branch} />
                    </Td>
                    <Td className="font-mono text-fg-secondary">
                      {b.baseSource === "mainline" ? (
                        <Tooltip content="未找到记录的基准、上游或所在工作区，按主线推断；可设置 branch.<分支>.offlineSyncBase 指定">
                          <span tabIndex={0} className="inline-flex items-center gap-1 text-warning">
                            <CircleAlert className="size-3.5" aria-label="按主线推断" />
                            {b.base}
                          </span>
                        </Tooltip>
                      ) : (
                        b.base
                      )}
                    </Td>
                    <Td className="text-right font-mono">{b.commits}</Td>
                    <Td className="max-w-0 truncate">
                      {b.head ? <><Mono className="text-accent">{shortSha(b.head.sha)}</Mono> {b.head.subject}</> : null}
                    </Td>
                    <Td>
                      <div className="flex flex-wrap items-center gap-1.5">
                        {b.workspace ? <Badge>{b.workspace}</Badge> : <span className="text-fg-muted">—</span>}
                        {target ? (
                          <>
                            <Badge tone="warning">未收回 {b.unharvested} 个提交</Badge>
                            <Button size="sm" disabled={!!blocked} onClick={() => harvest(b.branch, target)}><ArrowDownToLine />先收回</Button>
                          </>
                        ) : null}
                      </div>
                    </Td>
                  </tr>
                );
              })}
            </tbody>
          </Table>
        ) : branches.data ? (
          <Empty icon={<Send />} title={showAll ? "没有本地分支" : "没有需要回传的分支"}>
            {showAll ? "先同步开发仓库并创建本地分支。" : "开发仓库的本地分支没有需要回传的新提交。"}
          </Empty>
        ) : null}
      </Card>

      <Card>
        <CardHeader title="已导出的回传包" actions={<Badge>{overview.data?.returns.length ?? 0}</Badge>} />
        <PackageTable projectId={project.id} entries={overview.data?.returns ?? []} empty="还没有导出过回传包" />
      </Card>
      <PathLine projectId={project.id} label="传输目录" path={project.transferDir} />
    </div>
  );
}
