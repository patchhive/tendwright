import { useSyncExternalStore } from "react";
import { ArrowRight, X } from "lucide-react";
import { IN_TENDWRIGHT } from "@patchhivehq/ui/tendwright";

import { go } from "./address";

const STEPS = [
  { href: "/#home", title: "Command deck", text: "One cell for each specialist, and the list of what needs attention. A cell moves only while that specialist is working." },
  { href: "/control/#approvals", title: "Approvals", text: "Risky actions wait for your approval. Each approval covers one exact action, once." },
  { href: "/control/#runs", title: "Runs", text: "Every run of every specialist, newest first. Open one for its full record." },
  { href: "/control/#incidents", title: "Incidents", text: "A streak of failed runs opens one, and the next success closes it. A runbook runs read-only checks against a specialist." },
  { href: "/control/#registry", title: "Fleet", text: "Availability, capabilities and the dependency map." },
  { href: "/control/#audit", title: "Change log", text: "Events that the server recorded. Your own actions in this tab are listed separately, because they are not saved." },
].filter((stop) => IN_TENDWRIGHT || stop.href !== "/#home");
const KEY = "hivecore.tour.step";

// The step is kept in the tab, because the command deck is a page of its own.
function read(): number {
  try {
    const step = Number(window.sessionStorage.getItem(KEY) ?? "-1");
    return Number.isInteger(step) && step < STEPS.length ? step : -1;
  } catch {
    return -1;
  }
}

let step: number | null = null;
const listeners = new Set<() => void>();

function show(next: number) {
  step = next;
  try {
    if (next < 0) window.sessionStorage.removeItem(KEY);
    else window.sessionStorage.setItem(KEY, String(next));
  } catch {
    // The tour then ends with this page.
  }
  listeners.forEach((listener) => listener());
  if (next >= 0) go(STEPS[next].href);
}

export const startTour = () => show(0);

export function Tour() {
  const now = useSyncExternalStore((listener) => { listeners.add(listener); return () => listeners.delete(listener); }, () => (step ??= read()));
  const here = STEPS[now];
  if (!here) return null;
  const last = now === STEPS.length - 1;
  return (
    <aside aria-label="Tour" aria-live="polite" className="tour comb-tones">
      <div><small>Step {now + 1} of {STEPS.length}</small><button aria-label="End the tour" className="comb-icon-button" onClick={() => show(-1)} type="button"><X size={16} /></button></div>
      <h2>{here.title}</h2>
      <p>{here.text}</p>
      <div className="comb-actions">
        {now ? <button className="comb-button" data-small onClick={() => show(now - 1)} type="button">Back</button> : null}
        <button className="comb-button" data-main data-small onClick={() => show(last ? -1 : now + 1)} type="button">{last ? "Done" : "Next"}{last ? null : <ArrowRight aria-hidden="true" size={14} />}</button>
      </div>
    </aside>
  );
}
