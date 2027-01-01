import { useState } from "react";
import { Plus, Trash2 } from "lucide-react";
import { EmptyNote, MoreList, Panel, PanelHead, Row, SearchField, State } from "@patchhivehq/ui";

import { describeOptOutList, releasePrReservation, type Observation, type OptOutListStatus, type PrBudgetStatus, type PrReservation, type RepositoryPolicy } from "@/lib/control-plane";
import { messageOf, tell } from "@/shell/notices";
import { remember } from "@/shell/session-log";
import { ProductMark, age, nameOf, when } from "./parts";

/** A repository cannot be trusted and excluded at once, so one turns the other off. */
function Rule({ onChange, onRemove, policy }: { onChange: (patch: Partial<RepositoryPolicy>) => void; onRemove: () => void; policy: RepositoryPolicy }) {
  const locked = policy.public_opt_out;
  const check = (label: string, checked: boolean, patch: (checked: boolean) => Partial<RepositoryPolicy>) => <label className="comb-check"><input checked={checked} disabled={locked} onChange={(event) => onChange(patch(event.target.checked))} type="checkbox" /> {label}</label>;
  return (
    <li className="rule" data-locked={locked || undefined}>
      <header><b className="comb-path">{policy.repository}</b>{locked ? <State tone="bad">owner opted out</State> : <button aria-label={`Remove the rule for ${policy.repository}`} className="comb-icon-button" onClick={onRemove} type="button"><Trash2 aria-hidden="true" size={16} /></button>}</header>
      <div className="comb-actions">{check("Trusted", policy.trusted, (trusted) => ({ trusted, ...(trusted ? { operator_excluded: false } : {}) }))}{check("Allowlisted", policy.allowlisted, (allowlisted) => ({ allowlisted }))}{check("Excluded", policy.operator_excluded, (operator_excluded) => ({ operator_excluded, ...(operator_excluded ? { trusted: false } : {}) }))}</div>
      {locked ? <p className="comb-fine">The owner's opt-out overrides your rules, so this cannot be changed here.{policy.notes ? ` ${policy.notes}` : ""}</p> : <input aria-label={`Reason for ${policy.repository}`} className="comb-input" onChange={(event) => onChange({ notes: event.target.value })} placeholder="Reason (optional)" value={policy.notes} />}
    </li>
  );
}

export function Repositories({ onChange, policies, sync }: { onChange: (policies: RepositoryPolicy[]) => void; policies: RepositoryPolicy[]; sync: Observation<OptOutListStatus> }) {
  const [name, setName] = useState("");
  const [query, setQuery] = useState("");
  const list = describeOptOutList(sync);
  const wanted = name.trim().toLowerCase();
  const known = policies.some((policy) => policy.repository === wanted);
  const shown = policies.filter((policy) => policy.repository.includes(query.trim().toLowerCase()));
  const change = (repository: string, patch: Partial<RepositoryPolicy>) => onChange(policies.map((policy) => (policy.repository === repository ? { ...policy, ...patch } : policy)));
  return (
    <Panel>
      <PanelHead note="Apply to every specialist" title="Repository rules" />
      <p className="comb-notice" data-tone={list.warn ? "warn" : "neutral"}><b>Public opt-out list.</b> {list.text}</p>
      <form className="comb-controls" onSubmit={(event) => { event.preventDefault(); if (!wanted || known) return; onChange([{ repository: wanted, trusted: false, operator_excluded: false, allowlisted: false, public_opt_out: false, source: "operator", notes: "", updated_at: "" }, ...policies]); setName(""); }}>
        <label className="comb-field"><span>Add a repository</span><input className="comb-input" onChange={(event) => setName(event.target.value)} pattern="\s*[\w.\-]+/[\w.\-]+\s*" placeholder="owner/repository" value={name} /></label>
        <button className="comb-button" disabled={!wanted || known} type="submit"><Plus aria-hidden="true" size={15} />{known ? "Already listed" : "Add"}</button>
      </form>
      {policies.length > 8 ? <SearchField label="Search the rules" onChange={setQuery} value={query} /> : null}
      {policies.length ? <MoreList empty="No rule matches." first={12} items={shown} noun="rules" renderItem={(policy: RepositoryPolicy) => <Rule key={policy.repository} onChange={(patch) => change(policy.repository, patch)} onRemove={() => onChange(policies.filter((item) => item !== policy))} policy={policy} />} resetKey={query} /> : <EmptyNote>No repository rule yet. The general limits apply everywhere.</EmptyNote>}
    </Panel>
  );
}

const LIFE: Record<string, [string, string]> = { reserved: ["run", "reserved"], committed: ["good", "pull request open"], released: ["neutral", "released"], expired: ["neutral", "expired"], unknown: ["bad", "unknown"] };

function Reservation({ onDone, reservation }: { onDone: () => void; reservation: PrReservation }) {
  const [busy, setBusy] = useState(false);
  const life = reservation.lifecycle;
  const [tone, label] = LIFE[life.state] ?? LIFE.unknown;
  async function free() {
    setBusy(true);
    try {
      await releasePrReservation(reservation.id);
      tell("good", "Slot released", reservation.repository);
      remember({ kind: "destructive", title: "Released a pull request slot", detail: `${nameOf(reservation.product)}, ${reservation.repository}` });
    } catch (cause) {
      tell("bad", "The slot was not released", messageOf(cause));
    }
    setBusy(false);
    onDone();
  }
  return <Row data-product={reservation.product} detail={[nameOf(reservation.product), `run ${reservation.run_id}`, age(reservation.updated_at), "reason" in life && life.reason, "expires_at" in life && life.expires_at && `expires ${when(life.expires_at)}`].filter(Boolean).join(", ")} end={<span className="comb-actions"><State tone={tone}>{label}</State>{["reserved", "committed"].includes(life.state) ? <button className="comb-button" data-small disabled={busy} onClick={free} type="button">Release</button> : null}</span>} mark={<ProductMark slug={reservation.product} />} title={reservation.repository} />;
}

export function Budgets({ budgets, onDone, onLimit }: { budgets: PrBudgetStatus; onDone: () => void; onLimit: (product: string, limit: number) => void }) {
  const field = (id: string, label: string, limit: number, used: number, remaining: number) => <label className="comb-field budget" data-product={id || undefined} key={id || "suite"}><span>{label}</span><input className="comb-input" min={0} onChange={(event) => onLimit(id, Math.max(0, Math.round(event.target.valueAsNumber || 0)))} type="number" value={limit} /><meter aria-label={`${used} used`} max={Math.max(limit, used, 1)} min={0} value={used} /><small className="comb-fine">{used} open or reserved, {remaining} available</small></label>;
  return (
    <>
      <Panel><PanelHead note="Maximum number of open pull requests" title="Pull request limits" /><div className="comb-form budgets">{field("", "Whole suite", budgets.suite_limit, budgets.suite_used, budgets.suite_remaining)}{budgets.products.map((item) => field(item.product, nameOf(item.product), item.limit, item.used, item.remaining))}</div>{budgets.reconciliation.state === "observed" ? null : <p className="comb-fine comb-after">Not compared with GitHub: {budgets.reconciliation.reason}</p>}</Panel>
      <Panel><PanelHead note="A specialist reserves a slot before it publishes, so the limit holds" title="Reserved slots" /><MoreList empty="No slot has been reserved yet." first={10} items={budgets.reservations} noun="slots" renderItem={(reservation: PrReservation) => <Reservation key={reservation.id} onDone={onDone} reservation={reservation} />} /></Panel>
    </>
  );
}
