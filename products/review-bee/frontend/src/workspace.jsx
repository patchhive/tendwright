import { useEffect, useState } from "react";
import { CopyButton, EmptyNote, Facts, ListControls, OutsideLink, Panel, PanelHead, RelatedWork, ReportPanel, Row, State, TokenHelp, age, readJson } from "@patchhivehq/ui";
import { byNeed, filesOf, newerReview, plural, reviewMarkdown, stateOf } from "./desk.js";

/** One cell of the comb. It is empty, half full or full. */
function Cell({ status }) {
  const { fill, tone } = stateOf(status);
  return <svg aria-hidden="true" className="cell" data-tone={tone} viewBox="0 0 20 22"><path className="cell-fill" d={fill === 100 ? "M10 1.5 18.3 6.2V15.8L10 20.5 1.7 15.8V6.2Z" : fill ? "M1.7 11H18.3V15.8L10 20.5 1.7 15.8Z" : ""} /><path className="cell-edge" d="M10 1.5 18.3 6.2V15.8L10 20.5 1.7 15.8V6.2Z" /></svg>;
}

/** Looks now and then whether a GitHub event has started a later review of this pull request. */
function useNewer(apiBase, fetcher, result) {
  const [newer, setNewer] = useState(null);
  useEffect(() => {
    setNewer(null);
    if (!result) return undefined;
    const timer = window.setInterval(() => {
      if (document.hidden) return;
      fetcher(`${apiBase}/history`).then(readJson).then((entries) => setNewer(newerReview(Array.isArray(entries) ? entries : [], result))).catch(() => {});
    }, 60_000);
    return () => window.clearInterval(timer);
  }, [apiBase, fetcher, result]);
  return newer;
}

function Comb({ items, onChoose, selected }) {
  const done = items.filter((item) => item.status === "resolved").length;
  return (
    <div className="comb-progress">
      <div>{byNeed(items).reverse().map((item) => <button aria-label={`${item.title}: ${stateOf(item.status).label.toLowerCase()}`} aria-pressed={item === selected} key={item.key || item.title} onClick={() => onChoose(item)} title={item.title} type="button"><Cell status={item.status} /></button>)}</div>
      <p><b>{done} of {items.length}</b> settled</p>
    </div>
  );
}

function Thread({ item, onChoose, selected }) {
  const state = stateOf(item.status);
  return (
    <li className="thread" data-chosen={selected || undefined} data-tone={state.tone}>
      <button aria-pressed={selected} className="thread-title" onClick={onChoose} type="button"><b>{item.title}</b><State tone={state.tone}>{state.label}</State></button>
      {(item.evidence || []).map((entry, index) => (
        <blockquote data-settled={entry.resolved || entry.outdated || undefined} key={`${entry.url}-${index}`}>
          <cite>@{entry.author_login || "reviewer"}<span>{[entry.path, entry.resolved && "resolved", entry.outdated && "outdated"].filter(Boolean).join(", ")}</span></cite>
          <p>{entry.excerpt || "The comment has no text."}</p>
        </blockquote>
      ))}
      {item.evidence?.length ? null : <p className="comb-fine">No comment was saved with this item.</p>}
    </li>
  );
}

function Fix({ app, item }) {
  const entry = app.items.find((one) => one.id === (item.key || item.title));
  const links = (item.evidence || []).filter((one) => one.url);
  return (
    <div className="fix">
      <h3>{item.status === "resolved" ? "What was asked" : "Suggested fix"}</h3>
      <p className="fix-prompt">{item.prompt_hint || item.summary || "No suggestion was made for this item."}</p>
      <div className="comb-actions"><CopyButton content={item.prompt_hint} label="Copy for your coding tool" onError={app.setError} /></div>
      {item.summary && item.prompt_hint ? <p className="comb-fine">{item.summary}</p> : null}
      <Facts facts={[["Kind", item.category], ["Open threads", item.open_threads], ["Resolved", item.resolved_threads], ["Outdated", item.outdated_threads], ["Comments", item.comment_count], ["Asked by", item.commenter_logins?.length ? item.commenter_logins.map((login) => `@${login}`).join(", ") : null]]} />
      <div className="comb-actions">{links.slice(0, 3).map((link, index) => <OutsideLink href={link.url} key={link.url}>{links.length > 1 ? `Comment ${index + 1}` : "Open the comment"}</OutsideLink>)}<button className="comb-button" data-small onClick={() => app.open(entry)} type="button">Everything about it</button></div>
    </div>
  );
}

function Desk({ app, config }) {
  const { filtered, result } = app;
  const [picked, setPicked] = useState({});
  const all = result.checklist || [];
  const shown = filtered.map((entry) => all.find((item) => (item.key || item.title) === entry.id)).filter(Boolean);
  const files = filesOf(shown);
  const file = files.find((one) => one.path === picked.path) || files[0];
  const inFile = file?.items || [];
  const item = inFile.find((one) => one.title === picked.title) || inFile[0];
  const choose = (one) => setPicked({ path: filesOf([one])[0].path, title: one.title });

  return (
    <Panel>
      <PanelHead note={`${result.repo} #${result.pr_number}, read ${age(result.created_at)}`} title={result.pr_title || `Pull request #${result.pr_number}`}>
        <div className="comb-actions"><CopyButton content={reviewMarkdown(result)} label="Copy the checklist" onError={app.setError} /><OutsideLink href={result.pr_url}>Open on GitHub</OutsideLink></div>
      </PanelHead>
      {all.length ? <>
        <Comb items={all} onChoose={(one) => { if (!shown.includes(one)) app.showAllQueueItems(); choose(one); }} selected={item} />
        <ListControls filters={app.dashboardFilters} onQuery={app.setQuery} onReset={app.showAllQueueItems} query={app.query} searchLabel={config.searchPlaceholder} sortOptions={config.dashboard.sortOptions} views={app.dashboard} />
      </> : null}
      {item ? (
        <div className="desk">
          <nav aria-label="Files">
            {files.map((one) => <button aria-current={one === file ? "true" : undefined} key={one.path} onClick={() => setPicked({ path: one.path })} type="button"><b>{one.path}</b><span>{one.items.map((entry) => <Cell key={entry.title} status={entry.status} />)}</span><small>{one.open ? `${one.open} to do` : "Done"}</small></button>)}
          </nav>
          <ul aria-label={`Feedback on ${file.path}`}>{inFile.map((one) => <Thread item={one} key={one.key || one.title} onChoose={() => choose(one)} selected={one === item} />)}</ul>
          <Fix app={app} item={item} />
        </div>
      ) : (
        <EmptyNote>{all.length ? <><span>The search or filters hide all {plural(all.length, "item")}.</span><button className="comb-button" data-small onClick={app.showAllQueueItems} type="button">Show them</button></> : config.emptyLabel}</EmptyNote>
      )}
    </Panel>
  );
}

const inWords = (value) => String(value || "").replaceAll("_", " ");

function Reviews({ result }) {
  const { github = {}, metrics = {} } = result;
  const branch = github?.head_ref ? `${github.head_ref} into ${github.base_ref || "an unknown branch"}` : null;
  return (
    <Panel>
      <PanelHead note={result.reviewers?.length ? `By ${result.reviewers.map((reviewer) => `@${reviewer}`).join(", ")}` : "Nobody has reviewed it yet"} title="The reviews" />
      <Facts facts={[["Reviews", metrics.review_count], ["Asked for changes", metrics.requested_changes_reviews], ["Approved", metrics.approval_reviews], ["Only commented", metrics.comment_reviews], ["Threads", metrics.thread_count], ["Threads to act on", metrics.actionable_threads], ["Branch", branch], ["Started by", github?.trigger === "manual_pr_lookup" ? "A person, on this page" : [github?.trigger, github?.event, github?.action].filter(Boolean).map(inWords).join(", ") || null]]} />
    </Panel>
  );
}

function Prompts({ onError, prompts }) {
  return (
    <Panel>
      <PanelHead note="One for each theme, to give to a person or a coding tool" title="All suggestions"><CopyButton content={prompts.map((prompt) => `- ${prompt}`).join("\n")} label="Copy all" onError={onError} /></PanelHead>
      <ul className="comb-evidence">{prompts.map((prompt, index) => <li key={`${prompt}-${index}`}>{prompt}</li>)}</ul>
    </Panel>
  );
}

function OtherPulls({ app }) {
  const latest = app.history.filter((entry, index, list) => list.findIndex((one) => one.repo === entry.repo && one.pr_number === entry.pr_number) === index && !(entry.repo === app.result?.repo && entry.pr_number === app.result?.pr_number)).slice(0, 5);
  if (!latest.length) return null;
  return (
    <Panel>
      <PanelHead note="As they were when last read" title="Other pull requests"><button className="comb-button" data-small onClick={() => app.setActiveTab("history")} type="button">All history</button></PanelHead>
      {latest.map((entry) => <Row detail={`${entry.repo} #${entry.pr_number}, ${age(entry.created_at)}`} end={<State tone={entry.open_items ? "bad" : "good"}>{entry.open_items ? `${entry.open_items} to do` : "Settled"}</State>} key={entry.id} onClick={() => app.load(entry.id)} title={entry.pr_title || `Pull request #${entry.pr_number}`} />)}
    </Panel>
  );
}

export function Workspace({ apiBase, app, config, fetcher }) {
  const { health, loading, result } = app;
  const newer = useNewer(apiBase, fetcher, result);
  if (loading && !result) return <Panel><p className="comb-empty" role="status">Loading…</p></Panel>;
  return (
    <>
      {newer ? <div className="comb-notice newer" data-tone="warn" role="status"><span>GitHub sent news, and this pull request was read again {age(newer.created_at)}.</span><button className="comb-button" data-small onClick={() => { app.load(newer.id); app.refresh(false); }} type="button">Show it</button></div> : null}
      {result ? <Desk app={app} config={config} key={result.id} /> : (
        <Panel><PanelHead title="The desk is empty" /><EmptyNote><span>{app.repository ? `No pull request of ${app.repository} has been read yet.` : "Choose a pull request, and its review feedback becomes one checklist."}</span><button className="comb-button" data-small onClick={() => app.setActiveTab("sources")} type="button">Choose a pull request</button></EmptyNote></Panel>
      )}
      {result ? <RelatedWork about={{ repo: result.repo, number: result.pr_number }} product="review-bee" /> : null}
      {result ? (
        <div className="comb-pair">
          <div className="comb-stack"><Reviews result={result} />{result.prompt_suggestions?.length ? <Prompts onError={app.setError} prompts={result.prompt_suggestions} /> : null}</div>
          <div className="comb-stack">{result.github_report ? <ReportPanel onError={app.setError} report={result.github_report} /> : null}<OtherPulls app={app} /></div>
        </div>
      ) : <OtherPulls app={app} />}
      <TokenHelp health={health} missing="Add a GitHub token that can read pull requests. To publish a checklist it also needs permission to write comments." refused="GitHub did not accept the token. The startup checks say why." />
    </>
  );
}
