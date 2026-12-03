import { useEffect, useId, useState } from "react";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { openUrl } from "@tauri-apps/plugin-opener";
import { CircleCheck, CircleAlert, Download, MonitorCog, RefreshCw, RotateCcw, SlidersHorizontal, Trash2, Wrench } from "lucide-react";
import { useQuery } from "@tanstack/react-query";
import { commands, type AppConfig, type Terminal, type Theme } from "@/bindings";
import { Badge, Button, Card, CardHeader, Field, Input, Mono, Notice, PageHeader, Segmented, Select } from "@/ui";
import { errorText } from "@/lib/format";
import { useEnvironment, saveConfig } from "@/app/config";
import { creatingProject, page } from "@/app/nav";
import { operation, toast } from "@/app/runtime";
import { checkForUpdates, downloadUpdate, installAndRestart, RELEASES_URL, updateState } from "@/features/update/updater";
import { fromDraft, newProject, toDraft, type ProjectDraft } from "./draft";

function PathInput({ id, value, onChange, placeholder, directory = true }: { id: string; value: string; onChange: (v: string) => void; placeholder?: string; directory?: boolean }) {
  return (
    <div className="flex gap-2">
      <Input id={id} className="font-mono" value={value} placeholder={placeholder} spellCheck={false} onChange={(e) => onChange(e.target.value)} />
      <Button
        onClick={async () => {
          const picked = await openDialog({ directory, defaultPath: value || undefined });
          if (typeof picked === "string") onChange(picked);
        }}
      >
        选择…
      </Button>
    </div>
  );
}

function ProjectForm({ config, initial, creating }: { config: AppConfig; initial: ProjectDraft; creating: boolean }) {
  const id = useId();
  const [draft, setDraft] = useState(initial);
  const [error, setError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const busy = operation.use().id !== null;
  const set = <K extends keyof ProjectDraft>(k: K, v: ProjectDraft[K]) => setDraft({ ...draft, [k]: v });

  const save = async () => {
    setSaving(true);
    setError(null);
    const project = fromDraft(draft);
    const projects = creating ? [...config.projects, project] : config.projects.map((p) => (p.id === project.id ? project : p));
    try {
      await saveConfig({ ...config, projects, activeProject: project.id });
      toast("success", creating ? `已创建项目「${project.name}」` : "设置已保存");
      if (creating) {
        creatingProject.set(null);
        page.set("overview");
      }
    } catch (e) {
      setError(errorText(e));
    } finally {
      setSaving(false);
    }
  };

  const remove = async () => {
    if (!window.confirm(`从应用中移除项目「${draft.name}」？不会删除任何目录或仓库。`)) return;
    const projects = config.projects.filter((p) => p.id !== draft.id);
    try {
      await saveConfig({ ...config, projects, activeProject: projects[0]?.id ?? null });
    } catch (e) {
      setError(errorText(e));
    }
  };

  return (
    <Card>
      <CardHeader
        icon={<SlidersHorizontal />}
        title={creating ? "新建项目" : "项目配置"}
        actions={
          <div className="flex gap-2">
            {creating ? (
              <Button size="sm" variant="ghost" onClick={() => {
                creatingProject.set(null);
                if (!config.projects.length) page.set("overview");
              }}>
                取消
              </Button>
            ) : null}
            {!creating ? (
              <Button size="sm" variant="ghost" disabled={busy} onClick={remove}>
                <Trash2 />
                移除项目
              </Button>
            ) : null}
            <Button size="sm" variant="primary" loading={saving} disabled={busy} onClick={save}>
              {creating ? "创建项目" : "保存更改"}
            </Button>
          </div>
        }
      />
      <form
        className="space-y-3 p-4"
        onSubmit={(e) => {
          e.preventDefault();
          void save();
        }}
      >
        {error ? <Notice tone="error" icon={<CircleAlert />} title={error} /> : null}
        <Field label="项目名称" htmlFor={`${id}-name`}>
          <Input id={`${id}-name`} value={draft.name} onChange={(e) => set("name", e.target.value)} placeholder="例如 平台核心" />
        </Field>
        <Field label="环境角色" hint={draft.role === "intranet" ? "内网：从 GitLab 导出更新包，接收回传并推送" : "外网：导入更新包、在工作区开发、导出回传包"}>
          <Segmented
            label="环境角色"
            value={draft.role}
            onChange={(role) => set("role", role)}
            disabled={!creating}
            options={[
              { value: "intranet", label: "内网" },
              { value: "extranet", label: "外网" },
            ]}
          />
        </Field>
        <div className="grid grid-cols-2 gap-3">
          <Field label="包名前缀" htmlFor={`${id}-pkg`} hint="内外网必须一致">
            <Input id={`${id}-pkg`} className="font-mono" value={draft.packageName} onChange={(e) => set("packageName", e.target.value)} placeholder="proj" />
          </Field>
          <Field label="主线分支" htmlFor={`${id}-main`}>
            <Input id={`${id}-main`} className="font-mono" value={draft.mainline} onChange={(e) => set("mainline", e.target.value)} />
          </Field>
        </div>
        <Field label="传输目录" htmlFor={`${id}-transfer`} hint="U 盘或共享目录，更新包与回传包放在这里">
          <PathInput id={`${id}-transfer`} value={draft.transferDir} onChange={(v) => set("transferDir", v)} />
        </Field>
        <Field label="镜像目录" htmlFor={`${id}-mirror`} hint={draft.role === "intranet" ? "GitLab 的裸镜像，由应用创建" : "外网镜像，首次导入全量包时创建"}>
          <PathInput id={`${id}-mirror`} value={draft.mirrorDir} onChange={(v) => set("mirrorDir", v)} />
        </Field>
        {draft.role === "intranet" ? (
          <>
            <Field label="GitLab 地址" htmlFor={`${id}-gitlab`}>
              <Input id={`${id}-gitlab`} className="font-mono" value={draft.intranet.gitlabUrl} onChange={(e) => set("intranet", { ...draft.intranet, gitlabUrl: e.target.value })} placeholder="https://gitlab.example.com/group/project.git" />
            </Field>
            <Field label="工作仓库" htmlFor={`${id}-work`} hint="接收回传并推送的普通克隆；不存在时自动克隆">
              <PathInput id={`${id}-work`} value={draft.intranet.workDir} onChange={(v) => set("intranet", { ...draft.intranet, workDir: v })} />
            </Field>
          </>
        ) : (
          <>
            <Field label="开发仓库" htmlFor={`${id}-dev`} hint="从外网镜像克隆的仓库；不存在时自动克隆">
              <PathInput id={`${id}-dev`} value={draft.extranet.devRepo} onChange={(v) => set("extranet", { ...draft.extranet, devRepo: v })} />
            </Field>
            <Field label="提交身份">
              <div className="grid grid-cols-2 gap-2">
                <Input aria-label="提交者姓名" value={draft.extranet.userName} onChange={(e) => set("extranet", { ...draft.extranet, userName: e.target.value })} placeholder="姓名" />
                <Input aria-label="提交者邮箱" type="email" value={draft.extranet.userEmail} onChange={(e) => set("extranet", { ...draft.extranet, userEmail: e.target.value })} placeholder="邮箱" />
              </div>
            </Field>
            <Field label="工作区根目录" htmlFor={`${id}-ws`} hint="worktree 工作区创建在这里">
              <PathInput id={`${id}-ws`} value={draft.extranet.workspaceRoot} onChange={(v) => set("extranet", { ...draft.extranet, workspaceRoot: v })} />
            </Field>
          </>
        )}
        <button type="submit" hidden />
      </form>
    </Card>
  );
}

function EnvironmentCard({ config }: { config: AppConfig }) {
  const env = useEnvironment();
  const [gitPath, setGitPath] = useState(config.gitPath ?? "");
  const [ovnfsPath, setOvnfsPath] = useState(config.ovnfsPath ?? "");
  const id = useId();
  useEffect(() => {
    setGitPath(config.gitPath ?? "");
    setOvnfsPath(config.ovnfsPath ?? "");
  }, [config.gitPath, config.ovnfsPath]);

  const save = async () => {
    try {
      await saveConfig({ ...config, gitPath: gitPath.trim() || null, ovnfsPath: ovnfsPath.trim() || null });
      toast("success", "已保存工具路径");
    } catch (e) {
      toast("error", errorText(e));
    }
  };

  const status = (ok: boolean | undefined, text: string) => (
    <span className={ok ? "inline-flex items-center gap-1 text-success" : "inline-flex items-center gap-1 text-error"}>
      {ok ? <CircleCheck className="size-3.5" /> : <CircleAlert className="size-3.5" />}
      {text}
    </span>
  );

  return (
    <Card>
      <CardHeader
        icon={<Wrench />}
        title="运行环境"
        actions={
          <Button size="sm" variant="ghost" onClick={() => void env.refetch()} loading={env.isFetching}>
            <RefreshCw />
            重新检测
          </Button>
        }
      />
      <div className="space-y-3 p-4">
        <Field label="Git" htmlFor={`${id}-git`} hint={env.data ? status(env.data.git.available, env.data.git.available ? `Git ${env.data.git.version}` : (env.data.git.problem ?? "未找到 Git")) : null}>
          <Input id={`${id}-git`} className="font-mono" value={gitPath} onChange={(e) => setGitPath(e.target.value)} placeholder="留空则使用系统 PATH 中的 git" />
        </Field>
        <Field
          label="ovnfs"
          htmlFor={`${id}-ovnfs`}
          hint={env.data ? status(env.data.ovnfs.available, env.data.ovnfs.available ? `ovnfs ${env.data.ovnfs.version}（${env.data.ovnfs.path}）` : `${env.data.ovnfs.problem ?? "未检测到 ovnfs"}，工作区只能使用 worktree`) : null}
        >
          <Input id={`${id}-ovnfs`} className="font-mono" value={ovnfsPath} onChange={(e) => setOvnfsPath(e.target.value)} placeholder="留空则自动查找（仅外网需要）" />
        </Field>
        <div className="flex justify-end">
          <Button size="sm" onClick={save}>
            保存工具路径
          </Button>
        </div>
        <TerminalSetting config={config} />
        {env.data ? (
          <p className="text-label text-fg-muted">
            配置文件：<Mono>{env.data.configPath}</Mono>
          </p>
        ) : null}
      </div>
    </Card>
  );
}

/** “在终端中打开”使用的终端：系统默认、本机预设或自定义程序。 */
function TerminalSetting({ config }: { config: AppConfig }) {
  const id = useId();
  const options = useQuery({ queryKey: ["terminalOptions"], queryFn: () => commands.terminalOptions() });
  const saved = config.terminal ?? { kind: "system" };
  const [choice, setChoice] = useState(saved.kind === "preset" ? `preset:${saved.id}` : saved.kind);
  const [path, setPath] = useState(saved.kind === "custom" ? saved.path : "");
  const [args, setArgs] = useState(saved.kind === "custom" ? saved.args.join(" ") : "");
  const [error, setError] = useState<string | null>(null);

  const save = async () => {
    setError(null);
    const terminal: Terminal =
      choice === "custom"
        ? { kind: "custom", path: path.trim(), args: args.split(/\s+/).filter(Boolean) }
        : choice.startsWith("preset:")
          ? { kind: "preset", id: choice.slice("preset:".length) }
          : { kind: "system" };
    try {
      await saveConfig({ ...config, terminal });
      toast("success", "已保存终端设置");
    } catch (e) {
      setError(errorText(e));
    }
  };

  const system = options.data ? `系统默认（${options.data.system}）` : "系统默认";
  return (
    <div className="space-y-3 border-t border-border pt-3">
      <Field label="终端" htmlFor={`${id}-terminal`} hint="“在终端中打开”使用的程序" error={error}>
        <Select
          id={`${id}-terminal`}
          label="终端"
          value={choice}
          onChange={setChoice}
          options={[
            { value: "system", label: system },
            ...(options.data?.presets ?? []).map((p) => ({ value: `preset:${p.id}`, label: p.available ? p.name : `${p.name}（未安装）`, disabled: !p.available })),
            { value: "custom", label: "自定义程序…" },
          ]}
        />
      </Field>
      {choice === "custom" ? (
        <>
          <Field label="程序路径" htmlFor={`${id}-terminal-path`}>
            <PathInput id={`${id}-terminal-path`} value={path} onChange={setPath} directory={false} placeholder="终端程序的绝对路径" />
          </Field>
          <Field label="启动参数" htmlFor={`${id}-terminal-args`} hint="以空格分隔，{dir} 替换为目标目录；留空则以目标目录为工作目录启动">
            <Input id={`${id}-terminal-args`} className="font-mono" value={args} spellCheck={false} onChange={(e) => setArgs(e.target.value)} placeholder="--working-directory {dir}" />
          </Field>
        </>
      ) : null}
      <div className="flex justify-end">
        <Button size="sm" onClick={save}>
          保存终端设置
        </Button>
      </div>
    </div>
  );
}

function AppearanceCard({ config }: { config: AppConfig }) {
  return (
    <Card>
      <CardHeader icon={<MonitorCog />} title="外观" />
      <div className="p-4">
        <Field label="主题">
          <Segmented<Theme>
            label="主题"
            value={config.theme}
            onChange={(theme) => void saveConfig({ ...config, theme }).catch((e) => toast("error", errorText(e)))}
            options={[
              { value: "system", label: "跟随系统" },
              { value: "light", label: "浅色" },
              { value: "dark", label: "深色" },
            ]}
          />
        </Field>
      </div>
    </Card>
  );
}

export function UpdateCard() {
  const s = updateState.use();
  const env = useEnvironment();
  const busy = operation.use().id !== null;
  return (
    <Card>
      <CardHeader
        icon={<Download />}
        title="应用更新"
        actions={<Mono className="text-label text-fg-muted">当前 v{env.data?.version ?? "—"}</Mono>}
      />
      <div className="space-y-3 p-4">
        {s.status === "available" || s.status === "downloading" || s.status === "downloaded" || s.status === "installed" ? (
          <Notice tone="info" title={`发现新版本 ${s.version}`}>
            {s.notes ? <pre className="selectable mt-1 max-h-40 overflow-auto font-sans whitespace-pre-wrap">{s.notes}</pre> : null}
          </Notice>
        ) : null}
        {s.status === "upToDate" ? <p className="text-body text-success">已是最新版本</p> : null}
        {s.error ? (
          <Notice tone="error" icon={<CircleAlert />} title={s.error}>
            <button type="button" className="text-accent underline" onClick={() => void openUrl(RELEASES_URL)}>
              打开发布页
            </button>
          </Notice>
        ) : null}
        {s.status === "downloading" ? (
          <div className="space-y-1">
            <div className="h-1.5 overflow-hidden rounded-full bg-muted" role="progressbar" aria-label="下载进度" aria-valuenow={s.progress ?? undefined} aria-valuemin={0} aria-valuemax={100}>
              <div className="h-full bg-accent transition-[width]" style={{ width: `${s.progress ?? 10}%` }} />
            </div>
            <p className="text-label text-fg-secondary">正在下载{s.progress != null ? ` ${s.progress}%` : "…"}</p>
          </div>
        ) : null}
        <div className="flex flex-wrap items-center gap-2">
          {s.status === "available" ? (
            <Button variant="primary" onClick={() => void downloadUpdate()}>
              <Download />
              下载
            </Button>
          ) : s.status === "downloaded" || s.status === "installed" ? (
            <Button variant="primary" disabled={busy} onClick={() => void installAndRestart()}>
              <RotateCcw />
              {s.status === "installed" ? "重启" : "安装并重启"}
            </Button>
          ) : (
            <Button loading={s.status === "checking"} disabled={s.status === "downloading"} onClick={() => void checkForUpdates(true)}>
              <RefreshCw />
              检查更新
            </Button>
          )}
          {busy && (s.status === "downloaded" || s.status === "installed") ? <span className="text-label text-warning">有操作正在运行，完成后才能重启</span> : null}
          <button type="button" className="ml-auto text-label text-accent hover:underline" onClick={() => void openUrl(RELEASES_URL)}>
            发布页
          </button>
        </div>
      </div>
    </Card>
  );
}

export function SettingsPage({ config }: { config: AppConfig }) {
  const role = creatingProject.use();
  const creating = role !== null || config.projects.length === 0;
  const current = config.projects.find((p) => p.id === config.activeProject) ?? config.projects[0];

  return (
    <div className="space-y-4">
      <PageHeader title="设置" subtitle="项目配置、运行环境与应用更新" />
      <ProjectForm key={creating ? `new:${role ?? "extranet"}` : current?.id} config={config} initial={current && !creating ? toDraft(current) : newProject(role ?? undefined)} creating={creating} />
      <EnvironmentCard config={config} />
      <AppearanceCard config={config} />
      <UpdateCard />
      {current && !creating ? (
        <p className="text-label text-fg-muted">
          项目标识 <Badge className="font-mono">{current.id}</Badge>
        </p>
      ) : null}
    </div>
  );
}
