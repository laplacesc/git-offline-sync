import { useId, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { Layers } from "lucide-react";
import { commands, type Backend } from "@/bindings";
import { Button, Dialog, Field, Input, Notice, Segmented, Select } from "@/ui";
import { cn } from "@/lib/cn";
import { errorText, isAppError } from "@/lib/format";
import { queryClient, toast } from "@/app/runtime";

const NAME = /^[a-z0-9_][a-z0-9._-]*$/;

function BackendCard({ value, current, onSelect, title, detail, disabled }: { value: Backend; current: Backend; onSelect: (b: Backend) => void; title: string; detail: string; disabled?: boolean }) {
  const active = value === current;
  return (
    <button
      type="button"
      role="radio"
      aria-checked={active}
      disabled={disabled}
      onClick={() => onSelect(value)}
      className={cn(
        "flex flex-1 flex-col gap-1 rounded-lg border p-3 text-left disabled:opacity-50",
        active ? "border-accent bg-accent-subtle" : "border-border hover:bg-muted/60",
      )}
    >
      <span className="text-body font-semibold">{title}</span>
      <span className="text-label text-fg-secondary">{detail}</span>
    </button>
  );
}

export function NewWorkspaceDialog({ projectId, ovnfs, onClose }: { projectId: string; ovnfs: boolean; onClose: () => void }) {
  const id = useId();
  const options = useQuery({ queryKey: ["branchOptions", projectId], queryFn: () => commands.branchOptions(projectId), staleTime: 0 });
  const [name, setName] = useState("");
  const [backend, setBackend] = useState<Backend>(ovnfs ? "ovnfs" : "worktree");
  const [mode, setMode] = useState<"new" | "existing">("new");
  const [branch, setBranch] = useState("");
  const [base, setBase] = useState("");
  const [existing, setExisting] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const remote = options.data?.remote ?? [];
  const local = options.data?.local ?? [];
  const baseValue = base || remote[0] || "";
  const existingValue = existing || local[0] || "";
  const nameError = name && !NAME.test(name) ? "只能使用小写字母、数字、“.”、“_”、“-”，且不能以“.”或“-”开头" : null;
  const ready = !!name && !nameError && (mode === "new" ? !!branch.trim() && !!baseValue : !!existingValue);

  const submit = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!ready) return;
    setBusy(true);
    setError(null);
    try {
      const w = await commands.createWorkspace(projectId, {
        name,
        backend,
        branch: mode === "new" ? { mode: "new", branch: branch.trim(), base: baseValue } : { mode: "existing", branch: existingValue },
      });
      void queryClient.invalidateQueries();
      toast("success", `已新建工作区 ${w.name}`, w.path);
      onClose();
    } catch (err) {
      setError(isAppError(err) ? err.message : errorText(err));
    } finally {
      setBusy(false);
    }
  };

  return (
    <Dialog
      open
      width={520}
      onOpenChange={(o) => !o && onClose()}
      icon={<Layers />}
      title="新建工作区"
      description="工作区是开发仓库上的独立检出目录，一个分支同时只能在一个工作区中使用"
      footer={
        <>
          <Button onClick={onClose}>取消</Button>
          <Button variant="primary" type="submit" form={`${id}-form`} loading={busy} disabled={!ready}>
            创建
          </Button>
        </>
      }
    >
      <form id={`${id}-form`} onSubmit={submit} className="space-y-4">
        {options.error ? <Notice tone="error" title="无法读取分支">{errorText(options.error)}</Notice> : null}
        {options.data && !remote.length ? <Notice tone="warning" title="开发仓库还没有镜像分支">请先在概览页导入更新包并同步开发仓库。</Notice> : null}
        <Field label="名称" htmlFor={`${id}-name`} error={nameError ?? undefined}>
          <Input id={`${id}-name`} value={name} autoFocus placeholder="feature-login" onChange={(e) => setName(e.target.value)} />
        </Field>
        <div role="radiogroup" aria-label="类型" className="flex gap-2">
          <BackendCard value="worktree" current={backend} onSelect={setBackend} title="git worktree" detail="Git 自带，目录在工作区根目录下" />
          <BackendCard value="ovnfs" current={backend} onSelect={setBackend} title="ovnfs" detail={ovnfs ? "写时复制，秒级创建；提交需收回" : "未检测到 ovnfs"} disabled={!ovnfs} />
        </div>
        <Segmented
          label="分支"
          value={mode}
          onChange={setMode}
          options={[
            { value: "new", label: "新分支" },
            { value: "existing", label: "已有分支" },
          ]}
        />
        {mode === "new" ? (
          <>
            <Field label="分支名" htmlFor={`${id}-branch`}>
              <Input id={`${id}-branch`} value={branch} placeholder="feature/login" onChange={(e) => setBranch(e.target.value)} className="font-mono" />
            </Field>
            <Field label="基于" htmlFor={`${id}-base`} hint="从镜像分支 origin/<基准> 新建；回传时以它为基准">
              <Select id={`${id}-base`} label="基准分支" value={baseValue} onChange={setBase} options={remote.map((b) => ({ value: b, label: `origin/${b}` }))} />
            </Field>
          </>
        ) : (
          <Field label="本地分支" htmlFor={`${id}-existing`}>
            {local.length ? (
              <Select id={`${id}-existing`} label="本地分支" value={existingValue} onChange={setExisting} options={local.map((b) => ({ value: b, label: b }))} />
            ) : (
              <p className="text-body text-fg-muted">开发仓库中还没有本地分支</p>
            )}
          </Field>
        )}
        {error ? <Notice tone="error" title="无法创建">{error}</Notice> : null}
      </form>
    </Dialog>
  );
}
