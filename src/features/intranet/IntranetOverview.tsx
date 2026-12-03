import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { Archive, CircleAlert, Database, GitBranch, PackagePlus, RefreshCw, Server } from "lucide-react";
import { commands, type ExportOutcome, type IntranetSide, type Project } from "@/bindings";
import { Badge, Button, Card, CardHeader, Checkbox, Empty, Mono, Notice, PageHeader, Tooltip } from "@/ui";
import { errorText, formatAgo, formatTime, kindLabel, shortSeries } from "@/lib/format";
import { keys } from "@/app/config";
import { useBlocked } from "@/app/nav";
import { run, toast } from "@/app/runtime";
import { PackageTable, PathLine, Stat } from "../shared";

function exportedMessage(r: ExportOutcome) {
  if (r.result === "nothingToSync") return "GitLab 没有新变化，不需要导出";
  return `已导出${kindLabel[r.kind]}包 #${r.seq}：${r.file}`;
}

export function IntranetOverview({ project }: { project: Project & { side: IntranetSide } }) {
  const blocked = useBlocked();
  const q = useQuery({ queryKey: keys.project(project.id, "intranet"), queryFn: () => commands.intranetOverview(project.id) });
  const [fetchFirst, setFetchFirst] = useState(true);
  const [forceFull, setForceFull] = useState(false);
  const mirror = q.data?.mirror;
  const changes = mirror?.changes;
  const changeCount = changes ? changes.added.length + changes.updated.length + changes.deleted.length : 0;

  const doExport = () =>
    run("导出更新包", async () => {
      const r = await commands.exportPackage(project.id, fetchFirst, forceFull);
      toast(r.result === "exported" ? "success" : "info", exportedMessage(r));
      if (r.result === "exported") {
        r.warnings.forEach((w) => toast("warning", w));
        if (r.newSeries && r.seq === 1 && mirror?.lastExport) toast("warning", "已开始新的序号组，外网导入时需要确认");
        setForceFull(false);
      }
    });

  return (
    <div className="space-y-4">
      <PageHeader
        title="概览"
        tag="INTRANET"
        subtitle="从 GitLab 拉取并导出更新包到传输目录"
        actions={
          mirror?.ready ? (
            <>
              <Tooltip content={blocked}>
                <span>
                  <Button disabled={!!blocked} onClick={() => run("从 GitLab 拉取", () => commands.fetchMirror(project.id))}>
                    <RefreshCw />
                    从 GitLab 拉取
                  </Button>
                </span>
              </Tooltip>
              <Tooltip content={blocked}>
                <span>
                  <Button variant="primary" disabled={!!blocked} onClick={doExport}>
                    <PackagePlus />
                    导出更新包
                  </Button>
                </span>
              </Tooltip>
            </>
          ) : null
        }
      />
      {q.error ? <Notice tone="error" icon={<CircleAlert />} title="无法读取镜像状态">{errorText(q.error)}</Notice> : null}

      {mirror && !mirror.ready ? (
        <Card>
          <Empty
            icon={<Database />}
            title="还没有内网镜像"
            action={
              <Button variant="primary" disabled={!!blocked} onClick={() => run("创建内网镜像", () => commands.createMirror(project.id))}>
                从 GitLab 建立镜像
              </Button>
            }
          >
            将从 <Mono>{project.side.gitlabUrl}</Mono> 克隆裸镜像到 <Mono>{project.mirrorDir}</Mono>。目录必须不存在或为空。
          </Empty>
        </Card>
      ) : null}

      {mirror?.ready ? (
        <div className="grid grid-cols-2 gap-4">
          <Card>
            <CardHeader icon={<Server />} title="内网镜像" actions={mirror.lastExport ? <Badge className="font-mono">序号组 {shortSeries(mirror.lastExport.series)}</Badge> : null} />
            <div className="space-y-3 p-4">
              <div className="flex items-baseline gap-3">
                <p className="text-[28px] leading-9 font-semibold">{mirror.lastExport ? `已导出 #${mirror.lastExport.seq}` : "尚未导出"}</p>
                {changes ? changeCount ? <Badge tone="warning">{changeCount} 个引用有变化</Badge> : <Badge tone="success">与上次导出一致</Badge> : null}
              </div>
              <div>
                <Stat label="上次导出" value={mirror.lastExport ? `${formatTime(mirror.lastExport.exportedAt)}（${formatAgo(mirror.lastExport.exportedAt)}）` : "—"} mono />
                <Stat label="上次从 GitLab 拉取" value={mirror.fetchedAt ? `${formatTime(mirror.fetchedAt)}（${formatAgo(mirror.fetchedAt)}）` : "—"} mono />
                <Stat label="分支 / 标签" value={`${mirror.branches} / ${mirror.tags}`} mono />
              </div>
              <PathLine projectId={project.id} label="镜像目录" path={project.mirrorDir} />
            </div>
          </Card>
          <Card>
            <CardHeader icon={<Archive />} title="导出" />
            <div className="space-y-3 p-4">
              {mirror.pendingExport ? <Notice tone="warning" title="上次导出被中断">再次导出时会先完成上次的发布。</Notice> : null}
              {changes && changeCount ? (
                <div className="space-y-1 text-body">
                  <p className="text-fg-secondary">相对上次导出：</p>
                  <ul className="selectable max-h-28 space-y-0.5 overflow-y-auto font-mono text-label">
                    {changes.added.map((r) => <li key={r} className="text-success">+ {r}</li>)}
                    {changes.updated.map((r) => <li key={r} className="text-accent">~ {r}</li>)}
                    {changes.deleted.map((r) => <li key={r} className="text-error line-through">- {r}</li>)}
                  </ul>
                </div>
              ) : null}
              <label className="flex items-center gap-2 text-body">
                <Checkbox checked={fetchFirst} onCheckedChange={(v) => setFetchFirst(v === true)} />
                导出前先从 GitLab 拉取
              </label>
              <label className="flex items-center gap-2 text-body">
                <Checkbox checked={forceFull} onCheckedChange={(v) => setForceFull(v === true)} />
                强制导出全量包
              </label>
              <PathLine projectId={project.id} label="传输目录" path={project.transferDir} />
            </div>
          </Card>
        </div>
      ) : null}

      <Card>
        <CardHeader icon={<GitBranch />} title="已导出的更新包" actions={<Badge>{q.data?.exports.length ?? 0}</Badge>} />
        <PackageTable projectId={project.id} entries={q.data?.exports ?? []} empty="传输目录中还没有本项目的更新包" />
      </Card>
    </div>
  );
}
