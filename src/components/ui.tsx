import { useEffect, useId, useRef, useState, type ButtonHTMLAttributes, type ReactNode } from "react";
import { AlertTriangle, CheckCircle2, Info, Loader2, ShieldAlert, X } from "lucide-react";
import type { Safety } from "../lib/types";

export function cx(...parts: (string | false | null | undefined)[]) {
  return parts.filter(Boolean).join(" ");
}

export function Card({ children, className, padded = true }: { children: ReactNode; className?: string; padded?: boolean }) {
  return (
    <section className={cx("rounded-lg border border-line bg-surface shadow-card", padded && "p-5", className)}>{children}</section>
  );
}

export function CardTitle({ icon, title, subtitle, action }: { icon?: ReactNode; title: ReactNode; subtitle?: ReactNode; action?: ReactNode }) {
  return (
    <div className="mb-4 flex items-start justify-between gap-3">
      <div className="flex min-w-0 items-start gap-3">
        {icon && <div className="mt-0.5 text-accent">{icon}</div>}
        <div className="min-w-0">
          <h3 className="font-display text-[15px] font-semibold leading-tight">{title}</h3>
          {subtitle && <p className="mt-1 text-[13px] text-muted">{subtitle}</p>}
        </div>
      </div>
      {action}
    </div>
  );
}

type Variant = "primary" | "secondary" | "ghost" | "danger";
type Size = "sm" | "md";

export function Button({
  variant = "secondary",
  size = "md",
  loading,
  icon,
  children,
  className,
  disabled,
  ...rest
}: ButtonHTMLAttributes<HTMLButtonElement> & { variant?: Variant; size?: Size; loading?: boolean; icon?: ReactNode }) {
  const base =
    "inline-flex items-center justify-center gap-2 rounded-md font-medium transition-colors focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-accent disabled:cursor-not-allowed disabled:opacity-50 whitespace-nowrap";
  const sizes: Record<Size, string> = { sm: "h-7 px-2.5 text-[12.5px]", md: "h-8 px-3.5 text-[13px]" };
  const variants: Record<Variant, string> = {
    primary: "bg-accent text-accent-fg hover:bg-accent-hover",
    secondary: "border border-line-strong bg-surface-2 text-fg hover:bg-hover",
    ghost: "text-fg hover:bg-hover",
    danger: "bg-danger text-white hover:opacity-90 dark:text-black",
  };
  return (
    <button className={cx(base, sizes[size], variants[variant], className)} disabled={disabled || loading} {...rest}>
      {loading ? <Loader2 className="size-4 animate-spin" aria-hidden /> : icon}
      {children}
    </button>
  );
}

type Tone = "neutral" | "accent" | "ok" | "warn" | "danger";
export function Badge({ tone = "neutral", children, className, title }: { tone?: Tone; children: ReactNode; className?: string; title?: string }) {
  const tones: Record<Tone, string> = {
    neutral: "bg-hover text-muted",
    accent: "bg-accent-soft text-accent",
    ok: "bg-ok-soft text-ok",
    warn: "bg-warn-soft text-warn",
    danger: "bg-danger-soft text-danger",
  };
  return (
    <span title={title} className={cx("inline-flex items-center gap-1 rounded px-1.5 py-0.5 text-[11.5px] font-medium leading-4", tones[tone], className)}>
      {children}
    </span>
  );
}

export function SafetyBadge({ safety }: { safety: Safety }) {
  if (safety === "green") return <Badge tone="ok">GREEN · Safe</Badge>;
  if (safety === "yellow") return <Badge tone="warn">YELLOW · Optional</Badge>;
  return <Badge tone="danger">RED · Protected</Badge>;
}

export function Toggle({
  checked,
  onChange,
  disabled,
  label,
  description,
}: {
  checked: boolean;
  onChange: (v: boolean) => void;
  disabled?: boolean;
  label?: ReactNode;
  description?: ReactNode;
}) {
  const id = useId();
  const sw = (
    <button
      id={id}
      role="switch"
      aria-checked={checked}
      disabled={disabled}
      onClick={() => onChange(!checked)}
      className={cx(
        "relative inline-flex h-5 w-10 shrink-0 items-center rounded-full border transition-colors focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-accent disabled:cursor-not-allowed disabled:opacity-50",
        checked ? "border-accent bg-accent" : "border-line-strong bg-transparent",
      )}
    >
      <span
        className={cx(
          "inline-block size-3 rounded-full transition-transform",
          checked ? "translate-x-[22px] bg-accent-fg" : "translate-x-[4px] bg-muted",
        )}
      />
    </button>
  );
  if (!label) return sw;
  return (
    <div className="flex items-center justify-between gap-6 py-2.5">
      <label htmlFor={id} className="min-w-0 cursor-pointer">
        <div className="text-[13.5px]">{label}</div>
        {description && <div className="mt-0.5 text-[12.5px] text-muted">{description}</div>}
      </label>
      {sw}
    </div>
  );
}

export function Checkbox({ checked, onChange, disabled, label, indeterminate, title }: { checked: boolean; onChange: (v: boolean) => void; disabled?: boolean; label?: ReactNode; indeterminate?: boolean; title?: string }) {
  const ref = useRef<HTMLInputElement>(null);
  useEffect(() => {
    if (ref.current) ref.current.indeterminate = !!indeterminate;
  }, [indeterminate]);
  return (
    <label className={cx("inline-flex items-center gap-2", disabled ? "cursor-not-allowed opacity-50" : "cursor-pointer")} title={title}>
      <input
        ref={ref}
        type="checkbox"
        className="size-4 cursor-pointer accent-[var(--app-accent)] disabled:cursor-not-allowed"
        checked={checked}
        disabled={disabled}
        onChange={(e) => onChange(e.target.checked)}
        onClick={(e) => e.stopPropagation()}
      />
      {label && <span className="text-[13px]">{label}</span>}
    </label>
  );
}

export function Spinner({ className }: { className?: string }) {
  return <Loader2 className={cx("size-4 animate-spin text-accent", className)} aria-label="Loading" />;
}

export function ProgressBar({ value, tone = "accent", indeterminate, className }: { value?: number; tone?: "accent" | "ok" | "warn" | "danger"; indeterminate?: boolean; className?: string }) {
  const colors = { accent: "bg-accent", ok: "bg-ok", warn: "bg-warn", danger: "bg-danger" };
  return (
    <div className={cx("h-1.5 w-full overflow-hidden rounded-full bg-hover", className)} role="progressbar" aria-valuenow={indeterminate ? undefined : Math.round(value ?? 0)} aria-valuemin={0} aria-valuemax={100}>
      {indeterminate ? (
        <div className={cx("h-full w-2/5 rounded-full", colors[tone])} style={{ animation: "indeterminate 1.2s ease-in-out infinite" }} />
      ) : (
        <div className={cx("h-full rounded-full transition-[width] duration-500", colors[tone])} style={{ width: `${Math.max(0, Math.min(100, value ?? 0))}%` }} />
      )}
    </div>
  );
}

export function Banner({ tone = "info", title, children, action }: { tone?: "info" | "warn" | "danger" | "ok"; title?: ReactNode; children?: ReactNode; action?: ReactNode }) {
  const map = {
    info: { cls: "border-accent/30 bg-accent-soft", icon: <Info className="size-4 text-accent" /> },
    warn: { cls: "border-warn/30 bg-warn-soft", icon: <AlertTriangle className="size-4 text-warn" /> },
    danger: { cls: "border-danger/30 bg-danger-soft", icon: <ShieldAlert className="size-4 text-danger" /> },
    ok: { cls: "border-ok/30 bg-ok-soft", icon: <CheckCircle2 className="size-4 text-ok" /> },
  }[tone];
  return (
    <div className={cx("flex items-start gap-3 rounded-lg border px-4 py-3", map.cls)}>
      <div className="mt-0.5 shrink-0">{map.icon}</div>
      <div className="min-w-0 flex-1 text-[13px]">
        {title && <div className="font-semibold">{title}</div>}
        {children && <div className={cx("text-muted", !!title && "mt-0.5")}>{children}</div>}
      </div>
      {action}
    </div>
  );
}

export function PageHeader({ title, subtitle, actions }: { title: string; subtitle?: ReactNode; actions?: ReactNode }) {
  return (
    <header className="mb-6 flex flex-wrap items-end justify-between gap-4">
      <div>
        <h1 className="font-display text-[26px] font-semibold leading-tight tracking-[-0.01em]">{title}</h1>
        {subtitle && <p className="mt-1 max-w-3xl text-[13.5px] text-muted">{subtitle}</p>}
      </div>
      {actions && <div className="flex flex-wrap items-center gap-2">{actions}</div>}
    </header>
  );
}

export function EmptyState({ icon, title, children, action }: { icon?: ReactNode; title: string; children?: ReactNode; action?: ReactNode }) {
  return (
    <div className="flex flex-col items-center justify-center px-6 py-14 text-center">
      {icon && <div className="mb-3 text-subtle">{icon}</div>}
      <div className="font-display text-[15px] font-semibold">{title}</div>
      {children && <div className="mt-1 max-w-md text-[13px] text-muted">{children}</div>}
      {action && <div className="mt-4">{action}</div>}
    </div>
  );
}

export function Segmented<T extends string>({ value, options, onChange }: { value: T; options: { value: T; label: string }[]; onChange: (v: T) => void }) {
  return (
    <div className="inline-flex rounded-md border border-line-strong bg-surface-2 p-0.5" role="radiogroup">
      {options.map((o) => (
        <button
          key={o.value}
          role="radio"
          aria-checked={value === o.value}
          onClick={() => onChange(o.value)}
          className={cx(
            "h-7 rounded px-3 text-[12.5px] font-medium transition-colors focus-visible:outline-2 focus-visible:outline-accent",
            value === o.value ? "bg-surface text-fg shadow-card" : "text-muted hover:text-fg",
          )}
        >
          {o.label}
        </button>
      ))}
    </div>
  );
}

export function Modal({ open, onClose, title, children, footer, width = "max-w-lg" }: { open: boolean; onClose: () => void; title: ReactNode; children: ReactNode; footer?: ReactNode; width?: string }) {
  useEffect(() => {
    if (!open) return;
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && onClose();
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [open, onClose]);
  if (!open) return null;
  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/40 p-6" onMouseDown={onClose}>
      <div
        role="dialog"
        aria-modal="true"
        className={cx("page-enter flex max-h-[85vh] w-full flex-col overflow-hidden rounded-xl border border-line bg-surface shadow-2xl", width)}
        onMouseDown={(e) => e.stopPropagation()}
      >
        <div className="flex items-center justify-between border-b border-line px-5 py-3.5">
          <h2 className="font-display text-[16px] font-semibold">{title}</h2>
          <button className="rounded p-1 text-muted hover:bg-hover" onClick={onClose} aria-label="Close">
            <X className="size-4" />
          </button>
        </div>
        <div className="min-h-0 flex-1 overflow-y-auto px-5 py-4 text-[13.5px]">{children}</div>
        {footer && <div className="flex items-center justify-end gap-2 border-t border-line bg-surface-2 px-5 py-3">{footer}</div>}
      </div>
    </div>
  );
}

/** Confirmation dialog. An optional `acknowledge` text must be ticked before confirming. */
export function ConfirmDialog({
  open,
  title,
  children,
  confirmLabel = "Confirm",
  danger,
  acknowledge,
  onConfirm,
  onCancel,
  busy,
}: {
  open: boolean;
  title: string;
  children: ReactNode;
  confirmLabel?: string;
  danger?: boolean;
  acknowledge?: string;
  onConfirm: () => void;
  onCancel: () => void;
  busy?: boolean;
}) {
  const [ack, setAck] = useState(false);
  useEffect(() => {
    if (open) setAck(false);
  }, [open]);
  return (
    <Modal
      open={open}
      onClose={onCancel}
      title={title}
      footer={
        <>
          <Button variant="secondary" onClick={onCancel} disabled={busy}>
            Cancel
          </Button>
          <Button variant={danger ? "danger" : "primary"} onClick={onConfirm} loading={busy} disabled={!!acknowledge && !ack}>
            {confirmLabel}
          </Button>
        </>
      }
    >
      <div className="space-y-3">{children}</div>
      {acknowledge && (
        <div className="mt-4 rounded-md border border-line bg-surface-2 px-3 py-2.5">
          <Checkbox checked={ack} onChange={setAck} label={acknowledge} />
        </div>
      )}
    </Modal>
  );
}

export function KeyValue({ k, v }: { k: ReactNode; v: ReactNode }) {
  return (
    <div className="flex items-baseline justify-between gap-4 py-1.5 text-[13px]">
      <span className="text-muted">{k}</span>
      <span className="tabular min-w-0 truncate text-right font-medium">{v}</span>
    </div>
  );
}

export function SearchInput({ value, onChange, placeholder = "Search" }: { value: string; onChange: (v: string) => void; placeholder?: string }) {
  return (
    <input
      type="search"
      value={value}
      placeholder={placeholder}
      onChange={(e) => onChange(e.target.value)}
      className="h-8 w-64 rounded-md border border-line-strong bg-surface-2 px-3 text-[13px] outline-none placeholder:text-subtle focus:border-accent focus:border-b-2"
    />
  );
}

export function TextInput(props: React.InputHTMLAttributes<HTMLInputElement>) {
  return (
    <input
      {...props}
      className={cx(
        "h-8 w-full rounded-md border border-line-strong bg-surface-2 px-3 text-[13px] outline-none placeholder:text-subtle focus:border-accent focus:border-b-2",
        props.className,
      )}
    />
  );
}
