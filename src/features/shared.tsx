import { FolderOpen } from "lucide-react";
import { commands, type PackageEntry } from "@/bindings";
import { Badge, Button, CopyButton, Mono, Td, Th, Table, Tooltip, type Tone } from "@/ui";
import { errorText, formatSize, formatTime, kindLabel, shortSeries } from "@/lib/format";
import { toast } from "@/app/runtime";

export const kindTone = { full: "warning", incr: "accent", back: "info" } as const satisfies Record<string, Tone>;

/** 在文件管理器中打开项目内的目录（或选中文件）；路径范围由后端校验。 */
export function revealPath(projectId: string, path: string, file = false) {
  void commands.openPath(projectId, path, file).catch((e) => toast("error", `无法打开 ${path}`, errorText(e)));
}

/** 在设置中选择的终端里打开项目内的目录。 */
export function openTerminal(projectId: string, path: string) {
  void commands.openTerminal(projectId, path).catch((e) => toast("error", "无法打开终端", errorText(e)));
}

/** 可选中、可复制的分支名。 */
export function BranchName({ name }: { name: string }) {
  return (
    <span className="inline-flex max-w-full items-center gap-1">
      <Mono className="truncate" title={name}>
        {name}
      </Mono>
      <CopyButton
        text={name}
        label={`分支名 ${name}`}
        onCopied={() => toast("success", "已复制分支名", name)}
        onError={(e) => toast("error", "无法复制", errorText(e))}
      />
    </span>
  );
}

export function PathLine({ projectId, label, path }: { projectId: string; label: string; path: string }) {
  return (
    <div className="space-y-1">
      <p className="text-label text-fg-secondary">{label}</p>
      <div className="flex h-8 items-center gap-2 rounded-lg border border-border bg-app px-2.5">
        <Mono className="min-w-0 flex-1 truncate text-body" title={path}>
          {path}
        </Mono>
        <Tooltip content="在文件管理器中打开">
          <Button size="icon" variant="ghost" aria-label={`打开 ${label}`} onClick={() => revealPath(projectId, path)}>
            <FolderOpen />
          </Button>
        </Tooltip>
      </div>
    </div>
  );
}

export function Stat({ label, value, mono }: { label: string; value: React.ReactNode; mono?: boolean }) {
  return (
    <div className="flex items-baseline justify-between gap-4 py-1">
      <span className="text-body text-fg-secondary">{label}</span>
      <span className={mono ? "selectable font-mono text-body" : "text-body"}>{value}</span>
    </div>
  );
}

/** 传输目录中的包（导出记录）。 */
export function PackageTable({ projectId, entries, empty }: { projectId: string; entries: PackageEntry[]; empty: string }) {
  if (!entries.length) return <p className="px-4 py-6 text-center text-body text-fg-muted">{empty}</p>;
  return (
    <Table>
      <thead>
        <tr>
          <Th>文件名</Th>
          <Th className="w-20">序号</Th>
          <Th className="w-20">类型</Th>
          <Th className="w-28">序号组</Th>
          <Th className="w-24 text-right">大小</Th>
          <Th className="w-40">生成时间</Th>
        </tr>
      </thead>
      <tbody>
        {entries.map((e) => (
          <tr key={e.file} className="hover:bg-muted/50">
            <Td>
              <button type="button" className="font-mono hover:text-accent hover:underline" onClick={() => revealPath(projectId, e.path, true)}>
                {e.file}
              </button>
              {e.problem ? <p className="text-caption text-error">{e.problem}</p> : null}
            </Td>
            <Td className="font-mono">{e.manifest ? `#${e.manifest.seq}` : "—"}</Td>
            <Td>{e.manifest ? <Badge tone={kindTone[e.manifest.kind]}>{kindLabel[e.manifest.kind]}</Badge> : <Badge>未知</Badge>}</Td>
            <Td className="font-mono text-fg-secondary">{shortSeries(e.manifest?.series)}</Td>
            <Td className="text-right font-mono">{formatSize(e.size)}</Td>
            <Td className="font-mono text-fg-secondary">{formatTime(e.manifest?.createdAt ?? e.modified)}</Td>
          </tr>
        ))}
      </tbody>
    </Table>
  );
}
