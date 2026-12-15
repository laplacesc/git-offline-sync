import { CircleAlert, CircleCheck, Info, TriangleAlert, X } from "lucide-react";
import { cn } from "@/lib/cn";
import { page } from "./nav";
import { dismissToast, toasts } from "./runtime";

const icons = { success: CircleCheck, error: CircleAlert, warning: TriangleAlert, info: Info };
const colors = { success: "text-success", error: "text-error", warning: "text-warning", info: "text-info" };

export function Toasts() {
  const list = toasts.use();
  return (
    <ol aria-label="通知" className="pointer-events-none fixed right-4 bottom-12 z-[60] flex w-96 flex-col gap-2">
      {list.map((t) => {
        const Icon = icons[t.tone];
        return (
          <li
            key={t.id}
            role={t.tone === "error" ? "alert" : "status"}
            className="pointer-events-auto flex gap-2.5 rounded-lg border border-border bg-card p-3 shadow-xl"
          >
            <Icon className={cn("mt-0.5 size-4 shrink-0", colors[t.tone])} aria-hidden />
            <div className="selectable min-w-0 flex-1">
              <p className="text-body font-medium break-words">{t.title}</p>
              {t.detail ? <pre className="mt-1 max-h-32 overflow-auto font-mono text-caption whitespace-pre-wrap text-fg-secondary">{t.detail}</pre> : null}
              {t.logs ? (
                <button
                  type="button"
                  className="mt-1 text-caption text-accent hover:underline"
                  onClick={() => {
                    page.set("activity");
                    dismissToast(t.id);
                  }}
                >
                  查看日志
                </button>
              ) : null}
            </div>
            <button type="button" aria-label="关闭通知" className="self-start rounded p-0.5 text-fg-muted hover:text-fg" onClick={() => dismissToast(t.id)}>
              <X className="size-3.5" />
            </button>
          </li>
        );
      })}
    </ol>
  );
}
