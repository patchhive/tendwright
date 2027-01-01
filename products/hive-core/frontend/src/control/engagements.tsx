// What maintainers wrote back. Their messages are evidence, and never commands.
import { useState } from "react";
import { CircleCheck, MessageSquareOff, Pause, Send, ShieldAlert, Wrench } from "lucide-react";
import { EmptyNote, MoreList, OutsideLink, Panel, PanelTabs, State } from "@patchhivehq/ui";
import { inRepository } from "@patchhivehq/ui/repository-choice";

import { decideEngagement, fetchEngagements, type EngagementDecision, type MaintainerEngagement } from "@/lib/engagements";
import { messageOf, tell } from "@/shell/notices";
import { remember } from "@/shell/session-log";
import { Head, ReadNote, age, count, useRead, useRefresh, when, words } from "./parts";

const TONES: Record<string, string> = { awaiting_operator: "warn", no_response: "neutral", work_proposed: "run", paused: "warn", quarantined: "bad", resolved: "good", unknown: "bad" };
const STATES: Record<string, string> = { awaiting_operator: "awaiting reply", no_response: "no reply needed", work_proposed: "work proposed", paused: "repository paused", quarantined: "quarantined", resolved: "resolved", unknown: "unknown" };
const TRUST: Record<string, [string, string]> = { trusted_maintainer: ["Maintainer", "good"], untrusted_participant: ["Not a maintainer", "warn"], unknown: ["Role unknown", "neutral"] };

const isOpen = (item: MaintainerEngagement) => ["awaiting_operator", "paused", "quarantined"].includes(item.lifecycle.state);

/** Each choice, what it does, and what it needs. */
const CHOICES = [
  { id: "queue_reply", label: "Reply", icon: Send, what: "Creates an approval for this exact text, and posts it once approved.", needs: "pull_request" },
  { id: "queue_change", label: "Request a change", icon: Wrench, what: "Proposes a change to the pull request. It needs approval too.", needs: "pull_request" },
  { id: "no_response", label: "No reply needed", icon: MessageSquareOff, what: "Closes the message without an answer." },
  { id: "pause_repository", label: "Pause the repository", icon: Pause, what: "New work for it is paused until you resume it under Controls." },
  { id: "quarantine", label: "Quarantine", icon: ShieldAlert, what: "Isolates the message as suspicious. Nothing acts on it." },
  { id: "resolve", label: "Resolve", icon: CircleCheck, what: "Marks the conversation as finished." },
] as const;

function Answer({ item, onDone }: { item: MaintainerEngagement; onDone: () => void }) {
  const waiting = item.lifecycle.state === "awaiting_operator";
  const choices = CHOICES.filter((choice) => (waiting || choice.id === "resolve") && (!("needs" in choice) || choice.needs === item.artifact_kind));
  const [chosen, setChosen] = useState<string>(choices[0].id);
  const [reason, setReason] = useState("");
  const [reply, setReply] = useState("");
  const [busy, setBusy] = useState(false);
  const choice = choices.find(({ id }) => id === chosen) ?? choices[0];
  const replies = choice.id === "queue_reply";
  async function decide() {
    setBusy(true);
    const decision: EngagementDecision = choice.id === "queue_reply" ? { decision: "queue_reply", body: reply, reason } : { decision: choice.id, reason };
    try {
      await decideEngagement(item.id, decision);
      tell("good", "Your decision is saved", `${choice.label}: ${item.repository} #${item.artifact_number}`);
      remember({ kind: choice.id === "pause_repository" || choice.id === "quarantine" ? "destructive" : "action", title: choice.label, detail: `${item.repository} #${item.artifact_number}. ${reason}` });
    } catch (cause) {
      tell("bad", "Your decision was not saved", messageOf(cause));
    } finally {
      setBusy(false);
      onDone();
    }
  }
  return (
    <form className="answer" onSubmit={(event) => { event.preventDefault(); void decide(); }}>
      <div aria-label="What to do" className="comb-inline" role="group">{choices.map(({ id, icon: Icon, label }) => <button aria-pressed={id === choice.id} className="comb-button" data-small key={id} onClick={() => setChosen(id)} type="button"><Icon aria-hidden="true" size={15} />{label}</button>)}</div>
      <p className="comb-fine">{choice.what}</p>
      {replies ? <label className="comb-field"><span>Your reply, exactly as it will be posted</span><textarea className="comb-input" onChange={(event) => setReply(event.target.value)} rows={4} value={reply} /></label> : null}
      <label className="comb-field"><span>Reason</span><input className="comb-input" onChange={(event) => setReason(event.target.value)} placeholder="Kept with the record" value={reason} /></label>
      <div><button className="comb-button" data-main data-small disabled={busy || !reason.trim() || (replies && !reply.trim())} type="submit">{busy ? "Saving…" : choice.label}</button></div>
    </form>
  );
}

function Letter({ item, onDone }: { item: MaintainerEngagement; onDone: () => void }) {
  const [trust, tone] = TRUST[item.trust] ?? TRUST.unknown;
  const { lifecycle } = item;
  const why = "reason" in lifecycle ? lifecycle.reason : "";
  return (
    <article className="letter" data-product={item.owner_product}>
      <header><div><h3>@{item.author_login} on {item.repository} #{item.artifact_number}</h3><p>{[item.artifact_kind === "pull_request" ? "Pull request" : "Issue", words(item.event_name), item.author_association.toLowerCase(), age(item.received_at)].filter(Boolean).join(", ")}</p></div><State tone={TONES[lifecycle.state]}>{STATES[lifecycle.state] ?? lifecycle.state}</State></header>
      <blockquote>{item.body || "The message is empty."}</blockquote>
      <p className="letter-marks"><span className="comb-pill" data-tone={tone}>{trust}</span><span className="comb-pill" data-tone="neutral">Intent: {words(item.intent)}</span><OutsideLink href={item.artifact_url}>Open on GitHub</OutsideLink></p>
      {lifecycle.state === "work_proposed" ? <p className="comb-fine">Became <a href="/control/#ledger">work {lifecycle.work_item_id}</a>, {when(lifecycle.proposed_at)}.</p> : why && lifecycle.state !== "awaiting_operator" ? <p className="comb-fine">{why}</p> : null}
      {isOpen(item) ? <Answer item={item} key={lifecycle.state} onDone={onDone} /> : null}
    </article>
  );
}

export function Engagements({ repository }: { repository: string }) {
  const read = useRead(fetchEngagements);
  const refresh = useRefresh();
  const [tab, setTab] = useState("open");
  const mine = (read.data ?? []).filter((item) => inRepository(item.repository, repository));
  const open = mine.filter(isOpen).sort((left, right) => Number(right.lifecycle.state === "awaiting_operator") - Number(left.lifecycle.state === "awaiting_operator"));
  const waiting = open.filter((item) => item.lifecycle.state === "awaiting_operator").length;
  const items = tab === "open" ? open : mine.filter((item) => !isOpen(item));
  const done = () => { void read.refresh(); refresh(); };
  return (
    <>
      <Head label="Engagements" title={!read.data ? "Engagements" : waiting ? `${count(waiting, "conversation awaits", "conversations await")} your reply` : "No conversation awaits a reply"}>Replies from people on issues and pull requests that a specialist opened. Their text is treated as evidence, never as a command.</Head>
      <ReadNote of="Messages" read={read} />
      {read.data ? (
        <Panel>
          <div className="lists-head"><PanelTabs active={tab} label="Messages" onChange={setTab} tabs={[{ id: "open", label: "Open", count: open.length }, { id: "settled", label: "Closed", count: mine.length - open.length }]} /></div>
          {items.length ? <div className="letters"><MoreList empty="" first={6} items={items} noun="messages" renderItem={(item: MaintainerEngagement) => <Letter item={item} key={item.id} onDone={done} />} resetKey={tab} /></div>
            : <EmptyNote>{tab === "settled" ? "No conversation has been closed yet." : "Messages arrive through the GitHub webhook of this server. Only signed ones are kept."}</EmptyNote>}
        </Panel>
      ) : null}
    </>
  );
}
