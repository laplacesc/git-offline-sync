import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { CircleAlert, Database, FolderGit2, ListOrdered, PackageOpen, RefreshCw } from "lucide-react";
import { commands, type ExtranetSide, type Project, type QueueItem, type Verdict } from "@/bindings";
import { Badge, Button, Card, CardHeader, Empty, Mono, Notice, PageHeader, Table, Td, Th, Tooltip, type Tone } from "@/ui";
import { errorText, formatAgo, formatSize, formatTime, kindLabel, shortSeries } from "@/lib/format";
import { keys } from "@/app/config";
import { useBlocked } from "@/app/nav";
import { run, toast } from "@/app/runtime";
import { kindTone, openTerminal, PathLine, revealPath, Stat } from "../shared";
import { confirmText, ImportDialog } from "./ImportDialog";

const verdictBadge: Record<Verdict["verdict"], { label: string; tone: Tone }> = {
  next: { label: "下一个", tone: "solid" },
  needsConfirm: { label: "需确认", tone: "warning" },
  gap: { label: "缺口", tone: "error" },
  imported: { label: "已导入", tone: "success" },
  rejected: { label: "不可用", tone: "neutral" },
};

function verdictNote(v: Verdict | null | undefined, problem: string | null | undefined) {
  if (problem) return problem;
  if (!v) return "";
  switch (v.verdict) {
    case "next":
      return "可直接导入";
    case "needsConfirm":
      return confirmText[v.reason].title;
    case "gap":
      return `缺少 #${v.missing.join("、#")}`;
    case "imported":
      return "";
    case "rejected":
      return v.reason;
  }
}

export function ExtranetOverview({ project }: { project: Project & { side: ExtranetSide } }) {
  const blocked = useBlocked();
  const q = useQuery({ queryKey: keys.project(project.id, "extranet"), queryFn: () => commands.extranetOverview(project.id) });
  const [importing, setImporting] = useState<string | null>(null);
  const mirror = q.data?.mirror;
  const dev = q.data?.dev;
  const queue = q.data?.queue ?? [];
  const next = queue.find((i) => i.verdict?.verdict === "next");
  const pending = queue.filter((i) => i.verdict && i.verdict.verdict !== "imported");

  const syncDev = () =>
    run("同步开发仓库", async () => {
      await commands.syncDevRepo(project.id);
      toast("success", "开发仓库已同步");
    });

  return (
    <div className="space-y-4">
      <PageHeader
        title="概览"
        tag="EXTRANET"
        subtitle="导入内网更新包，并同步到开发仓库"
        actions={
          <Tooltip content={blocked ?? (next ? null : "没有可直接导入的包")}>
            <span>
              <Button variant="primary" disabled={!!blocked || !next} onClick={() => next && setImporting(next.package.file)}>
                <PackageOpen />
                {next?.package.manifest ? `导入下一包 #${next.package.manifest.seq}` : "导入下一包"}
              </Button>
            </span>
          </Tooltip>
        }
      />
      {q.error ? <Notice tone="error" icon={<CircleAlert />} title="无法读取状态">{errorText(q.error)}</Notice> : null}

      <Card>
        <CardHeader icon={<ListOrdered />} title="导入队列" actions={<Badge>{pending.length} 个待处理</Badge>} />
        {queue.length ? (
          <QueueTable projectId={project.id} items={queue} blocked={blocked} onImport={setImporting} />
        ) : (
          <p className="px-4 py-6 text-center text-body text-fg-muted">
            传输目录中没有本项目的更新包。把内网导出的 <Mono>.bundle</Mono> 与清单拷贝到传输目录即可。
          </p>
        )}
      </Card>

      <div className="grid grid-cols-2 gap-4">
        <Card>
          <CardHeader icon={<Database />} title="外网镜像" actions={mirror?.series ? <Badge className="font-mono">序号组 {shortSeries(mirror.series)}</Badge> : null} />
          <div className="space-y-3 p-4">
            {mirror?.ready ? (
              <>
                <p className="text-[28px] leading-9 font-semibold">已导入 #{mirror.seq}</p>
                <div>
                  <Stat label="最近导入" value={mirror.importedAt ? `${formatTime(mirror.importedAt)}（${formatAgo(mirror.importedAt)}）` : "—"} mono />
                  <Stat label="最近的包" value={mirror.kind ? `${kindLabel[mirror.kind]} · ${mirror.payload ?? ""}` : "—"} />
                  <Stat label="分支 / 标签" value={`${mirror.branches} / ${mirror.tags}`} mono />
                  <Stat label="已导出回传" value={mirror.backSeq ? `#${mirror.backSeq}` : "—"} mono />
                </div>
              </>
            ) : (
              <Empty icon={<Database />} title="镜像尚未建立">导入第一个全量包时自动建立。</Empty>
            )}
            <PathLine projectId={project.id} label="镜像目录" path={project.mirrorDir} />
          </div>
        </Card>

        <Card>
          <CardHeader
            icon={<FolderGit2 />}
            title="开发仓库"
            actions={
              dev?.ready ? (
                dev.problem ? <Badge tone="error">异常</Badge> : dev.behindMirror ? <Badge tone="warning">落后于镜像</Badge> : <Badge tone="success">已同步</Badge>
              ) : null
            }
          />
          <div className="space-y-3 p-4">
            {dev?.problem ? <Notice tone="error" title="开发仓库不可用">{dev.problem}</Notice> : null}
            {dev?.ready ? (
              <div>
                <Stat label="当前分支" value={dev.currentBranch ?? "（分离 HEAD）"} mono />
                <Stat label="未提交修改" value={dev.dirty.length ? `${dev.dirty.length} 个文件` : "无"} />
              </div>
            ) : !dev?.problem ? (
              <p className="text-body text-fg-secondary">{mirror?.ready ? "开发仓库还不存在，同步时会从镜像克隆。" : "导入第一个包后自动从镜像克隆。"}</p>
            ) : null}
            <PathLine projectId={project.id} label="仓库路径" path={project.side.devRepo} />
            <div className="flex gap-2">
              <Tooltip content={blocked ?? (mirror?.ready ? null : "镜像尚未建立")}>
                <span>
                  <Button disabled={!!blocked || !mirror?.ready} onClick={syncDev}>
                    <RefreshCw />
                    同步开发仓库
                  </Button>
                </span>
              </Tooltip>
              {dev?.ready ? (
                <Button variant="ghost" onClick={() => openTerminal(project.id, project.side.devRepo)}>
                  在终端打开
                </Button>
              ) : null}
            </div>
          </div>
        </Card>
      </div>

      {importing ? <ImportDialog projectId={project.id} file={importing} onClose={() => setImporting(null)} /> : null}
    </div>
  );
}

function QueueTable({ projectId, items, blocked, onImport }: { projectId: string; items: QueueItem[]; blocked: string | null; onImport: (file: string) => void }) {
  return (
    <Table>
      <thead>
        <tr>
          <Th className="w-20">状态</Th>
          <Th>文件名</Th>
          <Th className="w-16">序号</Th>
          <Th className="w-16">类型</Th>
          <Th className="w-20 text-right">大小</Th>
          <Th>说明</Th>
          <Th className="w-28 text-right">操作</Th>
        </tr>
      </thead>
      <tbody>
        {items.map(({ package: pkg, verdict }) => {
          const badge = verdict ? verdictBadge[verdict.verdict] : verdictBadge.rejected;
          const m = pkg.manifest;
          const canImport = verdict?.verdict === "next" || verdict?.verdict === "needsConfirm";
          return (
            <tr key={pkg.file} className={verdict?.verdict === "imported" ? "text-fg-muted" : "hover:bg-muted/50"}>
              <Td>
                <Badge tone={badge.tone}>{badge.label}</Badge>
              </Td>
              <Td>
                <button type="button" className="max-w-full truncate font-mono hover:text-accent hover:underline" onClick={() => revealPath(projectId, pkg.path, true)}>
                  {pkg.file}
                </button>
              </Td>
              <Td className="font-mono">{m ? `#${m.seq}` : "—"}</Td>
              <Td>{m ? <Badge tone={kindTone[m.kind]}>{kindLabel[m.kind]}</Badge> : null}</Td>
              <Td className="whitespace-nowrap text-right font-mono">{formatSize(pkg.size)}</Td>
              <Td className="text-fg-secondary">{verdictNote(verdict, pkg.problem)}</Td>
              <Td className="text-right">
                {canImport ? (
                  <Button size="sm" variant={verdict?.verdict === "next" ? "primary" : "secondary"} disabled={!!blocked} onClick={() => onImport(pkg.file)}>
                    {verdict?.verdict === "next" ? "导入" : "查看并确认"}
                  </Button>
                ) : null}
              </Td>
            </tr>
          );
        })}
      </tbody>
    </Table>
  );
}
