// What someone did in this browser tab. It is not the server's record, and every page that
// shows it says so. It lasts until the tab closes or someone signs out.
import { useSyncExternalStore } from "react";

export type ActKind = "info" | "action" | "destructive" | "ai";

export interface Act {
  id: string;
  at: number;
  kind: ActKind;
  title: string;
  detail?: string;
  diff?: { before: string; after: string };
}

const KEY = "hivecore.session";
const MOST = 50;

function read(): Act[] {
  try {
    const saved = JSON.parse(window.sessionStorage.getItem(KEY) ?? "[]");
    return Array.isArray(saved) ? saved : [];
  } catch {
    return [];
  }
}

let acts: Act[] | null = null;
const listeners = new Set<() => void>();
const current = () => (acts ??= read());

function keep(next: Act[]) {
  acts = next;
  try {
    window.sessionStorage.setItem(KEY, JSON.stringify(next));
  } catch {
    // It then lasts only until the page closes.
  }
  listeners.forEach((listener) => listener());
}

export function remember(act: Omit<Act, "id" | "at">): void {
  keep([{ id: crypto.getRandomValues(new Uint32Array(1))[0].toString(36), at: Date.now(), ...act }, ...current()].slice(0, MOST));
}

export const forgetActs = () => keep([]);

export function useSessionLog(): Act[] {
  return useSyncExternalStore((listener) => { listeners.add(listener); return () => listeners.delete(listener); }, current);
}
