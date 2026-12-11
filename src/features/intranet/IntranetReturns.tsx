import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { ArrowDownToLine, CircleAlert, CloudUpload, FastForward, Inbox, Trash2 } from "lucide-react";
import { commands, type ItemView, type PackageEntry, type PushPlan, type ReceiptView } from "@/bindings";
import { Badge, Button, Card, CardHeader, Empty, Mono, Notice, PageHeader, Table, Td, Th, Tooltip, type Tone } from "@/ui";
import { cn } from "@/lib/cn";
import { errorText, formatSize, formatTime } from "@/lib/format";
import { keys } from "@/app/config";
import { useBlocked } from "@/app/nav";
import { run, toast } from "@/app/runtime";
import { BranchName, PathLine, Stat } from "../shared";
import { PushDialog } from "./PushDialog";

const itemState: Record<ItemView["state"], { label: string; tone: Tone }> = {
  pending: { label: "待处理", tone: "warning" },
  fastForwarded: { label: "已快进", tone: "accent" },
  pushed: { label: "已推送", tone: "success" },
  cleaned: { label: "已清理", tone: "neutral" },
};

type Entry = { file: string; seq: number | null; time: number; package: PackageEntry | null; receipt: ReceiptView | null };

/** 传输目录中的回传包与已接收记录合并为一个列表；序号新的在前。 */
function entries(packages: PackageEntry[], receipts: ReceiptView[]): Entry[] {
  const byFile = new Map(receipts.map((r) => [r.file, r]));
  const list: Entry[] = packages.map((p) => ({
    file: p.file,
    seq: p.manifest?.seq ?? null,
    time: p.manifest?.createdAt ?? p.modified,
    package: p,
    receipt: byFile.get(p.file) ?? null,
  }));
  const files = new Set(packages.map((p) => p.file));
  for (const r of receipts) if (!files.has(r.file)) list.push({ file: r.file, seq: r.seq, time: r.receivedAt, package: null, receipt: r });
  return list.sort((a, b) => (b.seq ?? -1) - (a.seq ?? -1) || b.time - a.time);
}

function entryBadge(e: Entry): { label: string; tone: Tone } {
  if (e.package?.problem) return { label: "不可用", tone: "error" };
  if (!e.receipt) return { label: "未接收", tone: "warning" };
  if (e.receipt.items.every((i) => i.state === "pushed" || i.state === "cleaned")) return { label: "已完成", tone: "success" };
  return { label: "已接收", tone: "accent" };
}

/** 回传序号缺口：最新已接收序号与传输目录中序号之间缺失的号。 */
function seqGaps(list: Entry[]) {
  const seqs = new Set(list.map((e) => e.seq).filter((s): s is number => s !== null));
  if (!seqs.size) return [];
  const max = Math.max(...seqs);
  const gaps = [];
  for (let s = 1; s < max; s++) if (!seqs.has(s)) gaps.push(s);
  return gaps;
}

export function IntranetReturns({ projectId, workDir }: { projectId: string; workDir: string }) {
  const blocked = useBlocked();
  const q = useQuery({ queryKey: keys.project(projectId, "returns"), queryFn: () => commands.intranetReturns(projectId) });
  const list = q.data ? entries(q.data.packages, q.data.receipts) : [];
  const [selected, setSelected] = useState<string | null>(null);
  const [plan, setPlan] = useState<PushPlan | null>(null);
  const current = list.find((e) => e.file === selected) ?? list[0];
  const gaps = seqGaps(list);

  const preparePush = async (branch: string) => {
    const p = await run("检查推送", () => commands.preparePush(projectId, branch));
    if (p) setPlan(p);
  };

  return (
    <div className="space-y-4">
      <PageHeader title="回传" tag="INTRANET" subtitle="接收外网回传包，快进本地分支并推送到 GitLab" />
      {q.error ? <Notice tone="error" icon={<CircleAlert />} title="无法读取回传">{errorText(q.error)}</Notice> : null}
      {gaps.length ? (
        <Notice tone="warning" title={`回传序号有缺口：缺少 #${gaps.join("、#")}`}>
          可能有回传包没有拷贝进来。可以继续接收，但请确认没有遗漏。
        </Notice>
      ) : null}

      {list.length === 0 && q.data ? (
        <Card>
          <Empty icon={<Inbox />} title="还没有回传包">
            把外网导出的回传包（<Mono>*-back-*.bundle</Mono> 与清单）拷贝到传输目录后会出现在这里。
          </Empty>
        </Card>
      ) : null}

      {current ? (
        <div className="grid grid-cols-[260px_minmax(0,1fr)] gap-4">
          <Card className="self-start overflow-hidden">
            <CardHeader title="回传包" actions={<Badge>{list.length}</Badge>} />
            <ul role="listbox" aria-label="回传包" className="max-h-[480px] overflow-y-auto py-1">
              {list.map((e) => {
                const badge = entryBadge(e);
                const active = e === current;
                return (
                  <li key={e.file} role="option" aria-selected={active}>
                    <button
                      type="button"
                      onClick={() => setSelected(e.file)}
                      className={cn(
                        "flex w-full flex-col gap-1 border-l-2 px-3 py-2 text-left hover:bg-muted/60",
                        active ? "border-accent bg-accent-subtle" : "border-transparent",
                      )}
                    >
                      <span className="flex items-center gap-2">
                        <span className="font-mono text-emphasis font-semibold">{e.seq === null ? "—" : `#${e.seq}`}</span>
                        <Badge tone={badge.tone} className="ml-auto">{badge.label}</Badge>
                      </span>
                      <span className="truncate font-mono text-caption text-fg-muted">{e.file}</span>
                    </button>
                  </li>
                );
              })}
            </ul>
          </Card>

          <ReturnDetail key={current.file} entry={current} projectId={projectId} blocked={blocked} onPush={preparePush} />
        </div>
      ) : null}

      <PathLine projectId={projectId} label="工作仓库" path={workDir} />
      {plan ? <PushDialog projectId={projectId} plan={plan} onClose={() => setPlan(null)} /> : null}
    </div>
  );
}

function ReturnDetail({
  entry,
  projectId,
  blocked,
  onPush,
}: {
  entry: Entry;
  projectId: string;
  blocked: string | null;
  onPush: (branch: string) => void;
}) {
  const { receipt, package: pkg } = entry;
  const manifest = pkg?.manifest;
  const reviewLeft = receipt?.items.some((i) => i.reviewExists) ?? false;

  const intake = () =>
    run("接收回传", async () => {
      const r = await commands.intakeReturn(projectId, entry.file);
      toast(r.already ? "info" : "success", r.already ? "这个回传包已接收过" : `已接收回传 #${r.receipt.seq}，共 ${r.receipt.items.length} 个分支`);
      r.warnings.forEach((w) => toast("warning", w));
    });

  const cleanup = (key: string) =>
    run("清理接收分支", async () => {
      const removed = await commands.cleanupReturn(projectId, key);
      toast("success", removed.length ? `已删除 ${removed.length} 个接收分支` : "没有需要清理的接收分支");
    });

  return (
    <Card className="min-w-0">
      <CardHeader
        title={<span className="font-mono">{entry.file}</span>}
        actions={
          !receipt && pkg && !pkg.problem ? (
            <Tooltip content={blocked}>
              <span>
                <Button variant="primary" disabled={!!blocked} onClick={intake}>
                  <ArrowDownToLine />
                  接收
                </Button>
              </span>
            </Tooltip>
          ) : null
        }
      />
      <div className="space-y-4 p-4">
        {pkg?.problem ? <Notice tone="error" title="无法使用这个包">{pkg.problem}</Notice> : null}
        <div className="grid grid-cols-3 gap-3">
          <div className="rounded-lg border border-border bg-app px-3 py-2">
            <Stat label="序号" value={entry.seq === null ? "—" : `#${entry.seq}`} mono />
          </div>
          <div className="rounded-lg border border-border bg-app px-3 py-2">
            <Stat label="生成时间" value={formatTime(manifest?.createdAt)} mono />
          </div>
          <div className="rounded-lg border border-border bg-app px-3 py-2">
            <Stat label={receipt ? "接收时间" : "大小"} value={receipt ? formatTime(receipt.receivedAt) : formatSize(pkg?.size ?? 0)} mono />
          </div>
        </div>

        {receipt ? (
          <>
            <div role="region" aria-label="接收分支" tabIndex={0} className="overflow-x-auto">
              <Table className="whitespace-nowrap">
                <thead>
                  <tr>
                    <Th>原分支名</Th>
                    <Th>接收分支</Th>
                    <Th className="w-16 text-right">提交数</Th>
                    <Th className="w-20">状态</Th>
                    <Th className="text-right">操作</Th>
                  </tr>
                </thead>
                <tbody>
                  {receipt.items.map((i) => (
                    <ItemRow key={i.source} item={i} receiptKey={receipt.key} projectId={projectId} blocked={blocked} onPush={onPush} />
                  ))}
                </tbody>
              </Table>
            </div>
            <div className="flex items-center justify-between border-t border-border pt-3">
              <p className="text-label text-fg-muted">清理只删除 review/ 接收分支，保留接收记录与本地分支。</p>
              <Button variant="ghost" disabled={!!blocked || !reviewLeft} onClick={() => cleanup(receipt.key)}>
                <Trash2 />
                清理接收分支
              </Button>
            </div>
          </>
        ) : manifest ? (
          <div role="region" aria-label="回传包中的分支" tabIndex={0} className="overflow-x-auto">
            <Table>
              <thead>
                <tr>
                  <Th>分支</Th>
                  <Th>基于</Th>
                  <Th className="w-28">提交</Th>
                </tr>
              </thead>
              <tbody>
                {manifest.refs.map((r) => (
                  <tr key={r.name} className="group">
                    <Td>
                      <BranchName name={r.name.replace(/^refs\/heads\//, "")} />
                    </Td>
                    <Td className="font-mono text-fg-secondary">{r.base ?? manifest.mainline}</Td>
                    <Td className="font-mono text-accent">{r.oid.slice(0, 8)}</Td>
                  </tr>
                ))}
              </tbody>
            </Table>
          </div>
        ) : null}
      </div>
    </Card>
  );
}

function ItemRow({
  item,
  receiptKey,
  projectId,
  blocked,
  onPush,
}: {
  item: ItemView;
  receiptKey: string;
  projectId: string;
  blocked: string | null;
  onPush: (branch: string) => void;
}) {
  const state = itemState[item.state];
  // 接收分支已清理时从本地分支推送（已快进到同一提交）。
  const pushFrom = item.reviewExists ? item.local : item.fastForwarded ? item.source : null;
  const fastForward = () =>
    run("快进本地分支", async () => {
      const r = await commands.fastForwardReturn(projectId, receiptKey, item.source);
      toast("success", r);
    });

  return (
    <tr className="group hover:bg-muted/50">
      <Td>
        <BranchName name={item.source} />
      </Td>
      <Td className="text-fg-secondary">{item.reviewExists ? <BranchName name={item.local} /> : "—"}</Td>
      <Td className="text-right font-mono" title={item.commits.map((c) => `${c.sha.slice(0, 8)} ${c.subject}`).join("\n")}>
        {item.commits.length}
      </Td>
      <Td>
        <Badge tone={state.tone}>{state.label}</Badge>
      </Td>
      <Td className="text-right">
        <div className="flex justify-end gap-1.5">
          <Button size="sm" aria-label="快进本地分支" disabled={!!blocked || item.fastForwarded || !item.reviewExists} onClick={fastForward}>
            <FastForward />
            快进
          </Button>
          <Button size="sm" variant="primary" disabled={!!blocked || !pushFrom || item.pushed} onClick={() => pushFrom && onPush(pushFrom)}>
            <CloudUpload />
            推送…
          </Button>
        </div>
      </Td>
    </tr>
  );
}
