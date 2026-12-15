import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { Ban, ChevronDown, ChevronRight, CircleAlert, CircleCheck, History, LoaderCircle, ShieldQuestion } from "lucide-react";
import { commands, type ActivityRecord, type CommandRecord, type Outcome } from "@/bindings";
import { keys } from "@/app/config";
import { logs, operation, outputOf, runOps, toast, type LogLine } from "@/app/runtime";
import { Badge, CopyButton, Empty, Notice, PageHeader, Segmented } from "@/ui";
import { cn } from "@/lib/cn";
import { errorText } from "@/lib/format";

const outcomes: Record<Outcome, { label: string; tone: "success" | "error" | "neutral" | "warning"; color: string; icon: typeof CircleCheck }> = {
  ok: { label: "成功", tone: "success", color: "text-success", icon: CircleCheck },
  failed: { label: "失败", tone: "error", color: "text-error", icon: CircleAlert },
  cancelled: { label: "已取消", tone: "neutral", color: "text-fg-muted", icon: Ban },
  unconfirmed: { label: "推送未确认", tone: "warning", color: "text-warning", icon: ShieldQuestion },
};

const lineColor = {
  cmd: "text-accent",
  stdout: "text-log-fg",
  stderr: "text-log-warning",
  error: "text-log-error",
  info: "text-log-muted",
  exit: "text-log-muted",
} as const;

const pad = (n: number) => String(n).padStart(2, "0");
const clock = (ms: number) => {
  const d = new Date(ms);
  return `${pad(d.getHours())}:${pad(d.getMinutes())}:${pad(d.getSeconds())}`;
};
const seconds = (ms: number) => (ms < 1000 ? `${ms} ms` : `${(ms / 1000).toFixed(1)} s`);

function dayLabel(ms: number, now: number): string {
  const day = (t: number) => new Date(t).setHours(0, 0, 0, 0);
  const diff = Math.round((day(now) - day(ms)) / 86_400_000);
  if (diff === 0) return "今天";
  if (diff === 1) return "昨天";
  const d = new Date(ms);
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
}

/** 复制用的纯文本：摘要、命令（含退出码）与本次运行内的输出。 */
export function logText(r: ActivityRecord, lines: LogLine[] | undefined): string {
  const out: string[] = [`${r.label} · ${outcomes[r.outcome].label} · ${seconds(r.durationMs)}`];
  if (r.detail) out.push(r.detail.summary, ...r.detail.facts.map((f) => `${f.label}：${f.value}`));
  if (r.error) out.push(`错误：${r.error}`);
  r.commands.forEach((c, i) => {
    out.push(`$ ${c.text}`, `  退出码 ${c.code ?? "—"}${c.durationMs != null ? ` · ${seconds(c.durationMs)}` : ""}`);
    for (const l of lines?.filter((l) => l.cmd === i && l.kind !== "cmd" && l.kind !== "exit") ?? []) out.push(l.text);
  });
  return out.join("\n");
}

function Output({ lines }: { lines: LogLine[] | undefined }) {
  const shown = lines?.filter((l) => l.kind !== "cmd" && l.kind !== "exit") ?? [];
  if (shown.length === 0) return <p className="px-3 py-1.5 text-log-muted">无输出</p>;
  return (
    <div role="log" aria-live="off" className="selectable max-h-64 overflow-y-auto px-3 py-1.5 font-mono leading-5">
      {shown.map((l) => (
        <div key={l.seq} className={cn("whitespace-pre-wrap break-all", lineColor[l.kind])}>
          {l.text}
        </div>
      ))}
    </div>
  );
}

function Command({ c, index, lines, available }: { c: CommandRecord; index: number; lines: LogLine[] | undefined; available: boolean }) {
  const failed = c.code != null && c.code !== 0;
  const [open, setOpen] = useState(failed);
  const Chevron = open ? ChevronDown : ChevronRight;
  return (
    <li className="overflow-hidden rounded-md border border-border">
      <button
        type="button"
        aria-expanded={open}
        onClick={() => setOpen(!open)}
        className="flex w-full items-center gap-2 bg-muted px-3 py-1.5 text-left hover:bg-card"
      >
        <Chevron className="size-3.5 shrink-0 text-fg-muted" aria-hidden />
        <span className="w-5 shrink-0 text-caption text-fg-muted">{index + 1}</span>
        <span className="min-w-0 flex-1 truncate font-mono text-label">{c.text}</span>
        {c.code == null && c.durationMs == null ? (
          <LoaderCircle className="size-3.5 animate-spin text-accent" aria-label="执行中" />
        ) : (
          <Badge tone={failed ? "error" : c.code === 0 ? "success" : "neutral"}>{c.code == null ? "未完成" : `退出码 ${c.code}`}</Badge>
        )}
        {c.durationMs != null ? <span className="shrink-0 text-caption text-fg-muted">{seconds(c.durationMs)}</span> : null}
      </button>
      {open ? (
        <div className="border-t border-border bg-log-bg text-label text-log-fg">
          {available ? <Output lines={lines} /> : <p className="px-3 py-1.5 text-log-muted">原始输出仅在当次运行中可见，重启后不可用。</p>}
        </div>
      ) : null}
    </li>
  );
}

function Detail({ r, opLines }: { r: ActivityRecord; opLines: LogLine[] | undefined }) {
  const available = opLines !== undefined;
  const out = opLines ? outputOf(opLines, opLines[0]?.op ?? -1) : undefined;
  const o = outcomes[r.outcome];
  return (
    <section aria-label="操作详情" className="space-y-3">
      <header className="flex items-center gap-2">
        <h2 className="flex-1 text-title font-semibold">{r.label}</h2>
        <Badge tone={o.tone}>{o.label}</Badge>
        <CopyButton
          text={logText(r, opLines)}
          label="日志"
          onError={(e) => toast("error", `复制失败：${errorText(e)}`)}
        />
      </header>
      <p className="text-caption text-fg-muted">
        {clock(r.startedAt)} · {seconds(r.durationMs)}
      </p>
      {r.error ? (
        <Notice tone="error" icon={<CircleAlert />} title="操作失败">
          <span className="selectable break-all">{r.error}</span>
        </Notice>
      ) : null}
      {r.detail ? (
        <dl className="selectable grid grid-cols-[auto_1fr] gap-x-4 gap-y-1 text-body">
          {r.detail.facts.map((f, i) => (
            <div key={i} className="contents">
              <dt className="text-fg-muted">{f.label}</dt>
              <dd className="font-mono break-all whitespace-pre-wrap">{f.value}</dd>
            </div>
          ))}
        </dl>
      ) : null}
      {!available && r.commands.length ? <Notice tone="info" title="原始输出仅在当次运行中可见">命令、退出码与耗时已保存。</Notice> : null}
      <ol aria-label="命令" className="space-y-1.5">
        {r.commands.map((c, i) => (
          <Command key={i} c={c} index={i} lines={out?.byCmd.get(i)} available={available} />
        ))}
      </ol>
      {out?.other.length ? <Output lines={out.other} /> : null}
    </section>
  );
}

export function ActivityPage({ projectId }: { projectId: string }) {
  const list = useQuery({ queryKey: keys.project(projectId, "activity"), queryFn: () => commands.listActivity(projectId) });
  const lines = logs.use();
  const runs = runOps.use();
  const op = operation.use();
  const [filter, setFilter] = useState<"all" | "failed">("all");
  const [picked, setPicked] = useState<string | null>(null);

  const all = list.data ?? [];
  const shown = filter === "failed" ? all.filter((r) => r.outcome === "failed" || r.outcome === "unconfirmed") : all;
  const selected = shown.find((r) => r.id === picked) ?? shown[0];
  const now = Date.now();
  const groups = shown.reduce<{ day: string; items: ActivityRecord[] }[]>((acc, r) => {
    const day = dayLabel(r.startedAt, now);
    const last = acc[acc.length - 1];
    if (last?.day === day) last.items.push(r);
    else acc.push({ day, items: [r] });
    return acc;
  }, []);
  const selectedOp = selected ? runs[selected.id] : undefined;

  return (
    <div className="space-y-4">
      <PageHeader
        title="活动"
        subtitle="每个同步操作的命令、结果与耗时"
        actions={
          <Segmented
            label="筛选"
            value={filter}
            onChange={setFilter}
            options={[
              { value: "all", label: "全部" },
              { value: "failed", label: "失败" },
            ]}
          />
        }
      />
      {list.error ? (
        <Notice tone="error" icon={<CircleAlert />} title="无法读取活动记录">
          {errorText(list.error)}
        </Notice>
      ) : null}
      {op.id !== null ? (
        <Notice tone="info" icon={<LoaderCircle className="animate-spin" />} title={`正在${op.label}…`}>
          <Output lines={lines.filter((l) => l.op === op.id)} />
        </Notice>
      ) : null}
      {!list.error && shown.length === 0 ? (
        <Empty icon={<History />} title={filter === "failed" ? "没有失败的操作" : "还没有活动"}>
          同步操作完成后会记录在这里。
        </Empty>
      ) : (
        <div className="grid grid-cols-[320px_1fr] gap-4">
          <nav aria-label="操作列表" className="space-y-3">
            {groups.map((g) => (
              <section key={g.day} aria-label={g.day}>
                <h3 className="mb-1 text-caption font-medium text-fg-muted">{g.day}</h3>
                <ul className="space-y-1">
                  {g.items.map((r) => {
                    const o = outcomes[r.outcome];
                    const Icon = o.icon;
                    return (
                      <li key={r.id}>
                        <button
                          type="button"
                          aria-current={r.id === selected?.id}
                          onClick={() => setPicked(r.id)}
                          className={cn(
                            "flex w-full flex-col gap-0.5 rounded-lg border px-3 py-2 text-left",
                            r.id === selected?.id ? "border-accent bg-accent-subtle" : "border-border bg-card hover:border-border-strong",
                          )}
                        >
                          <span className="flex items-center gap-2">
                            <Icon className={cn("size-4 shrink-0", o.color)} aria-label={o.label} />
                            <span className="min-w-0 flex-1 truncate text-body font-medium">{r.label}</span>
                            <span className="shrink-0 text-caption text-fg-muted">{clock(r.startedAt)}</span>
                          </span>
                          <span className="truncate pl-6 text-caption text-fg-secondary">{r.detail?.summary ?? r.error ?? o.label}</span>
                        </button>
                      </li>
                    );
                  })}
                </ul>
              </section>
            ))}
          </nav>
          {selected ? (
            <Detail key={selected.id} r={selected} opLines={selectedOp === undefined ? undefined : lines.filter((l) => l.op === selectedOp)} />
          ) : null}
        </div>
      )}
    </div>
  );
}
