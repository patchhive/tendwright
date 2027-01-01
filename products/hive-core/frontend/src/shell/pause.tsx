import { useState } from "react";
import { OctagonPause } from "lucide-react";
import { Dialog } from "@patchhivehq/ui";
import { suiteProduct } from "@patchhivehq/ui/suite-products";

import { pauseTarget, resumeTarget, type PauseTarget } from "@/lib/control-plane";
import { messageOf, tell } from "./notices";
import { remember } from "./session-log";

/** What a pause is about, in words. */
export function targetName(target: PauseTarget): string {
  switch (target.scope) {
    case "suite": return "all work";
    case "product": return suiteProduct(target.product_slug)?.name ?? target.product_slug;
    case "repository": return target.repository;
    case "mandate": return `mandate ${target.mandate_id}`;
  }
}

export async function resumeWork(target: PauseTarget, done: () => void): Promise<void> {
  try {
    await resumeTarget(target);
    remember({ kind: "action", title: `Resumed ${targetName(target)}` });
    tell("good", `Resumed ${targetName(target)}`);
    done();
  } catch (cause) {
    tell("bad", `Could not resume ${targetName(target)}`, messageOf(cause));
  }
}

export function PauseDialog({ onClose, onDone, target }: { onClose: () => void; onDone: () => void; target: PauseTarget }) {
  const [reason, setReason] = useState("");
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState("");
  const name = targetName(target);
  async function pause() {
    setBusy(true);
    try {
      await pauseTarget(target, reason.trim() || "Paused by the operator from HiveCore.");
      remember({ kind: "destructive", title: `Paused ${name}`, detail: reason.trim() || undefined });
      tell("warn", `Paused ${name}`, "Nothing new starts until you resume it.");
      onDone();
    } catch (cause) {
      setProblem(messageOf(cause));
      setBusy(false);
    }
  }
  return (
    <Dialog onClose={onClose} title={`Pause ${name}?`}>
      <p>{target.scope === "suite" ? "HiveCore starts nothing new until you resume. Reading and looking around still work." : "HiveCore starts nothing new for it until you resume. Work that already runs ends by itself."}</p>
      <label className="comb-field"><span>Reason (optional)</span><input className="comb-input" onChange={(event) => setReason(event.target.value)} value={reason} /></label>
      {problem ? <p className="comb-notice" data-tone="bad" role="alert">{problem}</p> : null}
      <div className="comb-actions">
        <button className="comb-button" data-danger disabled={busy} onClick={pause} type="button"><OctagonPause aria-hidden="true" size={16} />{busy ? "Pausing…" : `Pause ${name}`}</button>
        <button className="comb-button" onClick={onClose} type="button">Keep working</button>
      </div>
    </Dialog>
  );
}
