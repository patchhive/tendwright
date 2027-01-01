// What awaits approval. An approval is for one exact action, and it works once.
import { useState } from "react";
import { Ban, Check, RotateCcw, Zap } from "lucide-react";
import { Dialog, EmptyNote, Facts, MoreList, Panel, PanelTabs, Row, State } from "@patchhivehq/ui";
import { inRepository } from "@patchhivehq/ui/repository-choice";

import { approvalBadge, denyApproval, describeDispatch, dispatchApproved, fetchApprovals, grantApproval, revokeApproval, type ApprovalRecord } from "@/lib/approvals";
import { effectWords } from "@/shell/dispatch";
import { messageOf, tell } from "@/shell/notices";
import { remember } from "@/shell/session-log";
import { Evidence, Head, ProductMark, ReadNote, age, count, nameOf, useRead, useRefresh, when } from "./parts";

const TONES = { ok: "good", warn: "warn", crit: "bad" } as const;
const LIFE = { pending: "warn", granted: "run", consuming: "run", denied: "bad", revoked: "bad", expired: "neutral", unknown: "bad" } as Record<string, string>;
const LABELS = { pending: "awaiting approval", granted: "approved, not sent", consuming: "sending" } as Record<string, string>;

/** What an approval cannot take back. */
const UNDO: Record<string, string> = {
  read_only: "Nothing is changed.", writes_local_state: "Nothing outside Tendwright is changed.",
  writes_external_state: "Once it is sent, HiveCore cannot undo it.", mutates_repository: "Once it is sent, HiveCore cannot undo it. A pull request can still be closed on GitHub.",
};

const isOpen = (approval: ApprovalRecord) => ["pending", "granted", "consuming"].includes(approval.lifecycle.state);

function Badge({ approval }: { approval: ApprovalRecord }) {
  const badge = approvalBadge(approval.lifecycle);
  return <State tone={badge.tone ? TONES[badge.tone] : LIFE[approval.lifecycle.state]}>{LABELS[approval.lifecycle.state] ?? badge.label}</State>;
}

const originOf = ({ subject: { origin } }: ApprovalRecord) => (origin.origin === "suite_run" ? `Suite run ${origin.run_id}` : "An operator");

/** The input as a short list. Anything nested is shown as it is, so nothing is left out. */
function Input({ value }: { value: unknown }) {
  const entries = value && typeof value === "object" && !Array.isArray(value) ? Object.entries(value) : [];
  if (!entries.length) return <p className="comb-fine">No input is sent, so the specialist's own defaults apply.</p>;
  return <dl className="ticket-input">{entries.map(([key, item]) => <div key={key}><dt>{key}</dt><dd>{typeof item === "object" && item !== null ? JSON.stringify(item) : String(item)}</dd></div>)}</dl>;
}

function Detail({ approval }: { approval: ApprovalRecord }) {
  const { subject } = approval;
  return (
    <>
      <Facts facts={[["Run", subject.run_id ?? "A new one"], ["Token scopes", subject.required_scopes.join(", ") || "None"]]} />
      <Evidence label="Exact request" value={approval.dispatch} />
      <Evidence label="State" value={approval.lifecycle} />
      {approval.history.length ? <ol className="comb-evidence">{approval.history.map((event) => <li key={event.id}><b>{event.event.replaceAll("_", " ")}</b>, {when(event.created_at)}{event.reason ? <p>{event.reason}</p> : null}</li>)}</ol> : null}
      <p className="comb-fine comb-path">Approval {approval.id}, input {subject.input_hash.slice(0, 12)}</p>
    </>
  );
}

function Ticket({ approval, onDone }: { approval: ApprovalRecord; onDone: () => void }) {
  const [refusing, setRefusing] = useState(false);
  const [reason, setReason] = useState("");
  const [busy, setBusy] = useState(false);
  const { subject, lifecycle } = approval;
  const pending = lifecycle.state === "pending";

  async function act(action: "grant" | "deny" | "revoke" | "dispatch") {
    setBusy(true);
    const about = `${nameOf(subject.product)}, ${subject.action_label}`;
    try {
      if (action === "dispatch") {
        const { tone, title, detail } = describeDispatch(await dispatchApproved(approval.id));
        tell(TONES[tone], title, detail ?? about);
        remember({ kind: "action", title, detail: about });
      } else {
        await { grant: () => grantApproval(approval.id), deny: () => denyApproval(approval.id, reason.trim()), revoke: () => revokeApproval(approval.id, reason.trim()) }[action]();
        const title = { grant: "Approved once", deny: "Denied", revoke: "Approval revoked" }[action];
        tell(action === "grant" ? "good" : "neutral", title, action === "grant" ? `${about}. It is sent when you choose Send now.` : about);
        remember({ kind: action === "grant" ? "action" : "destructive", title, detail: reason.trim() ? `${about}. ${reason.trim()}` : about });
      }
    } catch (cause) {
      tell("bad", "HiveCore did not do that", messageOf(cause));
    } finally {
      setBusy(false);
      onDone();
    }
  }

  return (
    <article className="ticket" data-product={subject.product}>
      <header><span className="comb-row-mark"><ProductMark slug={subject.product} /></span><div><h3>{subject.action_label}</h3><p>{[nameOf(subject.product), subject.repository, `requested ${age(approval.created_at)}`].filter(Boolean).join(", ")}</p></div><Badge approval={approval} /></header>
      <p className="ticket-effect" data-tone={subject.effect.kind === "read_only" ? "good" : subject.effect.kind === "writes_local_state" ? "neutral" : "warn"}>{effectWords(subject)}. {UNDO[subject.effect.kind]}</p>
      <Facts facts={[["Target", subject.repository ?? "As named in the input"], ["Requested by", originOf(approval)], ["Expires", "expires_at" in lifecycle ? when(lifecycle.expires_at) : "Does not expire"], ["Authority", "This exact request, once"]]} />
      <Input value={approval.dispatch.payload} />
      {lifecycle.state === "consuming" ? null : refusing ? (
        <form className="ticket-no" onSubmit={(event) => { event.preventDefault(); void act(pending ? "deny" : "revoke"); }}>
          <label className="comb-field"><span>Reason</span><input autoFocus className="comb-input" onChange={(event) => setReason(event.target.value)} placeholder="Kept with the record" value={reason} /></label>
          <div className="comb-actions"><button className="comb-button" data-danger data-small disabled={busy || !reason.trim()} type="submit">{pending ? "Deny" : "Revoke"}</button><button className="comb-button" data-small onClick={() => setRefusing(false)} type="button">Back</button></div>
        </form>
      ) : (
        <div className="comb-actions">
          <button className="comb-button" data-main data-small disabled={busy} onClick={() => void act(pending ? "grant" : "dispatch")} type="button">{pending ? <Check aria-hidden="true" size={15} /> : <Zap aria-hidden="true" size={15} />}{pending ? "Approve once" : "Send now"}</button>
          <button className="comb-button" data-small disabled={busy} onClick={() => setRefusing(true)} type="button">{pending ? <Ban aria-hidden="true" size={15} /> : <RotateCcw aria-hidden="true" size={15} />}{pending ? "Deny" : "Revoke"}</button>
        </div>
      )}
      <details className="comb-more-checks"><summary>Details and history</summary><Detail approval={approval} /></details>
    </article>
  );
}

export function Approvals({ repository }: { repository: string }) {
  const read = useRead(fetchApprovals);
  const refresh = useRefresh();
  const [tab, setTab] = useState("open");
  const [shown, setShown] = useState("");
  const done = () => { void read.refresh(); refresh(); };
  const mine = (read.data ?? []).filter((approval) => inRepository(approval.subject.repository, repository));
  const open = mine.filter(isOpen).sort((left, right) => Number(right.lifecycle.state === "granted") - Number(left.lifecycle.state === "granted"));
  const past = mine.filter((approval) => !isOpen(approval));
  const pending = open.filter((approval) => approval.lifecycle.state === "pending").length;
  const granted = open.filter((approval) => approval.lifecycle.state === "granted").length;
  const title = !read.data ? "Approvals" : pending ? `${count(pending, "action requires", "actions require")} approval` : granted ? `${count(granted, "approved action is", "approved actions are")} ready to send` : "Nothing is awaiting approval";
  const selected = mine.find((approval) => approval.id === shown);
  return (
    <>
      <Head label="Approvals" title={title}>An approval covers one exact action, once. If the input, target or effect changes, HiveCore asks again.</Head>
      <ReadNote of="Approvals" read={read} />
      {read.data ? (
        <Panel>
          <div className="lists-head"><PanelTabs active={tab} label="Approvals" onChange={setTab} tabs={[{ id: "open", label: "Open", count: open.length }, { id: "past", label: "Decided", count: past.length }]} /></div>
          {tab === "open" ? (open.length ? <div className="tickets">{open.map((approval) => <Ticket approval={approval} key={approval.id} onDone={done} />)}</div> : <EmptyNote>{repository ? `Nothing about ${repository} is awaiting approval.` : "Actions that need your approval are listed here."}</EmptyNote>)
            : <MoreList empty="No approval has been decided yet." first={12} items={past} noun="approvals" renderItem={(approval: ApprovalRecord) => <Row data-product={approval.subject.product} detail={[nameOf(approval.subject.product), approval.subject.repository, age(approval.updated_at)].filter(Boolean).join(", ")} end={<Badge approval={approval} />} key={approval.id} mark={<ProductMark slug={approval.subject.product} />} onClick={() => setShown(approval.id)} title={approval.subject.action_label} />} />}
        </Panel>
      ) : null}
      {selected ? <Dialog onClose={() => setShown("")} title={`${nameOf(selected.subject.product)}: ${selected.subject.action_label}`}><div><Badge approval={selected} /></div><p>{effectWords(selected.subject)}.</p><Input value={selected.dispatch.payload} /><Detail approval={selected} /></Dialog> : null}
    </>
  );
}
