import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { CircleAlert, GitBranch, PackagePlus, Send } from "lucide-react";
import { commands, type ExtranetSide, type Project } from "@/bindings";
import { Badge, Button, Card, CardHeader, Checkbox, Empty, Mono, Notice, PageHeader, Table, Td, Th, Tooltip } from "@/ui";
import { errorText, shortSha } from "@/lib/format";
import { keys } from "@/app/config";
import { useBlocked } from "@/app/nav";
import { run, toast } from "@/app/runtime";
import { PackageTable, PathLine } from "../shared";

export function ReturnExport({ project }: { project: Project & { side: ExtranetSide } }) {
  const blocked = useBlocked();
  const branches = useQuery({ queryKey: keys.project(project.id, "returnBranches"), queryFn: () => commands.returnBranches(project.id) });
  const overview = useQuery({ queryKey: keys.project(project.id, "extranet"), queryFn: () => commands.extranetOverview(project.id) });
  const [picked, setPicked] = useState<Set<string>>(new Set());
  const list = branches.data ?? [];
  const selected = list.filter((b) => picked.has(b.branch));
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
  const allOn = list.length > 0 && selected.length === list.length;

  const exportNow = () =>
    run("导出回传包", async () => {
      const r = await commands.exportReturn(project.id, selected.map((b) => b.branch));
      toast("success", `已导出回传包 #${r.seq}：${r.file}`, `${r.branches.length} 个分支，${r.commits} 个提交`);
      r.warnings.forEach((w) => toast("warning", w));
      setPicked(new Set());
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
          {unharvested.map((b) => `${b.branch}（${b.workspace ?? ""}，${b.unharvested} 个）`).join("、")} 的新提交不会包含在回传包中。请先在「工作区」页收回提交。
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
          title="有新提交的分支"
          actions={selected.length ? <Badge tone="accent">已选 {selected.length} 个分支 · {commitCount} 个提交</Badge> : <Badge>{list.length}</Badge>}
        />
        {list.length ? (
          <Table>
            <thead>
              <tr>
                <Th className="w-10">
                  <Checkbox aria-label="全选" checked={allOn ? true : selected.length ? "indeterminate" : false} onCheckedChange={(v) => setPicked(v === true ? new Set(list.map((b) => b.branch)) : new Set())} />
                </Th>
                <Th>分支</Th>
                <Th className="w-32">基准</Th>
                <Th className="w-16 text-right">提交</Th>
                <Th>最新提交</Th>
                <Th className="w-32">工作区</Th>
              </tr>
            </thead>
            <tbody>
              {list.map((b) => (
                <tr key={b.branch} className="hover:bg-muted/50">
                  <Td>
                    <Checkbox aria-label={`选择 ${b.branch}`} checked={picked.has(b.branch)} onCheckedChange={(v) => toggle(b.branch, v === true)} />
                  </Td>
                  <Td className="font-mono">{b.branch}</Td>
                  <Td className="font-mono text-fg-secondary">{b.base}</Td>
                  <Td className="text-right font-mono">{b.commits}</Td>
                  <Td className="max-w-0 truncate">
                    {b.head ? (
                      <>
                        <Mono className="text-accent">{shortSha(b.head.sha)}</Mono> {b.head.subject}
                      </>
                    ) : null}
                  </Td>
                  <Td>
                    {b.workspace ? <Badge tone={b.unharvested ? "warning" : "neutral"}>{b.workspace}{b.unharvested ? ` · ${b.unharvested} 未收回` : ""}</Badge> : <span className="text-fg-muted">—</span>}
                  </Td>
                </tr>
              ))}
            </tbody>
          </Table>
        ) : branches.data ? (
          <Empty icon={<Send />} title="没有需要回传的分支">
            开发仓库中的本地分支都已包含在镜像里。新提交在本地分支（或收回的 ovnfs 工作区）中出现后会列在这里。
          </Empty>
        ) : null}
      </Card>

      <Card>
        <CardHeader title="已导出的回传包" actions={<Badge>{overview.data?.returns.length ?? 0}</Badge>} />
        <PackageTable entries={overview.data?.returns ?? []} empty="还没有导出过回传包" />
      </Card>
      <PathLine label="传输目录" path={project.transferDir} />
    </div>
  );
}
