import { useState } from "react";
import { ArrowRight, CircleAlert, CloudUpload } from "lucide-react";
import { commands, type PushPlan } from "@/bindings";
import { Badge, Button, Checkbox, Dialog, Mono, Notice, Table, Td, Th } from "@/ui";
import { shortSha } from "@/lib/format";
import { run, toast } from "@/app/runtime";

/**
 * 推送确认：展示冻结计划；非快进必须勾选覆盖确认才能推送。
 * 计划只能执行一次，关闭对话框即作废。
 */
export function PushDialog({ projectId, plan, onClose }: { projectId: string; plan: PushPlan; onClose: () => void }) {
  const [force, setForce] = useState(false);
  const [pushing, setPushing] = useState(false);
  const target = plan.targetRef.replace(/^refs\/heads\//, "");

  const close = () => {
    void commands.discardPush(plan.planId);
    onClose();
  };

  const push = async () => {
    setPushing(true);
    const r = await run("推送到 GitLab", () => commands.executePush(projectId, plan.planId, force));
    setPushing(false);
    if (!r) return onClose();
    if (r.result === "pushed") toast("success", `已推送到 ${r.target}，并已核实远程分支`);
    else toast("warning", `推送结果未知：远程当前为 ${shortSha(r.remoteOid)}`, r.detail);
    onClose();
  };

  const command = `git push ${plan.nonFastForward ? `--force-with-lease=${plan.targetRef}:${shortSha(plan.remoteOid)} ` : ""}origin ${plan.branch}:${plan.targetRef}`;

  return (
    <Dialog
      open
      width={640}
      dismissible={!pushing}
      onOpenChange={(o) => !o && close()}
      icon={<CloudUpload />}
      title={
        <span className="flex items-center gap-2">
          推送到 GitLab <Badge tone="accent">内网回传</Badge>
        </span>
      }
      description="核对目标分支与提交后推送；推送后会重新读取远程核实结果"
      footer={
        <>
          <Mono className="mr-auto min-w-0 truncate text-label text-fg-muted" title={command}>
            {command}
          </Mono>
          <Button onClick={close} disabled={pushing}>
            取消
          </Button>
          <Button variant={plan.nonFastForward ? "danger" : "primary"} loading={pushing} disabled={plan.nonFastForward && !force} onClick={push}>
            <CloudUpload />
            推送
          </Button>
        </>
      }
    >
      <div className="space-y-4">
        <div className="space-y-2 rounded-lg border border-border bg-app p-3 text-body">
          <div className="flex flex-wrap items-center gap-2">
            <span className="text-fg-secondary">源</span>
            <Badge className="h-6 font-mono text-label">{plan.branch}</Badge>
            <ArrowRight className="size-4 text-fg-muted" aria-hidden />
            <span className="text-fg-secondary">目标</span>
            <Badge tone="accent" className="h-6 font-mono text-label">{plan.targetRef}</Badge>
          </div>
          <p>
            <span className="text-fg-secondary">远程仓库：</span>
            <Mono>{plan.remoteUrl}</Mono>
          </p>
          <p className="flex items-center gap-2">
            <span className="text-fg-secondary">远程当前</span>
            <Mono>{plan.remoteOid ? shortSha(plan.remoteOid) : "（分支不存在，将新建）"}</Mono>
            <ArrowRight className="size-4 text-fg-muted" aria-hidden />
            <span className="text-fg-secondary">推送后</span>
            <Mono className="text-accent">{shortSha(plan.sourceOid)}</Mono>
          </p>
        </div>

        <div className="space-y-2">
          <p className="text-body font-semibold">将推送的提交（{plan.commits.length}）</p>
          {plan.commits.length ? (
            <div className="max-h-56 overflow-y-auto rounded-lg border border-border">
              <Table>
                <thead>
                  <tr>
                    <Th className="w-24">SHA</Th>
                    <Th className="w-24">作者</Th>
                    <Th className="w-28">日期</Th>
                    <Th>说明</Th>
                  </tr>
                </thead>
                <tbody>
                  {plan.commits.map((c) => (
                    <tr key={c.sha}>
                      <Td className="font-mono text-accent">{shortSha(c.sha)}</Td>
                      <Td className="truncate">{c.author}</Td>
                      <Td className="font-mono text-fg-secondary">{c.date.slice(0, 10)}</Td>
                      <Td className="selectable">{c.subject}</Td>
                    </tr>
                  ))}
                </tbody>
              </Table>
            </div>
          ) : (
            <p className="text-body text-fg-muted">远程分支已包含这些提交，没有新提交。</p>
          )}
        </div>

        {plan.nonFastForward ? (
          <Notice tone="error" icon={<CircleAlert />} title={`非快进推送：远程分支 ${target} 包含本地没有的提交 ${shortSha(plan.remoteOid)}，普通推送会被拒绝。`}>
            <label className="mt-2 flex items-center gap-2 text-error">
              <Checkbox checked={force} onCheckedChange={(v) => setForce(v === true)} />
              我确认用 force-with-lease 覆盖远程分支（只在远程仍为 {shortSha(plan.remoteOid)} 时生效）
            </label>
          </Notice>
        ) : null}
      </div>
    </Dialog>
  );
}
