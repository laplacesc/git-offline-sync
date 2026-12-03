import { useEffect, useRef, useState } from "react";
import { ChevronDown, ChevronUp, LoaderCircle, SquareTerminal, Trash2 } from "lucide-react";
import { commands } from "@/bindings";
import { Button, Mono } from "@/ui";
import { cn } from "@/lib/cn";
import { logs, operation } from "./runtime";
import { useEnvironment } from "./config";

const lineColor = {
  cmd: "text-accent",
  stdout: "text-log-fg",
  stderr: "text-log-warning",
  error: "text-log-error",
  info: "text-log-muted",
} as const;

const clock = (ts: number) => new Date(ts).toLocaleTimeString("zh-CN", { hour12: false });

export function LogPanel() {
  const lines = logs.use();
  const [open, setOpen] = useState(true);
  const box = useRef<HTMLDivElement>(null);
  const stick = useRef(true);

  useEffect(() => {
    const el = box.current;
    if (el && stick.current) el.scrollTop = el.scrollHeight;
  }, [lines, open]);

  return (
    <section aria-label="Git 日志" className="flex shrink-0 flex-col border-t border-border bg-log-bg text-label text-log-fg">
      <header className="flex h-8 items-center gap-2 border-b border-border px-3">
        <SquareTerminal className="size-4 text-log-muted" aria-hidden />
        <span className="flex-1 font-medium">日志</span>
        <button type="button" className="inline-flex items-center gap-1 rounded px-1.5 py-0.5 text-log-muted hover:text-log-fg" onClick={() => logs.set([])}>
          <Trash2 className="size-3.5" aria-hidden />
          清空
        </button>
        <button type="button" aria-expanded={open} aria-label={open ? "收起日志" : "展开日志"} className="rounded p-0.5 text-log-muted hover:text-log-fg" onClick={() => setOpen(!open)}>
          {open ? <ChevronDown className="size-4" /> : <ChevronUp className="size-4" />}
        </button>
      </header>
      {open ? (
        <div
          ref={box}
          role="log"
          aria-live="off"
          onScroll={(e) => {
            const el = e.currentTarget;
            stick.current = el.scrollHeight - el.scrollTop - el.clientHeight < 24;
          }}
          className="selectable h-[140px] overflow-y-auto px-3 py-1.5 font-mono leading-5"
        >
          {lines.length === 0 ? <p className="text-log-muted">Git 命令与输出会显示在这里。</p> : null}
          {lines.map((l) => (
            <div key={l.seq} className="flex gap-3 whitespace-pre-wrap break-all">
              <span className="shrink-0 text-log-muted">{clock(l.ts)}</span>
              <span className={lineColor[l.kind]}>
                {l.kind === "cmd" ? "$ " : ""}
                {l.text}
              </span>
            </div>
          ))}
        </div>
      ) : null}
    </section>
  );
}

export function StatusBar() {
  const op = operation.use();
  const env = useEnvironment();
  const [cancelling, setCancelling] = useState(false);
  useEffect(() => setCancelling(false), [op.id]);
  const git = env.data?.git;
  return (
    <footer className="flex h-7 shrink-0 items-center gap-3 border-t border-border bg-card px-3 text-label text-fg-secondary">
      {op.id !== null ? (
        <>
          <LoaderCircle className="size-3.5 animate-spin text-accent" aria-hidden />
          <span role="status" className="truncate">正在{op.label}…</span>
          <Button
            size="sm"
            variant="ghost"
            className="h-5 px-1.5"
            disabled={cancelling}
            onClick={() => {
              setCancelling(true);
              void commands.cancelOperation(op.id ?? 0);
            }}
          >
            {cancelling ? "正在取消…" : "取消"}
          </Button>
        </>
      ) : (
        <>
          <span className="size-2 rounded-full bg-success" aria-hidden />
          <span role="status">空闲</span>
        </>
      )}
      <span className="flex-1" />
      {git ? (
        <Mono className={cn(!git.available && "text-error")}>{git.available ? `Git ${git.version}` : "未找到 Git"}</Mono>
      ) : null}
      {env.data ? <Mono className="text-fg-muted">v{env.data.version}</Mono> : null}
    </footer>
  );
}
