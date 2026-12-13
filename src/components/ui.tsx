import { AnimatePresence } from "motion/react";
import * as m from "motion/react-m";
import { useEffect, useId, useLayoutEffect, useRef, useState, type ButtonHTMLAttributes, type ReactNode } from "react";
import { createPortal } from "react-dom";
import { AlertTriangle, CheckCircle2, Info, Loader2, ShieldAlert, X } from "lucide-react";
import type { Safety } from "../lib/types";

export function cx(...parts: (string | false | null | undefined)[]) {
  return parts.filter(Boolean).join(" ");
}

export function Card({ children, className, padded = true }: { children: ReactNode; className?: string; padded?: boolean }) {
  return (
    <section className={cx("rounded-lg border border-line bg-surface shadow-card", padded ? "p-5" : "overflow-hidden", className)}>{children}</section>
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
    "inline-flex items-center justify-center gap-2 rounded-full font-medium transition duration-150 active:scale-[0.97] focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-accent disabled:cursor-not-allowed disabled:opacity-50 disabled:active:scale-100 whitespace-nowrap";
  const sizes: Record<Size, string> = { sm: "h-7 px-3 text-[12.5px]", md: "h-9 px-4 text-[13px]" };
  const variants: Record<Variant, string> = {
    primary: "bg-accent text-accent-fg hover:bg-accent-hover",
    secondary: "border border-line-strong bg-surface-2 text-fg hover:bg-hover",
    ghost: "text-fg hover:bg-hover",
    danger: "bg-danger text-white hover:opacity-90 dark:text-black",
  };
  return (
    <button className={cx(base, sizes[size], variants[variant], className)} disabled={disabled || loading} {...rest}>
      {loading ? <Loader2 className="keep-motion size-4 animate-spin" aria-hidden /> : icon}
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
    <span title={title} className={cx("inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-[11.5px] font-medium leading-4", tones[tone], className)}>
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
        "relative inline-flex h-6 w-11 shrink-0 items-center rounded-full border transition-colors focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-accent disabled:cursor-not-allowed disabled:opacity-50",
        checked ? "border-accent bg-accent" : "border-line-strong bg-transparent",
      )}
    >
      <span
        className={cx(
          "inline-block size-4 rounded-full transition-transform duration-200 ease-[cubic-bezier(0.3,1.5,0.6,1)]",
          checked ? "translate-x-[23px] bg-accent-fg" : "translate-x-[3px] bg-muted",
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
        className="size-4 cursor-pointer rounded-sm accent-[var(--app-accent)] disabled:cursor-not-allowed"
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
  return <Loader2 className={cx("keep-motion size-4 animate-spin text-accent", className)} aria-label="Loading" />;
}

export function ProgressBar({ value, tone = "accent", indeterminate, className }: { value?: number; tone?: "accent" | "ok" | "warn" | "danger"; indeterminate?: boolean; className?: string }) {
  const colors = { accent: "bg-accent", ok: "bg-ok", warn: "bg-warn", danger: "bg-danger" };
  return (
    <div className={cx("h-1.5 w-full overflow-hidden rounded-full bg-hover", className)} role="progressbar" aria-valuenow={indeterminate ? undefined : Math.round(value ?? 0)} aria-valuemin={0} aria-valuemax={100}>
      {indeterminate ? (
        <div className={cx("keep-motion h-full w-2/5 rounded-full", colors[tone])} style={{ animation: "indeterminate 1.2s ease-in-out infinite" }} />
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
    <div className={cx("flex items-start gap-3 rounded-lg border px-4 py-3.5", map.cls)}>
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

export function Segmented<T extends string>({ value, options, onChange, label }: { value: T; options: { value: T; label: string }[]; onChange: (v: T) => void; label?: string }) {
  const root = useRef<HTMLDivElement>(null);
  const [pill, setPill] = useState<{ x: number; width: number } | null>(null);
  useLayoutEffect(() => {
    const el = root.current;
    if (!el) return;
    const measure = () => {
      const on = el.querySelector<HTMLElement>('[aria-checked="true"]');
      setPill((old) => (on ? (old?.x === on.offsetLeft && old.width === on.offsetWidth ? old : { x: on.offsetLeft, width: on.offsetWidth }) : null));
    };
    measure();
    const ro = new ResizeObserver(measure);
    ro.observe(el);
    return () => ro.disconnect();
  }, [value, options.length]);
  const move = (e: React.KeyboardEvent) => {
    const step = e.key === "ArrowRight" || e.key === "ArrowDown" ? 1 : e.key === "ArrowLeft" || e.key === "ArrowUp" ? -1 : 0;
    if (!step) return;
    e.preventDefault();
    const i = (options.findIndex((o) => o.value === value) + step + options.length) % options.length;
    onChange(options[i].value);
    root.current?.querySelectorAll<HTMLElement>("button")[i]?.focus();
  };
  return (
    <div ref={root} className="relative inline-flex shrink-0 rounded-full border border-line-strong bg-surface-2 p-0.5" role="radiogroup" aria-label={label} onKeyDown={move}>
      {pill && <m.span aria-hidden className="absolute inset-y-0.5 left-0 rounded-full bg-control shadow-card" initial={false} animate={pill} />}
      {options.map((o) => (
        <button
          key={o.value}
          role="radio"
          aria-checked={value === o.value}
          tabIndex={value === o.value ? 0 : -1}
          onClick={() => onChange(o.value)}
          className={cx(
            "relative h-7 rounded-full px-3.5 text-[12.5px] font-medium transition-colors focus-visible:outline-2 focus-visible:outline-accent",
            value === o.value ? "text-fg" : "text-muted hover:text-fg",
          )}
        >
          {o.label}
        </button>
      ))}
    </div>
  );
}

const FOCUSABLE = 'button:not([disabled]), input:not([disabled]), select:not([disabled]), textarea:not([disabled]), a[href], [tabindex="0"]';

export function Modal(props: { open: boolean; onClose: () => void; title: ReactNode; children: ReactNode; footer?: ReactNode; width?: string }) {
  // While closing, AnimatePresence keeps showing the last open content.
  return createPortal(<AnimatePresence>{props.open && <Dialog key="dialog" {...props} />}</AnimatePresence>, document.body);
}

function Dialog({ onClose, title, children, footer, width = "max-w-lg" }: Omit<Parameters<typeof Modal>[0], "open">) {
  const box = useRef<HTMLDivElement>(null);
  const close = useRef(onClose);
  close.current = onClose;
  const titleId = useId();
  useEffect(() => {
    const before = document.activeElement as HTMLElement | null;
    box.current?.focus();
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") close.current();
      if (e.key !== "Tab" || !box.current) return;
      const items = [...box.current.querySelectorAll<HTMLElement>(FOCUSABLE)];
      const first = items[0];
      const last = items[items.length - 1];
      const at = document.activeElement;
      if (!box.current.contains(at) || (e.shiftKey && (at === first || at === box.current))) {
        e.preventDefault();
        last?.focus();
      } else if (!e.shiftKey && at === last) {
        e.preventDefault();
        first?.focus();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => {
      window.removeEventListener("keydown", onKey);
      before?.focus?.();
    };
  }, []);
  return (
    <m.div
      className="fixed inset-0 z-50 flex items-center justify-center bg-scrim p-6"
      initial={{ opacity: 0 }}
      animate={{ opacity: 1 }}
      exit={{ opacity: 0 }}
      transition={{ duration: 0.16 }}
      onMouseDown={onClose}
    >
      <m.div
        ref={box}
        role="dialog"
        aria-modal="true"
        aria-labelledby={titleId}
        tabIndex={-1}
        initial={{ scale: 0.95, y: 12 }}
        animate={{ scale: 1, y: 0 }}
        exit={{ scale: 0.97, y: 6 }}
        className={cx("overlay flex max-h-[85vh] w-full flex-col overflow-hidden rounded-2xl border border-line outline-none", width)}
        onMouseDown={(e) => e.stopPropagation()}
      >
        <div className="flex items-center justify-between px-6 pb-2 pt-5">
          <h2 id={titleId} className="font-display text-[17px] font-semibold">{title}</h2>
          <button className="-mr-1.5 rounded-full p-1.5 text-muted hover:bg-hover" onClick={onClose} aria-label="Close">
            <X className="size-4" />
          </button>
        </div>
        <div className="min-h-0 flex-1 overflow-y-auto px-6 py-2 text-[13.5px]">{children}</div>
        {footer && <div className="flex items-center justify-end gap-2 px-6 pb-5 pt-4">{footer}</div>}
      </m.div>
    </m.div>
  );
}

/** Actions for the current selection, floating above the page. */
export function SelectionBar({ open, children, actions }: { open: boolean; children: ReactNode; actions: ReactNode }) {
  return createPortal(
    <AnimatePresence>
      {open && (
        <m.div
          key="bar"
          className="overlay fixed bottom-5 left-[276px] right-8 z-30 mx-auto flex max-w-[1100px] items-center justify-between gap-4 rounded-full border border-line py-2.5 pl-6 pr-2.5"
          initial={{ y: 28, opacity: 0 }}
          animate={{ y: 0, opacity: 1 }}
          exit={{ y: 28, opacity: 0 }}
        >
          <div className="flex min-w-0 flex-wrap items-center gap-2 text-[13px]">{children}</div>
          <div className="flex shrink-0 gap-2">{actions}</div>
        </m.div>
      )}
    </AnimatePresence>,
    document.body,
  );
}

/** Opens and closes its content with a height animation. */
export function Collapse({ open, children }: { open: boolean; children: ReactNode }) {
  return (
    <AnimatePresence initial={false}>
      {open && (
        <m.div
          key="body"
          className="overflow-hidden"
          initial={{ height: 0, opacity: 0 }}
          animate={{ height: "auto", opacity: 1 }}
          exit={{ height: 0, opacity: 0 }}
          transition={{ duration: 0.24, ease: [0.2, 0.8, 0.2, 1] }}
        >
          {children}
        </m.div>
      )}
    </AnimatePresence>
  );
}

export function Stat({ label, value, sub, tone }: { label: string; value: string; sub: string; tone?: "ok" | "warn" | "danger" }) {
  const color = tone === "ok" ? "text-ok" : tone === "warn" ? "text-warn" : tone === "danger" ? "text-danger" : "";
  return (
    <Card>
      <div className="text-[12px] font-medium text-muted">{label}</div>
      <div className={cx("tabular mt-1 font-display text-[24px] font-semibold leading-tight", color)}>{value}</div>
      <div className="mt-0.5 text-[12px] text-muted">{sub}</div>
    </Card>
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
      className="h-9 w-64 rounded-full border border-line-strong bg-surface-2 px-4 text-[13px] outline-none transition-shadow placeholder:text-subtle focus:border-accent focus:ring-2 focus:ring-accent-soft"
    />
  );
}

export function TextInput(props: React.InputHTMLAttributes<HTMLInputElement>) {
  return (
    <input
      {...props}
      className={cx(
        "h-9 w-full rounded-full border border-line-strong bg-surface-2 px-4 text-[13px] outline-none transition-shadow placeholder:text-subtle focus:border-accent focus:ring-2 focus:ring-accent-soft",
        props.className,
      )}
    />
  );
}
