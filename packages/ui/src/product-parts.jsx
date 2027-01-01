// Panels that several specialists need with other words in them.
import { CopyButton, Facts, Panel, PanelHead, State } from "./page-parts.jsx";
import { OutsideLink } from "./outside-link.jsx";

/** The options of a filter: all of them, and every value that the list really has. */
export function choices(values, label = String) {
  return [{ value: "all", label: "All" }, ...[...new Set([...values].filter(Boolean))].sort().map((value) => ({ value, label: label(value) }))];
}

/** Gives the browser a file to save. */
export function saveFile(name, type, content) {
  const url = URL.createObjectURL(new Blob([content], { type: `${type};charset=utf-8` }));
  const link = document.createElement("a");
  link.href = url;
  link.download = name;
  link.click();
  URL.revokeObjectURL(url);
}

/** What GitHub lets this product do. `facts` are more names and values. */
export function GitHubPanel({ children, facts = [], github = {}, title = "Reading GitHub" }) {
  const token = github.token_verified ? "Verified" : github.token_configured ? "Not verified" : github.token_configured === undefined ? null : "Missing";
  return <Panel><PanelHead title={title} /><Facts facts={[["Token", token], ...facts]} />{children ? <p className="comb-fine comb-after">{children}</p> : null}</Panel>;
}

/** What the product has saved, and where. */
export function SavedDataPanel({ facts = [], health }) {
  return (
    <Panel>
      <PanelHead title="Saved data" />
      <Facts facts={[...facts, ["Sign-in", health.auth_enabled === undefined ? null : health.auth_enabled ? "Required" : "Off"]]} />
      <p className="comb-fine comb-after comb-path">{health.db_path || "The path of the database is unknown."}</p>
    </Panel>
  );
}

/** A short list of promises or rules, each with a few bold words in front. */
export function NotesPanel({ children, notes, title }) {
  return <Panel><PanelHead title={title} /><ul className="comb-evidence">{notes.map(([name, text]) => <li key={name}><b>{name}.</b> {text}</li>)}</ul>{children}</Panel>;
}

/** Shown only once the server has said that GitHub is not ready. */
export function TokenHelp({ health, missing, refused }) {
  if (health.github_ready || health.github?.token_verified || !health.github) return null;
  return <p className="comb-notice" data-tone="warn">{health.github.token_configured ? refused : missing}</p>;
}

/** What a run could not read. A gap is never drawn as "nothing found". */
export function WarningsPanel({ format = String, title = "What this run could not read", warnings = [] }) {
  if (!warnings.length) return null;
  return (
    <section className="comb-notice" data-tone="warn">
      <b>{title}</b>
      <ul className="comb-warnings">{warnings.map((warning, index) => <li key={`${warning}-${index}`}>{format(warning)}</li>)}</ul>
    </section>
  );
}

const REPORT_TONES = { pending: "warn", warning: "warn", partial: "warn" };

/** The report of a run that can be published to GitHub, and what became of it. */
export function ReportPanel({ onError, report }) {
  const title = report.delivered ? "Published to GitHub" : report.attempted ? "Publishing did not finish" : "Not published";
  const how = [report.method, report.comment_mode].filter((word) => word && word !== "none");
  return (
    <Panel>
      <PanelHead note={report.message} title={title}><State tone={report.delivered ? "good" : REPORT_TONES[report.state] || (report.attempted ? "bad" : "neutral")}>{[report.state || "local", ...how].join(", ").replaceAll("_", " ")}</State></PanelHead>
      {report.details?.length ? <ul className="comb-evidence">{report.details.map((line, index) => <li key={`${line}-${index}`}>{line}</li>)}</ul> : null}
      <div className="comb-actions comb-after">
        <OutsideLink href={report.comment_url}>Open the comment</OutsideLink>
        <OutsideLink href={report.check_url}>Open the check</OutsideLink>
        <OutsideLink href={report.status_url}>Open the status</OutsideLink>
        <CopyButton content={report.report_markdown} label="Copy the report" onError={onError} />
      </div>
      {report.report_markdown ? <details className="comb-more-checks"><summary>Show the report</summary><pre className="comb-pre">{report.report_markdown}</pre></details> : null}
    </Panel>
  );
}
