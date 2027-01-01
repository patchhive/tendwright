import { useState } from "react";
import { EmptyNote, MoreList, Panel, PanelHead, State, age, plainText } from "@patchhivehq/ui";
import { IN_TENDWRIGHT } from "@patchhivehq/ui/tendwright";
import { plural } from "../memory.js";
import { GuardFields } from "./form.jsx";
import { consumersOf, guardForm, guardFrom, outcomeSummary, productName } from "./lessons.js";

/** The test of a saved lesson. A person can add, change or remove it. */
function Guard({ busy, guard, onSave }) {
  const [form, setForm] = useState(null);
  const save = async (next) => { if (await onSave(next)) setForm(null); };
  if (!form) return <div className="guard-line"><p>{guard ? <>Guarded by a test in <code>{guard.path}</code>{guard.check ? `, run by ${guard.check}` : ""}.</> : "No test guards it, so it applies to every change of its files."}</p><button className="comb-button" data-small disabled={busy} onClick={() => setForm(guardForm(guard))} type="button">{guard ? "Change the test" : "Add its test"}</button></div>;
  return <div><GuardFields form={form} setForm={setForm} /><div className="comb-actions"><button className="comb-button" data-small disabled={busy || !guardFrom(form)} onClick={() => save(guardFrom(form))} type="button">Save the test</button>{guard ? <button className="comb-button" data-danger data-small disabled={busy} onClick={() => save(null)} type="button">Remove the test</button> : null}<button className="comb-button" data-small onClick={() => setForm(null)} type="button">Cancel</button></div></div>;
}

/** The newest checks in which a guardrail matched. A match is only that. */
function Matches({ matches }) {
  if (!matches.length) return <p className="comb-fine">It is not among the newest 200 matches.</p>;
  return (
    <details className="comb-more-checks"><summary>Where it matched</summary>
      <MoreList first={5} items={matches} noun="matches" renderItem={(match) => <p className="match" key={match.id}><b>{productName(match.consumer)}</b> matched {/^https:\/\//.test(match.context_ref) ? <a href={match.context_ref} rel="noreferrer" target="_blank">{match.context_ref.replace("https://github.com/", "")}</a> : match.context_ref ? `“${match.context_ref}”` : "a check"}, {age(match.created_at)}<small>{match.matched_paths.join(", ")}</small></p>} />
    </details>
  );
}

function Guardrail({ busy, focused, matches, post, rail }) {
  const at = `guardrails/${encodeURIComponent(rail.id)}`;
  const active = rail.status === "active";
  const products = consumersOf(rail, matches, IN_TENDWRIGHT);
  const strict = (rail.suggestions || []).find((item) => item.consumer === "trust-gate")?.severity;
  return (
    <article className="guardrail" data-focused={focused || undefined} data-retired={active ? undefined : ""} ref={(node) => { if (node && focused) node.scrollIntoView({ block: "center" }); }}>
      <header><div><h3>{plainText(rail.title)}</h3><small>{rail.repo}</small></div><State tone={active ? "good" : "neutral"}>{active ? "Active" : "Retired"}</State></header>
      <p className="prompt-line">{rail.prevention}</p>
      <div className="guard-scope"><span><b>Where</b>{rail.affected_paths?.length ? rail.affected_paths.map((path) => <code key={path}>{path}</code>) : "The whole repository"}</span>{strict ? <span><b>Then</b>{strict === "block" ? "Block the change" : "Warn"}</span> : null}{products.length ? <span><b>Told to</b>{products.map(productName).join(", ")}</span> : null}</div>
      <p>{outcomeSummary(rail.outcomes)}{rail.outcomes?.missed ? ` It missed ${plural(rail.outcomes.missed, "repeat")}.` : ""} <span className="comb-fine">Looked at in {plural(rail.match_count, "check")}.</span></p>
      <Guard busy={busy} guard={rail.guard} onSave={(guard) => post(`${at}/guard`, { guard })} />
      <Matches matches={matches} />
      <div className="comb-actions">{active ? <button className="comb-button" data-danger data-small disabled={busy} onClick={() => post(`${at}/retire`)} type="button">Retire</button> : <button className="comb-button" data-small disabled={busy} onClick={() => post(`${at}/restore`)} type="button">Restore</button>}</div>
    </article>
  );
}

export function Guardrails({ busy, focus, guardrails, matches, post }) {
  const active = guardrails.filter((rail) => rail.status === "active");
  const list = [...guardrails].sort((left, right) => (right.id === focus) - (left.id === focus) || (right.status === "active") - (left.status === "active"));
  return (
    <Panel>
      <PanelHead note={`${active.length} active, ${guardrails.length - active.length} retired. ${matches ? "" : "The list of matches could not be read."}`} title="Lessons that stand guard" />
      {list.length ? <div className="guardrails"><MoreList first={6} items={list} noun="guardrails" renderItem={(rail) => <Guardrail busy={busy} focused={rail.id === focus} key={rail.id} matches={(matches || []).filter((match) => match.guardrail_id === rail.id)} post={post} rail={rail} />} /></div> : <EmptyNote>Promote a failure, and it stands guard here.</EmptyNote>}
    </Panel>
  );
}
