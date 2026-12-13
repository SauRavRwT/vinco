import { useCallback, useEffect, useRef, useState } from "react";
import { errorText } from "./api";
import { useApp } from "./app-context";

/** Fastest refresh in low-resource mode. */
export const LOW_RESOURCE_INTERVAL = 5000;

/** Load data once (and on demand via `reload`). */
export function useAsync<T>(fn: () => Promise<T>, deps: unknown[] = []) {
  const [data, setData] = useState<T | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [loading, setLoading] = useState(true);
  const fnRef = useRef(fn);
  fnRef.current = fn;

  const reload = useCallback(async () => {
    setLoading(true);
    try {
      const v = await fnRef.current();
      setData(v);
      setError(null);
      return v;
    } catch (e) {
      setError(errorText(e));
      return null;
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    void reload();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, deps);

  return { data, setData, error, loading, reload };
}

/** Poll a function every `intervalMs` while the document is visible. */
export function usePolling<T>(fn: () => Promise<T>, wantedMs: number, onData?: (v: T) => void) {
  const { low } = useApp();
  const intervalMs = low ? Math.max(LOW_RESOURCE_INTERVAL, wantedMs) : wantedMs;
  const [data, setData] = useState<T | null>(null);
  const [error, setError] = useState<string | null>(null);
  const fnRef = useRef(fn);
  const cbRef = useRef(onData);
  fnRef.current = fn;
  cbRef.current = onData;

  useEffect(() => {
    let alive = true;
    let timer: number | undefined;
    const tick = async () => {
      if (document.visibilityState === "visible") {
        try {
          const v = await fnRef.current();
          if (!alive) return;
          setData(v);
          setError(null);
          cbRef.current?.(v);
        } catch (e) {
          if (alive) setError(errorText(e));
        }
      }
      if (alive) timer = window.setTimeout(tick, intervalMs);
    };
    // Refresh at once when the window comes back instead of showing old numbers.
    const onVisible = () => {
      if (document.visibilityState !== "visible" || !alive) return;
      window.clearTimeout(timer);
      void tick();
    };
    document.addEventListener("visibilitychange", onVisible);
    void tick();
    return () => {
      alive = false;
      document.removeEventListener("visibilitychange", onVisible);
      if (timer) window.clearTimeout(timer);
    };
  }, [intervalMs]);

  return { data, error };
}
