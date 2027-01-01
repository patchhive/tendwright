import { useEffect, useState } from "react";
import { Send } from "lucide-react";
import { Dialog, Facts, State } from "@patchhivehq/ui";

import { dispatchAction, fetchDispatchableActions, isMutatingAction, refusalReason, type DispatchOutcome, type DispatchableAction, type ProductActions } from "@/lib/dispatch";
import { messageOf } from "./notices";
import { remember } from "./session-log";

/** What an action changes, before someone sends it. */
export function effectWords(action: Pick<DispatchableAction, "effect">): string {
  switch (action.effect.kind) {
    case "read_only": return "Only reads";
    case "writes_local_state": return "Saves something in Tendwright";
    case "writes_external_state": return "Writes outside Tendwright, such as on GitHub";
    case "mutates_repository": return action.effect.opens_pull_request ? "Changes a repository and opens a pull request" : "Changes a repository";
  }
}

export function DispatchDialog({ onClose, onDone }: { onClose: () => void; onDone: () => void }) {
  const [catalog, setCatalog] = useState<ProductActions[] | null>(null);
  const [problem, setProblem] = useState("");
  const [chosen, setChosen] = useState("");
  const [body, setBody] = useState("{}");
  const [busy, setBusy] = useState(false);
  const [outcome, setOutcome] = useState<DispatchOutcome | null>(null);

  useEffect(() => {
    const call = new AbortController();
    fetchDispatchableActions(call.signal).then(setCatalog, (cause) => { if (!call.signal.aborted) setProblem(messageOf(cause)); });
    return () => call.abort();
  }, []);

  const [slug, id] = chosen.split("/");
  const product = catalog?.find((row) => row.productKey === slug);
  const action = product?.actions.find((item) => item.id === id);
  const refusal = action ? refusalReason(action) : null;

  async function send() {
    if (!product || !action || refusal) return;
    let input: unknown;
    try {
      input = JSON.parse(body.trim() || "{}");
    } catch {
      setProblem("What you send has to be valid JSON.");
      return;
    }
    setProblem("");
    setBusy(true);
    const result = await dispatchAction(product.productKey, action.id, input);
    setBusy(false);
    setOutcome(result);
    remember({ kind: result.ok ? "action" : "info", title: result.ok ? "Sent an action" : result.approvalRequired ? "Asked for approval" : "An action was not done", detail: `${product.productName}, ${action.label}. ${result.message}` });
    onDone();
  }

  return (
    <Dialog onClose={onClose} title="Send one action">
      <p>HiveCore sends it to the specialist for you. Only actions that a specialist offers right now are listed.</p>
      {catalog ? (
        <label className="comb-field"><span>Action</span>
          <select className="comb-input" onChange={(event) => { setChosen(event.target.value); setBody("{}"); setOutcome(null); setProblem(""); }} value={chosen}>
            <option value="">Choose one</option>
            {catalog.map((row) => <optgroup key={row.productKey} label={row.productName}>{row.actions.map((item) => <option key={item.id} value={`${row.productKey}/${item.id}`}>{item.label}{refusalReason(item) ? " (not possible here)" : ""}</option>)}</optgroup>)}
          </select>
        </label>
      ) : problem ? null : <p role="status">Asking the specialists what they offer…</p>}
      {action ? <>
        {action.description ? <p>{action.description}</p> : null}
        <Facts facts={[["What it changes", effectWords(action)], ["Your approval", action.approval === "operator_required" ? "Needed for each one" : "Not needed"], ["Starts a run", action.startsRun ? "Yes" : "No"], ["Address", `${action.method} ${action.path}`], ["Token scopes", action.requiredScopes.join(", ") || "None"], ["Credentials", action.credentialRequirements.join(", ") || "None"]]} />
        <label className="comb-field"><span>What to send (JSON)</span><textarea className="comb-input" onChange={(event) => setBody(event.target.value)} rows={5} spellCheck={false} value={body} /><small className="comb-fine">It goes out exactly as written. What you leave out gets the specialist's own default, and that is not always the careful choice.</small></label>
        {refusal ? <p className="comb-notice" data-tone="bad">{refusal}</p> : isMutatingAction(action) && action.effect.kind !== "writes_local_state" ? <p className="comb-notice" data-tone="warn">{effectWords(action)}. Check the target before you send it.</p> : null}
      </> : null}
      {problem ? <p className="comb-notice" data-tone="bad" role="alert">{problem}</p> : null}
      {outcome ? (
        <div className="comb-notice" data-tone={outcome.ok ? "good" : outcome.approvalRequired ? "warn" : "bad"} role="status">
          <State tone={outcome.ok ? "good" : outcome.approvalRequired ? "warn" : "bad"}>{outcome.status.replaceAll("_", " ")}{outcome.remoteStatus === null ? "" : `, HTTP ${outcome.remoteStatus}`}</State>
          <p>{outcome.message} {outcome.approvalRequired ? <a href="/control/#approvals" onClick={onClose}>Open approvals</a> : null}</p>
          {outcome.eventId || outcome.approvalId ? <p className="comb-path comb-fine">Recorded as {outcome.eventId || outcome.approvalId}</p> : null}
        </div>
      ) : null}
      <div className="comb-actions"><button className="comb-button" data-main disabled={!action || Boolean(refusal) || busy} onClick={send} type="button"><Send aria-hidden="true" size={15} />{busy ? "Sending…" : "Send it"}</button><button className="comb-button" onClick={onClose} type="button">Close</button></div>
    </Dialog>
  );
}
