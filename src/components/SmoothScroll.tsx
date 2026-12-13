import type Lenis from "lenis";
import { useEffect, useRef, type ReactNode } from "react";
import { useApp } from "../lib/app-context";

/**
 * The page's scroll area. Lenis smooths the mouse wheel and is only loaded when
 * animations are on; keyboard, touchpad and scroll bar always work natively.
 */
export function SmoothScroll({ children, className }: { children: ReactNode; className?: string }) {
  const { animate, page } = useApp();
  const wrapper = useRef<HTMLElement>(null);
  const content = useRef<HTMLDivElement>(null);
  const lenis = useRef<Lenis | null>(null);

  useEffect(() => {
    if (!animate) return;
    let cancelled = false;
    void import("lenis").then(({ default: Lenis }) => {
      if (cancelled || !wrapper.current || !content.current) return;
      // `autoRaf` stops its frame loop while nothing moves.
      lenis.current = new Lenis({ wrapper: wrapper.current, content: content.current, autoRaf: true, lerp: 0.14, allowNestedScroll: true });
    });
    return () => {
      cancelled = true;
      lenis.current?.destroy();
      lenis.current = null;
    };
  }, [animate]);

  useEffect(() => {
    if (lenis.current) lenis.current.scrollTo(0, { immediate: true, force: true });
    else wrapper.current?.scrollTo(0, 0);
  }, [page]);

  return (
    <main ref={wrapper} className={className}>
      <div ref={content}>{children}</div>
    </main>
  );
}
