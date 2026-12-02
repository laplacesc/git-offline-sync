import type { ExtranetSide, IntranetSide, Project } from "@/bindings";

type Role = Project["side"]["role"];

/** 编辑中的项目：两侧字段都保留，切换角色不丢输入。 */
export type ProjectDraft = Omit<Project, "side"> & { role: Role; intranet: IntranetSide; extranet: ExtranetSide };

export function newProject(role: Role = "extranet"): ProjectDraft {
  return {
    id: crypto.randomUUID(),
    name: "",
    packageName: "",
    mainline: "main",
    transferDir: "",
    mirrorDir: "",
    role,
    intranet: { gitlabUrl: "", workDir: "" },
    extranet: { devRepo: "", userName: "", userEmail: "", workspaceRoot: "" },
  };
}

export function toDraft(p: Project): ProjectDraft {
  const base = newProject(p.side.role);
  const { side, ...rest } = p;
  if (side.role === "intranet") return { ...base, ...rest, intranet: { gitlabUrl: side.gitlabUrl, workDir: side.workDir } };
  return { ...base, ...rest, extranet: { devRepo: side.devRepo, userName: side.userName, userEmail: side.userEmail, workspaceRoot: side.workspaceRoot } };
}

export function fromDraft(d: ProjectDraft): Project {
  const { role, intranet, extranet, ...rest } = d;
  const trimmed = { ...rest, name: rest.name.trim(), packageName: rest.packageName.trim(), mainline: rest.mainline.trim(), transferDir: rest.transferDir.trim(), mirrorDir: rest.mirrorDir.trim() };
  return role === "intranet"
    ? { ...trimmed, side: { role, gitlabUrl: intranet.gitlabUrl.trim(), workDir: intranet.workDir.trim() } }
    : { ...trimmed, side: { role, devRepo: extranet.devRepo.trim(), userName: extranet.userName.trim(), userEmail: extranet.userEmail.trim(), workspaceRoot: extranet.workspaceRoot.trim() } };
}
