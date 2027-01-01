import { useState } from "react";
import { OctagonPause } from "lucide-react";
import { Dialog } from "@patchhivehq/ui";
import { productAddress, suiteProduct } from "@patchhivehq/ui/suite-products";

import { pauseTarget, resumeTarget, type PauseTarget } from "@/lib/control-plane";
import { messageOf, tell } from "./notices";
import { remember } from "./session-log";

/** What a pause is about, in words. */
export function targetName(target: PauseTarget): string {
  switch (target.scope) {
    case "suite": return "the whole suite";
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
      remember({ kind: "destructive", title: `Paused new work for ${name}`, detail: reason.trim() || undefined });
      tell("warn", `New work is paused for ${name}`, "Runs that already started continue.");
      onDone();
    } catch (cause) {
      setProblem(messageOf(cause));
      setBusy(false);
    }
  }
  return (
    <Dialog onClose={onClose} title={target.scope === "suite" ? "Pause new work for the whole suite?" : `Pause new work for ${name}?`}>
      <p>This pauses new work. It is not an emergency stop.</p>
      <dl className="comb-terms">
        <div><dt>Stops now</dt><dd>{target.scope === "mandate" ? "New searches, work and pull request slots of this mandate. An action that is already approved can still be sent." : `New dispatches from HiveCore, including approved ones, and new pull request slots for ${name}.`}</dd></div>
        <div><dt>Keeps going</dt><dd>Runs that already started, and runs that someone starts on a specialist's own page. Without a new slot RepoReaper cannot open a pull request, but one that already has its slot still can.</dd></div>
        <div><dt>Cannot be undone</dt><dd>Anything already sent to GitHub or spent on AI. To cancel one running hunt, use Stop in <a href={productAddress("repo-reaper")}>RepoReaper</a>. To cancel all of them and block publication, use the emergency stop.</dd></div>
      </dl>
      <label className="comb-field"><span>Reason (optional)</span><input className="comb-input" onChange={(event) => setReason(event.target.value)} value={reason} /></label>
      {problem ? <p className="comb-notice" data-tone="bad" role="alert">{problem}</p> : null}
      <div className="comb-actions">
        <button className="comb-button" data-danger disabled={busy} onClick={pause} type="button"><OctagonPause aria-hidden="true" size={16} />{busy ? "Pausing…" : "Pause new work"}</button>
        <button className="comb-button" onClick={onClose} type="button">Cancel</button>
      </div>
    </Dialog>
  );
}
