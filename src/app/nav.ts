import type { Project } from "@/bindings";
import { createStore } from "@/lib/store";
import { useEnvironment } from "./config";
import { operation } from "./runtime";

export type Page = "overview" | "returns" | "workspaces" | "returnExport" | "activity" | "settings";
export const page = createStore<Page>("overview");

/** 设置页正在新建项目（而不是编辑当前项目）。 */
export const creatingProject = createStore<Project["side"]["role"] | null>(null);

/** 同步按钮是否可用：找到 Git 且没有修改操作在运行。返回不可用原因。 */
export function useBlocked(): string | null {
  const env = useEnvironment();
  const op = operation.use();
  if (env.data && !env.data.git.available) return "未找到 Git，请在设置中指定路径";
  if (op.id !== null) return `正在${op.label ?? "执行操作"}，请等待完成`;
  return null;
}
