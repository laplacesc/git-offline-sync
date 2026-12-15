import { useEffect, useState } from "react";
import { LoaderCircle } from "lucide-react";
import { commands } from "@/bindings";
import { Button, Mono } from "@/ui";
import { cn } from "@/lib/cn";
import { logs, operation } from "./runtime";
import { page } from "./nav";
import { useEnvironment } from "./config";

export function StatusBar() {
  const op = operation.use();
  const lines = logs.use();
  const env = useEnvironment();
  const [cancelling, setCancelling] = useState(false);
  useEffect(() => setCancelling(false), [op.id]);
  const git = env.data?.git;
  const command = op.id === null ? undefined : lines.filter((l) => l.op === op.id && l.kind === "cmd").at(-1)?.text;
  return (
    <footer className="flex h-7 shrink-0 items-center gap-3 border-t border-border bg-card px-3 text-label text-fg-secondary">
      {op.id !== null ? (
        <>
          <LoaderCircle className="size-3.5 shrink-0 animate-spin text-accent" aria-hidden />
          <span role="status" className="shrink-0">正在{op.label}…</span>
          {command ? <Mono className="min-w-0 truncate text-fg-muted">{command}</Mono> : null}
          <Button size="sm" variant="ghost" className="h-5 px-1.5" onClick={() => page.set("activity")}>
            查看
          </Button>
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
