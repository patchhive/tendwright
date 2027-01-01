import { useState } from "react";
import { CopyButton, EmptyNote, Facts, FindingsPanel, OutsideLink, Panel, PanelHead, RelatedWork, ReportPanel, State, TokenHelp, age, saveFile } from "@patchhivehq/ui";
import { IN_TENDWRIGHT } from "@patchhivehq/ui/tendwright";
import { FileMap, Gate, fileTone } from "./gate.jsx";
import { decisionMarkdown, decisionPage, diffLines, quotedLines, verdictOf } from "./review.js";

const STEP = 120;
const SIGNS = { added: "+", removed: "-", same: " ", hunk: "" };

function Diff({ file, result }) {
  const [shown, setShown] = useState(STEP);
  const lines = diffLines(result.diff, file.path);
  const quoted = quotedLines(result, file.path);
  if (!lines.length) return <p className="comb-empty">{result.diff ? "The saved diff has no lines for this file." : "The diff was not saved with this review."}</p>;
  return (
    <>
      <pre className="diff" tabIndex={0}>{lines.slice(0, shown).map((line, index) => {
        const marked = line.kind === "added" && quoted.has(line.text.trim());
        return <span data-kind={line.kind} data-marked={marked || undefined} key={index}><i>{line.before ?? ""}</i><i>{line.after ?? ""}</i><code>{SIGNS[line.kind]}{line.text}</code>{marked ? <em>quoted in a finding</em> : null}</span>;
      })}</pre>
      {lines.length > shown ? <div className="comb-more"><button className="comb-button" data-small onClick={() => setShown(shown + STEP * 5)} type="button">Show {Math.min(STEP * 5, lines.length - shown)} more lines</button></div> : null}
    </>
  );
}

function Files({ result }) {
  const files = result.files || [];
  const [chosen, setChosen] = useState("");
  const file = files.find((one) => one.path === chosen) || files[0];
  const counted = ["block", "warn", "safe"].map((status) => ({ status, verdict: verdictOf({ recommendation: status }), count: files.filter((one) => one.status === status).length })).filter((one) => one.count);
  return (
    <Panel>
      <PanelHead note="Each box is a file, as large as its share of the changed lines. Stripes mean generated." title="Where the change is">
        <div className="map-key">{counted.map(({ count, status, verdict }) => <State key={status} tone={verdict.tone}>{verdict.label}: {count}</State>)}</div>
      </PanelHead>
      {file ? <>
        <FileMap chosen={file.path} files={files} onChoose={setChosen} />
        <div className="file-head">
          <div><h3>{file.path}</h3><p>{file.summary}</p>{file.path_policy && !file.summary?.includes(file.path_policy) ? <p>{file.path_policy}</p> : null}{file.matched_rules?.length ? <p className="rule-tags">{file.matched_rules.map((rule) => <span data-tone={fileTone(file)} key={rule}>{rule}</span>)}</p> : null}</div>
          <div><State tone={fileTone(file)}>{verdictOf({ recommendation: file.status }).label}</State><p className="comb-fine">+{file.additions} -{file.deletions}{file.generated ? ", generated" : ""}</p></div>
        </div>
        <Diff file={file} key={file.path} result={result} />
      </> : <EmptyNote>No file was saved with this review.</EmptyNote>}
    </Panel>
  );
}

/** What RepoMemory said when this diff was reviewed. */
function Memory({ context }) {
  const { entries = [], guardrails = [] } = context;
  return (
    <Panel>
      <PanelHead note={context.summary || "As it was at the time of this review"} title="What RepoMemory added" />
      <ul className="comb-evidence">
        {guardrails.map((guardrail, index) => <li key={guardrail.guardrail_id || index}><b>FailGuard: {guardrail.title}.</b> {guardrail.instruction}{IN_TENDWRIGHT && guardrail.guardrail_id ? <> <a href={`/apps/repo-memory/?tab=failguard&guardrail=${encodeURIComponent(guardrail.guardrail_id)}`}>See the guardrail</a></> : null}</li>)}
        {entries.map((entry, index) => <li key={entry.id || index}><b>{entry.title}.</b> {entry.prompt_line || entry.detail}</li>)}
        {entries.length || guardrails.length ? null : (context.prompt_lines || []).map((line, index) => <li key={`${line}-${index}`}>{line}</li>)}
      </ul>
      <details className="comb-more-checks"><summary>Show all of it as data</summary><pre className="comb-pre">{JSON.stringify(context, null, 2)}</pre></details>
    </Panel>
  );
}

const inWords = (value) => String(value || "").replaceAll("_", " ");

function Numbers({ result }) {
  const { github, metrics = {} } = result;
  return (
    <Panel>
      <PanelHead title="Everything counted" />
      <Facts facts={[
        ["Files", metrics.files_changed], ["Source files", metrics.source_files_changed], ["Test files", metrics.tests_changed], ["Generated files", metrics.generated_files], ["Risky files", metrics.risky_files], ["Hard rules broken", metrics.blocked_findings], ["Warnings", metrics.warning_findings],
        ["Written by", result.ai_source || null], ["Source", result.source_kind === "github_pr" ? "Pull request" : "Pasted diff"], github?.head_ref && ["Branch", `${github.head_ref} into ${github.base_ref || "an unknown branch"}`], github?.trigger && ["Started by", github.trigger === "manual_pr_lookup" ? "A person, on this page" : inWords(github.trigger)],
      ]} />
      <p className="comb-fine comb-after">TrustGate looks only at the diff and the rules. {IN_TENDWRIGHT ? "Tests, approvals and readiness to merge belong to FlakeSting, ReviewBee and MergeKeeper." : "It says nothing about tests, approvals or readiness to merge."}</p>
    </Panel>
  );
}

export function Workspace({ app, config }) {
  const { health, loading, result } = app;
  if (loading && !result) return <Panel><p className="comb-empty" role="status">Loading…</p></Panel>;
  return (
    <>
      {result ? <>
        <Panel>
          <PanelHead note={`${result.repo}${result.github?.pr_number ? ` #${result.github.pr_number}` : ""}, reviewed ${age(result.created_at)}`} title={result.github?.pr_title || "Pasted diff"}>
            <div className="comb-actions">
              <CopyButton content={decisionMarkdown(result)} label="Copy the decision" onError={app.setError} />
              <button className="comb-button" data-small onClick={() => saveFile(`trustgate-${result.id}.html`, "text/html", decisionPage(result))} type="button">Save as a page</button>
              <OutsideLink href={result.github?.pr_url}>Open on GitHub</OutsideLink>
              {IN_TENDWRIGHT && result.failguard_candidate_id ? <a className="comb-button" data-small href={`/apps/repo-memory/?tab=failguard&candidate=${encodeURIComponent(result.failguard_candidate_id)}`}>Teach FailGuard</a> : null}
            </div>
          </PanelHead>
          <Gate result={result} />
        </Panel>
        <RelatedWork about={{ repo: result.repo, number: result.github?.pr_number }} product="trust-gate" />
        <Files key={result.id} result={result} />
        <div className="comb-split">
          <FindingsPanel app={app} config={config} />
          <div className="comb-stack"><Numbers result={result} />{result.github_report ? <ReportPanel onError={app.setError} report={result.github_report} /> : null}</div>
        </div>
        {result.repo_memory_context ? <Memory context={result.repo_memory_context} /> : null}
      </> : <Panel><PanelHead title="Nothing at the gate" /><EmptyNote><span>{app.repository ? `No diff for ${app.repository} has been reviewed yet.` : "Choose a pull request, or paste a diff. Pasted diffs need no GitHub token."}</span><button className="comb-button" data-small onClick={() => app.setActiveTab("sources")} type="button">Choose a diff</button></EmptyNote></Panel>}
      <TokenHelp health={health} missing="Add a GitHub token that can read pull requests. You can review a pasted diff without one." refused="GitHub did not accept the token. You can still review a pasted diff." />
    </>
  );
}

