import { useEffect, useRef, useSyncExternalStore } from "react";
import { X } from "lucide-react";

export type Tone = "good" | "warn" | "bad" | "neutral";

interface Notice {
  id: number;
  tone: Tone;
  title: string;
  detail?: string;
  action?: { label: string; run: () => void };
}

let notices: Notice[] = [];
let last = 0;
const listeners = new Set<() => void>();

function change(next: Notice[]) {
  notices = next;
  listeners.forEach((listener) => listener());
}

const drop = (id: number) => change(notices.filter((notice) => notice.id !== id));

/** Say what became of something. A failure stays until someone closes it. */
export function tell(tone: Tone, title: string, detail?: string, action?: Notice["action"]): void {
  const id = (last += 1);
  change([...notices, { id, tone, title, detail, action }].slice(-4));
  if (tone !== "bad") setTimeout(() => drop(id), detail || action ? 9_000 : 5_000);
}

export const messageOf = (cause: unknown) => (cause instanceof Error ? cause.message : "Something went wrong.");

/** The notices, over everything else, also over an open dialog. */
export function Notices() {
  const shown = useSyncExternalStore((listener) => { listeners.add(listener); return () => listeners.delete(listener); }, () => notices);
  const box = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const area = box.current;
    if (!area?.showPopover) return;
    if (area.matches(":popover-open")) area.hidePopover();
    if (shown.length) area.showPopover();
  }, [shown]);
  return (
    <div aria-live="polite" className="notices comb-tones" popover="manual" ref={box}>
      {shown.map((notice) => (
        <div className="comb-notice" data-tone={notice.tone} key={notice.id} role={notice.tone === "bad" ? "alert" : undefined}>
          <span><b>{notice.title}</b>{notice.detail ? <small>{notice.detail}</small> : null}</span>
          {notice.action ? <button className="comb-button" data-small onClick={() => { notice.action?.run(); drop(notice.id); }} type="button">{notice.action.label}</button> : null}
          <button aria-label="Close this message" className="comb-icon-button" onClick={() => drop(notice.id)} type="button"><X size={16} /></button>
        </div>
      ))}
    </div>
  );
}
