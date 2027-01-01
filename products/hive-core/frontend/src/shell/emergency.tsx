// The emergency stop: what it does, asked before it is placed, and the notice while it is on.
// Its live state is in Controls.
import { useState } from "react";
import { OctagonX } from "lucide-react";
import { Dialog } from "@patchhivehq/ui";

import { endEmergencyStop, engageEmergencyStop, openPoints } from "@/lib/emergency-stop";
import { messageOf, tell } from "./notices";
import { remember } from "./session-log";

export const STOP_ADDRESS = "/control/#controls";

export function StopNotice({ reason }: { reason: string }) {
  return <div className="comb-notice notice-action" data-tone="bad" role="status"><span><b>The emergency stop is on.</b> {reason}</span><a className="comb-button" data-small href={STOP_ADDRESS}>Show its state</a></div>;
}

export function EmergencyDialog({ onClose, onDone }: { onClose: () => void; onDone: () => void }) {
  const [reason, setReason] = useState("");
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState("");
  async function engage() {
    setBusy(true);
    setProblem("");
    try {
      const status = await engageEmergencyStop(reason.trim());
      remember({ kind: "destructive", title: "Started the emergency stop", detail: reason.trim() || undefined });
      const open = openPoints(status);
      tell(open.length ? "warn" : "good", "The emergency stop is on", open.length ? `${open.join(". ")}.` : "Every product confirmed it, and nothing is left running that it can cancel.");
      onDone();
    } catch (cause) {
      setProblem(`${messageOf(cause)} It is not known whether the stop is on. Try again, a second request does no harm.`);
      setBusy(false);
    }
  }
  return (
    <Dialog onClose={onClose} title="Start an emergency stop?">
      <p>This cancels running operations where it can, and blocks publication to GitHub for the whole suite. To let running work finish, pause new work instead.</p>
      <dl className="comb-terms">
        <div><dt>Cancelled</dt><dd>Running hunts and follow-ups in RepoReaper, before their next step. They do not restart by themselves.</dd></div>
        <div><dt>Blocked</dt><dd>New dispatches and RepoReaper runs, also those started on its own page. New pull requests, pushes, comments and checks from any product. RepoReaper may still correct its own comments to say that a run was cancelled.</dd></div>
        <div><dt>Cannot be cancelled</dt><dd>Jobs in TrustGate, MergeKeeper and ReviewBee, and in the products that only read. They finish, but publish nothing.</dd></div>
        <div><dt>Cannot be undone</dt><dd>Anything already on GitHub or spent on AI. A publication that has already started may still complete, and is listed as such.</dd></div>
        <div><dt>Afterwards</dt><dd>The stop stays on until you end it in Controls. New work then stays paused until you resume it.</dd></div>
      </dl>
      <label className="comb-field"><span>Reason (optional)</span><input className="comb-input" maxLength={250} onChange={(event) => setReason(event.target.value)} value={reason} /></label>
      {problem ? <p className="comb-notice" data-tone="bad" role="alert">{problem}</p> : null}
      <div className="comb-actions">
        <button className="comb-button" data-alarm disabled={busy} onClick={engage} type="button"><OctagonX aria-hidden="true" size={16} />{busy ? "Stopping…" : "Start the emergency stop"}</button>
        <button className="comb-button" onClick={onClose} type="button">Cancel</button>
      </div>
    </Dialog>
  );
}

export function EndDialog({ id, onClose, onDone, open }: { id: string; onClose: () => void; onDone: () => void; open: string[] }) {
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState("");
  async function end() {
    setBusy(true);
    try {
      await endEmergencyStop(id);
      remember({ kind: "action", title: "Ended the emergency stop" });
      tell("warn", "The emergency stop has ended", "New work is still paused. Resume it when you are ready.");
      onDone();
    } catch (cause) {
      setProblem(messageOf(cause));
      setBusy(false);
    }
  }
  return (
    <Dialog onClose={onClose} title="End the emergency stop?">
      <p>Products can publish to GitHub again, and RepoReaper accepts runs started on its own page. Operations that could not be cancelled may publish if they are still running.</p>
      <p>New work from HiveCore stays paused until you resume it. Cancelled operations do not restart.</p>
      {open.length ? <div className="comb-notice" data-tone="warn"><b>Still open</b><ul>{open.map((point) => <li key={point}>{point}</li>)}</ul></div> : null}
      {problem ? <p className="comb-notice" data-tone="bad" role="alert">{problem}</p> : null}
      <div className="comb-actions">
        <button className="comb-button" data-danger disabled={busy} onClick={end} type="button">{busy ? "Ending…" : "End the emergency stop"}</button>
        <button className="comb-button" data-autofocus onClick={onClose} type="button">Keep it on</button>
      </div>
    </Dialog>
  );
}
