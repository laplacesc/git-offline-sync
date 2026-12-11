import { useState } from "react";
import { describe, expect, it, vi } from "vitest";
import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { Button, CopyButton, Dialog, Segmented } from "@/ui";

function DialogHarness({ dismissible }: { dismissible: boolean }) {
  const [open, setOpen] = useState(false);
  return (
    <>
      <Button onClick={() => setOpen(true)}>打开</Button>
      <Dialog open={open} onOpenChange={setOpen} title="确认" dismissible={dismissible} footer={<Button onClick={() => setOpen(false)}>完成</Button>}>
        <input aria-label="内容" />
      </Dialog>
    </>
  );
}

describe("基础组件键盘与焦点", () => {
  it("对话框打开时焦点进入、Esc 关闭后焦点回到触发按钮", async () => {
    const user = userEvent.setup();
    render(<DialogHarness dismissible />);
    const trigger = screen.getByRole("button", { name: "打开" });
    await user.click(trigger);
    const dialog = await screen.findByRole("dialog", { name: "确认" });
    expect(dialog.contains(document.activeElement)).toBe(true);
    await user.keyboard("{Escape}");
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    await waitFor(() => expect(document.activeElement).toBe(trigger));
  });

  it("运行中的对话框不响应 Esc", async () => {
    const user = userEvent.setup();
    render(<DialogHarness dismissible={false} />);
    await user.click(screen.getByRole("button", { name: "打开" }));
    await screen.findByRole("dialog");
    await user.keyboard("{Escape}");
    expect(screen.getByRole("dialog")).toBeTruthy();
  });

  it("分段选择可用方向键切换且跳过禁用项", async () => {
    const onChange = vi.fn();
    const user = userEvent.setup();
    render(
      <Segmented
        label="后端"
        value="worktree"
        onChange={onChange}
        options={[
          { value: "worktree", label: "worktree" },
          { value: "ovnfs", label: "ovnfs", disabled: true },
          { value: "other", label: "other" },
        ]}
      />,
    );
    const group = screen.getByRole("radiogroup", { name: "后端" });
    await user.tab();
    expect(group.contains(document.activeElement)).toBe(true);
    await user.keyboard("{ArrowRight}");
    expect(document.activeElement?.textContent).toBe("other");
    await user.keyboard(" ");
    expect(onChange).toHaveBeenLastCalledWith("other");
  });

  it("复制按钮可用键盘触发，写入完整文本且不冒泡到行", async () => {
    const user = userEvent.setup();
    const onRow = vi.fn();
    const onCopied = vi.fn();
    render(
      <div onClick={onRow}>
        <CopyButton text="review/7/feature/a" label="分支名" onCopied={onCopied} />
      </div>,
    );
    await user.tab();
    expect(document.activeElement).toBe(screen.getByRole("button", { name: "复制分支名" }));
    await user.keyboard("{Enter}");
    await waitFor(() => expect(onCopied).toHaveBeenCalledOnce());
    expect(await navigator.clipboard.readText()).toBe("review/7/feature/a");
    expect(onRow).not.toHaveBeenCalled();
  });

  it("剪贴板拒绝写入时报告错误", async () => {
    const user = userEvent.setup();
    const denied = new Error("denied");
    vi.spyOn(navigator.clipboard, "writeText").mockRejectedValueOnce(denied);
    const onCopied = vi.fn();
    const onError = vi.fn();
    render(<CopyButton text="x" label="分支名" onCopied={onCopied} onError={onError} />);
    await user.click(screen.getByRole("button", { name: "复制分支名" }));
    await waitFor(() => expect(onError).toHaveBeenCalledWith(denied));
    expect(onCopied).not.toHaveBeenCalled();
  });
});
