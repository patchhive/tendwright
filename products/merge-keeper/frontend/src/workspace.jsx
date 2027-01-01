import { useState } from "react";
import { CopyMarkdownButton, EmptyNote, FindingsPanel, GitHubPermissionGuidance, OutsideLink, Panel, PanelHead, RelatedWork, Row, State, StatTiles, age } from "@patchhivehq/ui";
import { IN_TENDWRIGHT } from "@patchhivehq/ui/tendwright";
import { DECISIONS, decisionOf, gatesOf, latestChecks } from "./readiness.js";

const GATE_WORDS = { open: "Clear", waiting: "Waiting", closed: "Blocked", off: "Not required" };
const GATE_TONES = { open: "good", waiting: "warn", closed: "bad", off: "neutral" };

const plural = (count, noun) => `${count} ${noun}${count === 1 ? "" : "s"}`;
const orUnknown = (value) => (value === null || value === undefined || value === "" ? "Unknown" : value);
const inWords = (value) => String(value || "unknown").replaceAll("_", " ").toLowerCase();

function Board({ app, checks, chosen }) {
  const extra = checks.some((entry) => decisionOf(entry).id === "unknown") ? [{ id: "unknown", label: "Unknown", tone: "neutral" }] : [];
  const columns = [...DECISIONS, ...extra].filter((decision) => !chosen || decision.id === chosen);
  return (
    <div className="board" data-single={columns.length === 1 || undefined}>
      {columns.map((decision) => {
        const entries = checks.filter((entry) => decisionOf(entry).id === decision.id);
        return (
          <section aria-label={decision.label} key={decision.id}>
            <h3><State tone={decision.tone}>{decision.label}</State><span>{entries.length}</span></h3>
            {entries.map((entry) => (
              <button aria-current={entry.id === app.result?.id ? "true" : undefined} className="board-card" data-tone={decision.tone} key={entry.id} onClick={() => app.load(entry.id)} type="button">
                <small>{entry.repo} #{entry.pr_number}</small>
                <b>{entry.pr_title || "No title was saved"}</b>
                <span>{[entry.blockers_count && plural(entry.blockers_count, "blocker"), entry.warnings_count && plural(entry.warnings_count, "warning"), `checked ${age(entry.created_at)}`].filter(Boolean).join(" · ")}</span>
              </button>
            ))}
            {entries.length ? null : <p className="comb-fine">{decision.empty}</p>}
          </section>
        );
      })}
    </div>
  );
}

function Gates({ result }) {
  return (
    <ol aria-label="Merge gates" className="gates">
      {gatesOf(result).map((gate) => (
        <li data-tone={GATE_TONES[gate.state]} key={gate.id}>
          <b>{gate.label}</b>
          <State tone={GATE_TONES[gate.state]}>{GATE_WORDS[gate.state]}</State>
          <small>{gate.reason}{gate.more ? `, and ${gate.more} more` : ""}</small>
        </li>
      ))}
    </ol>
  );
}

function startedBy(trigger = {}) {
  if (trigger?.trigger === "manual_pr_lookup") return "A person, on this page";
  return [trigger?.trigger, trigger?.event, trigger?.action].filter(Boolean).map(inWords).join(", ") || "Unknown";
}

function Decision({ result }) {
  const decision = decisionOf(result);
  const facts = [
    ["Branch", `${orUnknown(result.head_ref)} into ${orUnknown(result.base_ref)}`],
    ["GitHub's merge state", inWords(result.mergeable_state)],
    ["Approval", result.approval_required === false ? "Optional for this check" : "Required for this check"],
    ["Started by", startedBy(result.github)],
  ];
  return (
    <Panel>
      <PanelHead note={`${result.repo} #${result.pr_number}, checked ${age(result.created_at)}`} title={result.pr_title || `Pull request #${result.pr_number}`}>
        <div className="comb-actions"><span className="comb-pill" data-tone={decision.tone}>{decision.label}</span><OutsideLink href={result.pr_url}>Open on GitHub</OutsideLink></div>
      </PanelHead>
      <p className="decision-summary">{result.summary}</p>
      <Gates result={result} />
      <dl className="comb-facts">{facts.map(([label, value]) => <div key={label}><dt>{label}</dt><dd>{value}</dd></div>)}</dl>
    </Panel>
  );
}

function Reviewers({ states = [], unreviewed }) {
  const tones = { APPROVED: "good", CHANGES_REQUESTED: "bad" };
  return (
    <Panel>
      <PanelHead title="Reviewers" />
      {states.length
        ? states.map((reviewer) => <Row end={<State tone={tones[String(reviewer.state).toUpperCase()]}>{inWords(reviewer.state)}</State>} key={`${reviewer.login}-${reviewer.state}`} title={`@${reviewer.login}`} />)
        : <EmptyNote>{unreviewed ? "Nobody has reviewed this pull request." : "Nobody has approved it or asked for changes."}</EmptyNote>}
    </Panel>
  );
}

function RecentChecks({ app }) {
  return (
    <Panel>
      <PanelHead title="Recent checks"><button className="comb-button" data-small onClick={() => app.setActiveTab("history")} type="button">All history</button></PanelHead>
      {app.history.slice(0, 4).map((entry) => <Row detail={age(entry.created_at)} end={<State tone={decisionOf(entry).tone}>{decisionOf(entry).label}</State>} key={entry.id} onClick={() => app.load(entry.id)} title={`${entry.repo} #${entry.pr_number}`} />)}
    </Panel>
  );
}

function opinionsOf(result, linked) {
  const { repo_memory: memory, review_bee: review, trust_gate: trust } = result;
  return [
    {
      name: "ReviewBee", product: "review-bee", linked: linked.review_bee_configured, given: review,
      verdict: review?.status, tone: { clear: "good", resolved: "good", "follow-up": "warn", attention: "bad" }[review?.status],
      facts: [[review?.open_items, "open item"], [review?.actionable_threads, "thread to act on", "threads to act on"]], lines: review?.top_items,
    },
    {
      name: "TrustGate", product: "trust-gate", linked: linked.trust_gate_configured, given: trust,
      verdict: trust?.recommendation, tone: { safe: "good", warn: "warn", block: "bad" }[trust?.recommendation],
      facts: [[trust?.risk_score, "risk", "risk"], [trust?.blocked_findings, "blocking finding"], [trust?.warning_findings, "warning"]], lines: trust?.top_findings,
    },
    {
      name: "RepoMemory", product: "repo-memory", linked: linked.repo_memory_configured, given: memory,
      verdict: "context", tone: "neutral",
      facts: [[memory?.policy_entries, "policy", "policies"], [memory?.pinned_entries, "pinned lesson"]],
      lines: [...(memory?.failguard_warnings || []), ...(memory?.top_entries?.length ? memory.top_entries : memory?.prompt_lines || [])],
    },
  ];
}

/** What the other products said. A product that runs alone names only those that answered. */
function Opinions({ health, result }) {
  const opinions = opinionsOf(result, health.integrations || {}).filter((opinion) => IN_TENDWRIGHT || opinion.given || opinion.linked);
  if (!opinions.length) return <p className="comb-fine">This decision used what GitHub says, and nothing else.</p>;
  return (
    <Panel>
      <PanelHead note="Their evidence, as it was when this pull request was checked" title="Evidence from other products" />
      <div className="opinions">
        {opinions.map(({ facts, given, lines, linked, name, product, tone, verdict }) => (
          <article data-product={product} key={name}>
            <h3>{name}<State tone={given ? tone : "neutral"}>{given ? inWords(verdict) : "not observed"}</State></h3>
            {given ? <>
              <p>{given.summary || "It gave no summary."}</p>
              <p className="comb-fine">{facts.map(([number, one, many = `${one}s`]) => (number === undefined ? `unknown ${many}` : `${number} ${number === 1 ? one : many}`)).join(" · ")}</p>
              {lines?.length ? <ul className="comb-evidence">{lines.slice(0, 6).map((line, index) => <li key={`${line}-${index}`}>{line}</li>)}</ul> : null}
            </> : <p className="comb-fine">{linked ? "It gave nothing for this check." : "It is switched off, so it had no say."}</p>}
          </article>
        ))}
      </div>
    </Panel>
  );
}

function Numbers({ metrics = {} }) {
  const facts = [
    ["Approvals", metrics.approvals], ["Changes requested", metrics.changes_requested], ["Reviewers", metrics.reviewer_count],
    ["Open threads", metrics.open_review_threads], ["Threads to act on", metrics.actionable_open_threads],
    ["Checks passed", metrics.successful_checks], ["Checks pending", metrics.pending_checks], ["Checks failing", metrics.failing_checks],
    ["Files changed", metrics.changed_files], ["Lines", `+${orUnknown(metrics.additions)} / -${orUnknown(metrics.deletions)}`],
  ];
  return <Panel><PanelHead title="Metrics" /><dl className="comb-facts">{facts.map(([label, value]) => <div key={label}><dt>{label}</dt><dd>{orUnknown(value)}</dd></div>)}</dl></Panel>;
}

function Report({ onError, report }) {
  const title = report.delivered ? "Published to GitHub" : report.attempted ? "Publishing did not finish" : "Not published";
  return (
    <Panel>
      <PanelHead note={report.message} title={title}><State tone={report.delivered ? "good" : report.attempted ? "bad" : "neutral"}>{inWords(report.state || "local")}</State></PanelHead>
      {report.details?.length ? <ul className="comb-evidence">{report.details.map((line) => <li key={line}>{line}</li>)}</ul> : null}
      <div className="comb-actions report-actions">
        <OutsideLink href={report.comment_url}>Open the comment</OutsideLink>
        <OutsideLink href={report.check_url || report.status_url}>Open the check</OutsideLink>
        <CopyMarkdownButton content={report.report_markdown} label="Copy as Markdown" onError={() => onError("The report could not be copied.")} />
      </div>
      {report.report_markdown ? <details className="report-preview"><summary>Show the report</summary><pre className="comb-pre">{report.report_markdown}</pre></details> : null}
    </Panel>
  );
}

function TokenHelp({ health }) {
  if (health.github_ready || !Object.keys(health).length) return null;
  return <GitHubPermissionGuidance>{health.github?.token_configured ? "GitHub did not accept the token. The startup checks say why." : "Add a token that can read pull requests and Actions before you assess one."} To publish, it also needs permission to write comments and checks.</GitHubPermissionGuidance>;
}

export function Workspace({ app, config }) {
  const [chosen, setChosen] = useState("");
  const { allHistory, health, history, loading, overview, repository, result } = app;
  // The server counts every repository together, so its totals say nothing about one of them.
  const totals = repository ? {} : overview.counts || {};
  const checks = latestChecks(history);
  const unread = app.notice && !allHistory.length;
  const partial = overview.counts?.runs > allHistory.length;
  const tiles = [
    ...DECISIONS.map(({ id, label, tone }) => ({
      active: chosen === id, label, tone,
      note: Number.isFinite(totals[`${id}_runs`]) ? `${plural(totals[`${id}_runs`], "check")} in all` : null,
      onClick: () => setChosen(chosen === id ? "" : id),
      value: unread ? null : checks.filter((entry) => entry.readiness === id).length,
    })),
    { label: "Checks saved", note: Number.isFinite(totals.repos) ? `in ${totals.repos} ${totals.repos === 1 ? "repository" : "repositories"}` : null, onClick: () => app.setActiveTab("history"), value: unread ? null : totals.runs ?? (partial ? `${history.length}+` : history.length) },
  ];

  if (loading && !allHistory.length && !result) return <Panel><p className="comb-empty" role="status">Loading…</p></Panel>;
  return (
    <>
      <StatTiles tiles={tiles} />
      <Panel>
        <PanelHead note={`The latest check of each pull request${partial ? `, among the newest ${allHistory.length} checks` : ""}. A pull request may have changed since.`} title="Pull requests">
          {chosen ? <button className="comb-button" data-small onClick={() => setChosen("")} type="button">Show all</button> : null}
        </PanelHead>
        {checks.length
          ? <Board app={app} checks={checks} chosen={chosen} />
          : <EmptyNote><span>{unread ? "The saved checks could not be read." : repository ? `No pull request of ${repository} has been checked yet.` : "No pull request has been checked yet."}</span>{unread ? null : <button className="comb-button" data-small onClick={() => app.setActiveTab("sources")} type="button">Choose a pull request</button>}</EmptyNote>}
      </Panel>
      {result ? <>
        <Decision result={result} />
        <div className="comb-split">
          <FindingsPanel app={app} config={config} />
          <div className="comb-stack"><Reviewers states={result.reviewer_states} unreviewed={result.metrics?.unreviewed} /><RecentChecks app={app} /></div>
        </div>
        <Opinions health={health} result={result} />
        <RelatedWork about={{ repo: result.repo, number: result.pr_number }} product="merge-keeper" />
        <Numbers metrics={result.metrics} />
        {result.github_report ? <Report onError={app.setError} report={result.github_report} /> : null}
      </> : null}
      <TokenHelp health={health} />
    </>
  );
}
