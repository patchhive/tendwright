import { useCallback, useEffect, useRef, useState, type ReactNode } from "react";
import { Hero } from "@patchhivehq/ui";
import { ProductIcon } from "@patchhivehq/ui/honeycomb";
import { suiteProduct } from "@patchhivehq/ui/suite-products";

import { messageOf } from "@/shell/notices";
import { useShell } from "@/shell/shell";

export { age } from "@patchhivehq/ui";

const CORE = suiteProduct("hive-core");

export const count = (value: number, one: string, many = `${one}s`) => `${value} ${value === 1 ? one : many}`;
export const nameOf = (slug: string) => suiteProduct(slug)?.name ?? slug;
export const words = (name: string) => name.replaceAll("_", " ");
export const when = (value: string | null | undefined) => {
  const time = value ? new Date(value) : null;
  return time && !Number.isNaN(time.getTime()) ? time.toLocaleString([], { dateStyle: "medium", timeStyle: "short" }) : "at an unknown time";
};

/** The top of a section. Its headline answers the section's question. */
export function Head({ actions, children, label, title }: { actions?: ReactNode; children?: ReactNode; label: string; title: ReactNode }) {
  return <Hero actions={actions} compact icon={(props: { size: number }) => <ProductIcon product={CORE} {...props} />} label={`HiveCore / ${label}`} title={title}>{children}</Hero>;
}

export function ProductMark({ slug }: { slug: string }) {
  return <ProductIcon product={suiteProduct(slug) ?? CORE} size={20} />;
}

export interface Read<T> {
  /** The last answer. It stays when a later read fails, and `problem` then says so. */
  data: T | null;
  problem: string;
  refresh: () => Promise<void>;
  set: (next: T) => void;
}

/** Read something now, again every `every` milliseconds, and when the page is refreshed. */
export function useRead<T>(read: (signal: AbortSignal) => Promise<T>, every = 10_000): Read<T> {
  const [state, setState] = useState<{ data: T | null; problem: string }>({ data: null, problem: "" });
  const reader = useRef(read);
  reader.current = read;
  const call = useRef<AbortController | null>(null);

  const refresh = useCallback(async () => {
    call.current?.abort();
    const mine = new AbortController();
    call.current = mine;
    try {
      const data = await reader.current(mine.signal);
      if (!mine.signal.aborted) setState({ data, problem: "" });
    } catch (cause) {
      if (!mine.signal.aborted) setState(({ data }) => ({ data, problem: messageOf(cause) }));
    }
  }, []);

  const turn = useTurn();
  useEffect(() => {
    void refresh();
    const timer = setInterval(() => { if (!document.hidden) void refresh(); }, every);
    return () => { clearInterval(timer); call.current?.abort(); };
  }, [every, refresh, turn]);

  const set = useCallback((data: T) => { call.current?.abort(); setState({ data, problem: "" }); }, []);
  return { ...state, refresh, set };
}

let turn = 0;
const waiting = new Set<(turn: number) => void>();

/** Every read on the page starts again. */
export function readAgain(): void {
  turn += 1;
  waiting.forEach((listener) => listener(turn));
}

function useTurn(): number {
  const [now, setNow] = useState(turn);
  useEffect(() => { waiting.add(setNow); return () => { waiting.delete(setNow); }; }, []);
  return now;
}

/** Says when a list could not be read, and whether what is shown is an older answer. */
export function ReadNote({ of, read }: { of: string; read: Pick<Read<unknown>, "data" | "problem"> }) {
  if (read.problem) return <p className="comb-notice" data-tone="bad" role="alert"><b>{of} could not be read{read.data ? " just now. What you see is the last answer" : ""}.</b> {read.problem}</p>;
  return read.data ? null : <p className="comb-fine" role="status">Reading…</p>;
}

/** The whole record, for someone who wants to check it. */
export function Evidence({ children, label = "The whole record", value }: { children?: ReactNode; label?: string; value: unknown }) {
  return <details className="comb-more-checks"><summary>{label}</summary>{children}<pre className="comb-pre" tabIndex={0}>{typeof value === "string" ? value : JSON.stringify(value, null, 2)}</pre></details>;
}

export function useRefresh(): () => void {
  return useShell().refresh;
}
