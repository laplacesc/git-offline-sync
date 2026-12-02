import { useQuery } from "@tanstack/react-query";
import { ArrowRight, CircleAlert, PackageOpen, TriangleAlert } from "lucide-react";
import { commands, type ConfirmReason, type ImportPreview, type RefDiff } from "@/bindings";
import { Badge, Button, Dialog, Mono, Notice } from "@/ui";
import { errorText, formatSize, formatTime, kindLabel, shortSeries, shortSha } from "@/lib/format";
import { run, toast } from "@/app/runtime";
import { kindTone } from "../shared";

export const confirmText: Record<ConfirmReason, { title: string; detail: string }> = {
  fullJump: { title: "跳过中间的增量包", detail: "这是同一序号组中更新的全量包，导入后中间缺失的序号不再需要。" },
  fullRollback: { title: "回退到更早的全量包", detail: "这个全量包的序号不比当前已导入的新，导入会让镜像回退到它的状态。" },
  newSeries: { title: "开始新的序号组", detail: "内网开始了新的序号组（通常是内网状态丢失后重新导出）。导入后只接受新序号组的后续增量包。" },
};

function changeKind(c: RefDiff) {
  if (!c.old) return { label: "新增", tone: "success" as const };
  if (!c.new) return { label: "删除", tone: "error" as const };
  return { label: "更新", tone: "accent" as const };
}

/** 导入前预览：引用变化与确认原因；导入时把确认凭据原样传回核心校验。 */
export function ImportDialog({ projectId, file, onClose }: { projectId: string; file: string; onClose: () => void }) {
  const q = useQuery({
    queryKey: ["importPreview", projectId, file],
    queryFn: () => commands.previewImport(projectId, file),
    staleTime: 0,
    gcTime: 0,
  });

  const importNow = async (preview: ImportPreview) => {
    onClose();
    await run("导入更新包", async () => {
      const r = await commands.importPackage(projectId, file, preview.confirmation ?? null);
      const o = r.outcome;
      toast("success", `已导入${kindLabel[o.kind]}包 #${o.seq}`, `新增 ${o.added}，更新 ${o.updated}，删除 ${o.deleted} 个引用`);
      if (r.devSyncError) toast("error", "开发仓库同步失败，可在概览页重试", r.devSyncError);
    });
  };

  const p = q.data;
  const v = p?.verdict;
  const importable = v?.verdict === "next" || v?.verdict === "needsConfirm";
  const counts = p ? p.changes.reduce((acc, c) => ((acc[changeKind(c).label] += 1), acc), { 新增: 0, 更新: 0, 删除: 0 } as Record<string, number>) : null;

  return (
    <Dialog
      open
      onOpenChange={(o) => !o && onClose()}
      icon={<PackageOpen />}
      title="导入更新包"
      description={file}
      footer={
        <>
          <Button onClick={onClose}>取消</Button>
          <Button variant={v?.verdict === "needsConfirm" ? "danger" : "primary"} disabled={!p || !importable} onClick={() => p && importNow(p)}>
            {v?.verdict === "needsConfirm" ? "确认导入" : "导入"}
          </Button>
        </>
      }
    >
      {q.isPending ? <p className="py-6 text-center text-body text-fg-muted">正在校验包…</p> : null}
      {q.error ? <Notice tone="error" icon={<CircleAlert />} title="无法导入">{errorText(q.error)}</Notice> : null}
      {p && v ? (
        <div className="space-y-4">
          <div className="flex flex-wrap items-center gap-2 text-body">
            <Badge tone={kindTone[p.manifest.kind]}>{kindLabel[p.manifest.kind]}</Badge>
            <Mono className="text-emphasis font-semibold">#{p.manifest.seq}</Mono>
            <Badge className="font-mono">序号组 {shortSeries(p.manifest.series)}</Badge>
            <span className="text-fg-secondary">
              {formatTime(p.manifest.createdAt)} · {formatSize(p.manifest.payload.size)}
            </span>
          </div>

          {v.verdict === "needsConfirm" ? (
            <Notice tone="warning" icon={<TriangleAlert />} title={confirmText[v.reason].title}>
              {confirmText[v.reason].detail}
            </Notice>
          ) : null}
          {v.verdict === "imported" ? <Notice tone="info" title="已导入">这个包已经导入过，无需再次导入。</Notice> : null}
          {v.verdict === "gap" ? (
            <Notice tone="error" title="序号缺口">
              请先导入 #{v.missing.join("、#")}。
            </Notice>
          ) : null}
          {v.verdict === "rejected" ? <Notice tone="error" title="不能导入">{v.reason}</Notice> : null}

          {importable ? (
            <div className="space-y-2">
              <p className="flex items-center gap-3 text-body font-semibold">
                引用变化
                {counts ? (
                  <span className="flex gap-1.5 font-normal">
                    <Badge tone="success">新增 {counts.新增}</Badge>
                    <Badge tone="accent">更新 {counts.更新}</Badge>
                    <Badge tone="error">删除 {counts.删除}</Badge>
                  </span>
                ) : null}
              </p>
              {p.changes.length ? (
                <ul className="selectable max-h-64 divide-y divide-border overflow-y-auto rounded-lg border border-border">
                  {p.changes.map((c) => {
                    const k = changeKind(c);
                    return (
                      <li key={c.name} className="flex h-9 items-center gap-3 px-3 text-body">
                        <Badge tone={k.tone} className="w-10 justify-center">{k.label}</Badge>
                        <Mono className="min-w-0 flex-1 truncate">{c.name.replace(/^refs\/(heads|tags)\//, (_, t: string) => (t === "tags" ? "tag: " : ""))}</Mono>
                        <Mono className="flex items-center gap-1.5 text-label text-fg-secondary">
                          {c.old ? shortSha(c.old) : "—"}
                          <ArrowRight className="size-3.5" aria-hidden />
                          <span className={c.new ? "text-accent" : undefined}>{c.new ? shortSha(c.new) : "—"}</span>
                        </Mono>
                      </li>
                    );
                  })}
                </ul>
              ) : (
                <p className="text-body text-fg-muted">镜像引用不会变化。</p>
              )}
              <p className="text-label text-fg-muted">导入后会自动同步开发仓库的 origin/* 引用，不会改动本地分支与工作区。</p>
            </div>
          ) : null}
        </div>
      ) : null}
    </Dialog>
  );
}
