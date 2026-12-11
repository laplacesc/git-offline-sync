import * as React from "react";
import { Checkbox as CheckboxPrimitive, Dialog as DialogPrimitive, RadioGroup as RadioPrimitive, Select as SelectPrimitive, Tooltip as TooltipPrimitive } from "radix-ui";
import { Check, ChevronDown, Copy, LoaderCircle, X } from "lucide-react";
import { cn } from "@/lib/cn";

/* ---------------- Button ---------------- */

const buttonVariants = {
  primary: "bg-accent text-on-accent hover:bg-accent-hover border-transparent",
  secondary: "bg-card text-fg border-border-strong hover:bg-muted",
  ghost: "bg-transparent text-fg-secondary border-transparent hover:bg-muted hover:text-fg",
  danger: "bg-error text-on-accent border-transparent hover:opacity-90",
} as const;

type ButtonProps = React.ComponentProps<"button"> & {
  variant?: keyof typeof buttonVariants;
  size?: "md" | "sm" | "icon";
  loading?: boolean;
};

export function Button({ variant = "secondary", size = "md", loading, disabled, className, children, type = "button", ...props }: ButtonProps) {
  return (
    <button
      type={type}
      disabled={disabled || loading}
      aria-busy={loading || undefined}
      className={cn(
        "inline-flex shrink-0 items-center justify-center gap-1.5 rounded border font-medium whitespace-nowrap transition-colors",
        "disabled:pointer-events-none disabled:opacity-50 [&_svg]:size-4 [&_svg]:shrink-0",
        size === "md" && "h-8 px-3 text-emphasis",
        size === "sm" && "h-7 px-2.5 text-label",
        size === "icon" && "size-7",
        buttonVariants[variant],
        className,
      )}
      {...props}
    >
      {loading ? <LoaderCircle className="animate-spin" aria-hidden /> : null}
      {children}
    </button>
  );
}

/* ---------------- CopyButton ---------------- */

/** 复制文本到剪贴板的图标按钮；行未悬停时调淡（不隐藏，键盘可达）。 */
export function CopyButton({ text, label, onCopied, onError, className }: {
  text: string;
  label: string;
  onCopied?: () => void;
  onError?: (e: unknown) => void;
  className?: string;
}) {
  const [copied, setCopied] = React.useState(false);
  React.useEffect(() => {
    if (!copied) return;
    const t = setTimeout(() => setCopied(false), 1500);
    return () => clearTimeout(t);
  }, [copied]);
  return (
    <Button
      size="icon"
      variant="ghost"
      aria-label={`复制${label}`}
      title={`复制${label}`}
      className={cn("size-6 opacity-40 group-hover:opacity-100 focus-visible:opacity-100 [&_svg]:size-3.5", copied && "text-success opacity-100", className)}
      onClick={(e) => {
        e.stopPropagation();
        navigator.clipboard.writeText(text).then(
          () => {
            setCopied(true);
            onCopied?.();
          },
          (err: unknown) => onError?.(err),
        );
      }}
    >
      {copied ? <Check aria-hidden /> : <Copy aria-hidden />}
    </Button>
  );
}

/* ---------------- Badge ---------------- */

const badgeTones = {
  neutral: "bg-muted text-fg-secondary",
  accent: "bg-accent-subtle text-accent",
  success: "bg-success-bg text-success",
  warning: "bg-warning-bg text-warning",
  error: "bg-error-bg text-error",
  info: "bg-info-bg text-info",
  solid: "bg-accent text-on-accent",
} as const;

export type Tone = keyof typeof badgeTones;

export function Badge({ tone = "neutral", className, ...props }: React.ComponentProps<"span"> & { tone?: Tone }) {
  return <span className={cn("inline-flex h-5 items-center gap-1 rounded px-1.5 text-caption font-medium whitespace-nowrap", badgeTones[tone], className)} {...props} />;
}

/* ---------------- Card ---------------- */

export function Card({ className, ...props }: React.ComponentProps<"section">) {
  return <section className={cn("rounded-lg border border-border bg-card", className)} {...props} />;
}

export function CardHeader({ icon, title, actions, className }: { icon?: React.ReactNode; title: React.ReactNode; actions?: React.ReactNode; className?: string }) {
  return (
    <header className={cn("flex min-h-12 items-center gap-2 border-b border-border px-4 py-2", className)}>
      {icon ? <span className="text-accent [&_svg]:size-4">{icon}</span> : null}
      <h2 className="min-w-0 flex-1 truncate text-emphasis font-semibold">{title}</h2>
      {actions}
    </header>
  );
}

/* ---------------- Notice ---------------- */

export function Notice({ tone = "info", title, children, className, icon }: { tone?: "info" | "warning" | "error" | "success"; title?: React.ReactNode; children?: React.ReactNode; className?: string; icon?: React.ReactNode }) {
  const tones = {
    info: "border-info/30 bg-info-bg",
    warning: "border-warning/30 bg-warning-bg",
    error: "border-error/30 bg-error-bg",
    success: "border-success/30 bg-success-bg",
  };
  const text = { info: "text-info", warning: "text-warning", error: "text-error", success: "text-success" };
  return (
    <div role={tone === "error" ? "alert" : "status"} className={cn("flex gap-2.5 rounded-lg border px-3 py-2.5", tones[tone], className)}>
      {icon ? <span className={cn("mt-0.5 [&_svg]:size-4", text[tone])}>{icon}</span> : null}
      <div className="min-w-0 flex-1 text-body">
        {title ? <p className="font-medium text-fg">{title}</p> : null}
        {children ? <div className="text-fg-secondary">{children}</div> : null}
      </div>
    </div>
  );
}

/* ---------------- Form controls ---------------- */

export function Input({ className, ...props }: React.ComponentProps<"input">) {
  return (
    <input
      className={cn(
        "h-8 w-full min-w-0 rounded-lg border border-border-strong bg-card px-2.5 text-body text-fg placeholder:text-fg-muted",
        "focus-visible:border-accent focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/25 disabled:opacity-60 aria-invalid:border-error",
        className,
      )}
      {...props}
    />
  );
}

export function Field({ label, hint, error, children, htmlFor }: { label: React.ReactNode; hint?: React.ReactNode; error?: React.ReactNode; children: React.ReactNode; htmlFor?: string }) {
  return (
    <div className="grid grid-cols-[112px_1fr] items-start gap-x-4 gap-y-1">
      <label htmlFor={htmlFor} className="pt-1.5 text-right text-body text-fg-secondary">
        {label}
      </label>
      <div className="min-w-0 space-y-1">
        {children}
        {error ? <p className="text-label text-error">{error}</p> : hint ? <p className="text-label text-fg-muted">{hint}</p> : null}
      </div>
    </div>
  );
}

export function Checkbox({ className, ...props }: React.ComponentProps<typeof CheckboxPrimitive.Root>) {
  return (
    <CheckboxPrimitive.Root
      className={cn(
        "peer inline-flex size-4 shrink-0 items-center justify-center rounded-sm border border-border-strong bg-card",
        "data-[state=checked]:border-accent data-[state=checked]:bg-accent data-[state=checked]:text-on-accent disabled:opacity-50",
        className,
      )}
      {...props}
    >
      <CheckboxPrimitive.Indicator>
        <Check className="size-3" strokeWidth={3} />
      </CheckboxPrimitive.Indicator>
    </CheckboxPrimitive.Root>
  );
}

export function Segmented<T extends string>({ value, onChange, options, label, disabled }: { value: T; onChange: (v: T) => void; options: { value: T; label: React.ReactNode; disabled?: boolean }[]; label: string; disabled?: boolean }) {
  return (
    <RadioPrimitive.Root
      aria-label={label}
      value={value}
      onValueChange={(v) => onChange(v as T)}
      disabled={disabled}
      orientation="horizontal"
      className="inline-flex h-8 rounded-lg border border-border bg-muted p-0.5"
    >
      {options.map((o) => (
        <RadioPrimitive.Item
          key={o.value}
          value={o.value}
          disabled={o.disabled}
          className="rounded-md px-3 text-body text-fg-secondary data-[state=checked]:bg-card data-[state=checked]:font-medium data-[state=checked]:text-accent data-[state=checked]:shadow-sm disabled:opacity-50"
        >
          {o.label}
        </RadioPrimitive.Item>
      ))}
    </RadioPrimitive.Root>
  );
}

export function Select({ value, onChange, options, label, id, disabled, placeholder }: { value: string; onChange: (v: string) => void; options: { value: string; label: string; disabled?: boolean }[]; label?: string; id?: string; disabled?: boolean; placeholder?: string }) {
  return (
    <SelectPrimitive.Root value={value} onValueChange={onChange} disabled={disabled}>
      <SelectPrimitive.Trigger
        id={id}
        aria-label={label}
        className="inline-flex h-8 w-full items-center justify-between gap-2 rounded-lg border border-border-strong bg-card px-2.5 text-body text-fg disabled:opacity-60"
      >
        <SelectPrimitive.Value placeholder={placeholder} />
        <SelectPrimitive.Icon>
          <ChevronDown className="size-4 text-fg-muted" />
        </SelectPrimitive.Icon>
      </SelectPrimitive.Trigger>
      <SelectPrimitive.Portal>
        <SelectPrimitive.Content position="popper" sideOffset={4} className="z-50 max-h-[min(18rem,var(--radix-select-content-available-height))] min-w-(--radix-select-trigger-width) overflow-y-auto rounded-lg border border-border bg-card shadow-lg">
          <SelectPrimitive.Viewport className="p-1">
            {options.map((o) => (
              <SelectPrimitive.Item
                key={o.value}
                value={o.value}
                disabled={o.disabled}
                className="flex h-8 cursor-default items-center justify-between gap-2 rounded px-2 text-body outline-none data-highlighted:bg-muted data-disabled:text-fg-muted data-[state=checked]:text-accent"
              >
                <SelectPrimitive.ItemText>{o.label}</SelectPrimitive.ItemText>
                <SelectPrimitive.ItemIndicator>
                  <Check className="size-3.5" />
                </SelectPrimitive.ItemIndicator>
              </SelectPrimitive.Item>
            ))}
          </SelectPrimitive.Viewport>
        </SelectPrimitive.Content>
      </SelectPrimitive.Portal>
    </SelectPrimitive.Root>
  );
}

/* ---------------- Dialog ---------------- */

export function Dialog({ open, onOpenChange, title, description, icon, width = 600, children, footer, dismissible = true }: {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  title: React.ReactNode;
  description?: React.ReactNode;
  icon?: React.ReactNode;
  width?: number;
  children: React.ReactNode;
  footer?: React.ReactNode;
  /** 进行中的操作不允许用 Esc 或遮罩关闭。 */
  dismissible?: boolean;
}) {
  const guard = (e: Event) => {
    if (!dismissible) e.preventDefault();
  };
  // 对话框由普通按钮打开（不是 Dialog.Trigger），关闭时手动把焦点还给打开前的元素。
  const opener = React.useRef<HTMLElement | null>(null);
  return (
    <DialogPrimitive.Root open={open} onOpenChange={(v) => (v || dismissible) && onOpenChange(v)}>
      <DialogPrimitive.Portal>
        <DialogPrimitive.Overlay className="fixed inset-0 z-40 bg-black/40" />
        <DialogPrimitive.Content
          onOpenAutoFocus={() => {
            opener.current = document.activeElement instanceof HTMLElement ? document.activeElement : null;
          }}
          onCloseAutoFocus={(e) => {
            if (opener.current?.isConnected) {
              e.preventDefault();
              opener.current.focus();
            }
          }}
          onEscapeKeyDown={guard}
          onPointerDownOutside={guard}
          onInteractOutside={guard}
          {...(description ? {} : { "aria-describedby": undefined })}
          style={{ width }}
          className="fixed top-1/2 left-1/2 z-50 flex max-h-[calc(100vh-48px)] max-w-[calc(100vw-48px)] -translate-x-1/2 -translate-y-1/2 flex-col rounded-lg border border-border bg-card shadow-2xl outline-none"
        >
          <header className="flex items-start gap-3 border-b border-border px-5 py-4">
            {icon ? <span className="mt-0.5 flex size-8 items-center justify-center rounded-lg border border-border bg-muted text-fg-secondary [&_svg]:size-4">{icon}</span> : null}
            <div className="min-w-0 flex-1">
              <DialogPrimitive.Title className="text-title font-semibold break-all">{title}</DialogPrimitive.Title>
              {description ? <DialogPrimitive.Description className="text-body text-fg-secondary">{description}</DialogPrimitive.Description> : null}
            </div>
            {dismissible ? (
              <DialogPrimitive.Close asChild>
                <Button variant="ghost" size="icon" aria-label="关闭">
                  <X />
                </Button>
              </DialogPrimitive.Close>
            ) : null}
          </header>
          <div className="min-h-0 flex-1 overflow-y-auto px-5 py-4">{children}</div>
          {footer ? <footer className="flex items-center justify-end gap-2 rounded-b-lg border-t border-border bg-app px-5 py-3">{footer}</footer> : null}
        </DialogPrimitive.Content>
      </DialogPrimitive.Portal>
    </DialogPrimitive.Root>
  );
}

/* ---------------- Tooltip ---------------- */

export function Tooltip({ content, children }: { content: React.ReactNode; children: React.ReactElement }) {
  if (!content) return children;
  return (
    <TooltipPrimitive.Root delayDuration={300}>
      <TooltipPrimitive.Trigger asChild>{children}</TooltipPrimitive.Trigger>
      <TooltipPrimitive.Portal>
        <TooltipPrimitive.Content sideOffset={4} className="z-50 max-w-80 rounded bg-fg px-2 py-1 text-label text-app shadow">
          {content}
        </TooltipPrimitive.Content>
      </TooltipPrimitive.Portal>
    </TooltipPrimitive.Root>
  );
}

export const TooltipProvider = TooltipPrimitive.Provider;

/* ---------------- Table ---------------- */

export function Table({ className, ...props }: React.ComponentProps<"table">) {
  return <table className={cn("w-full border-collapse text-body", className)} {...props} />;
}

export function Th({ className, ...props }: React.ComponentProps<"th">) {
  return <th className={cn("h-9 border-b border-border bg-muted/60 px-4 text-left text-label font-medium text-fg-secondary", className)} {...props} />;
}

export function Td({ className, ...props }: React.ComponentProps<"td">) {
  return <td className={cn("h-9 border-b border-border px-4", className)} {...props} />;
}

/* ---------------- Misc ---------------- */

export function Mono({ className, ...props }: React.ComponentProps<"span">) {
  return <span className={cn("selectable font-mono", className)} {...props} />;
}

export function Empty({ icon, title, children, action }: { icon?: React.ReactNode; title: React.ReactNode; children?: React.ReactNode; action?: React.ReactNode }) {
  return (
    <div className="flex flex-col items-center gap-2 px-6 py-10 text-center">
      {icon ? <span className="text-fg-muted [&_svg]:size-8">{icon}</span> : null}
      <p className="text-emphasis font-medium">{title}</p>
      {children ? <div className="max-w-md text-body text-fg-secondary">{children}</div> : null}
      {action}
    </div>
  );
}

export function PageHeader({ title, tag, subtitle, actions }: { title: React.ReactNode; tag?: React.ReactNode; subtitle?: React.ReactNode; actions?: React.ReactNode }) {
  return (
    <header className="flex items-start gap-4 pb-4">
      <div className="min-w-0 flex-1">
        <h1 className="flex items-center gap-2 text-page font-semibold">
          {title}
          {tag ? <Badge tone="accent" className="font-mono">{tag}</Badge> : null}
        </h1>
        {subtitle ? <p className="text-body text-fg-secondary">{subtitle}</p> : null}
      </div>
      {actions ? <div className="flex items-center gap-2">{actions}</div> : null}
    </header>
  );
}
