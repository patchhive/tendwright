import { Row, State } from "@patchhivehq/ui";

function tone(value) {
  const word = String(value || "").toLowerCase();
  if (word.includes("safe") || word === "attempt" || word === "high") return "good";
  if (word.includes("skip") || word === "low") return "bad";
  if (word.includes("review") || word === "medium") return "warn";
  return "neutral";
}

export function ScoutReport({ report }) {
  const { candidates = [], top_candidate: top } = report;
  return (
    <div className="reaper-report">
      <div className="reaper-states"><State tone={tone(report.recommendation)}>{report.recommendation || "No recommendation"}</State><State tone={tone(report.success_band)}>{report.success_band ? `${report.success_band} chance of success` : "Chance of success unknown"}</State></div>
      <p>{report.summary || "The Scout wrote no summary."}</p>
      {top?.title ? <div><h3>Best candidate: {top.title}</h3><p className="comb-fine">{top.repo}{top.score == null ? "" : `, ${top.score} / 100`}</p><p>{top.why}</p></div> : null}
      <div><h3>Risk</h3><p>{report.risk || "The Scout named no risk."}</p></div>
      {candidates.length ? <div><h3>Shortlist</h3>{candidates.map((candidate, index) => <Row detail={<>{candidate.repo}{candidate.score == null ? "" : `, ${candidate.score} / 100`}<br />{candidate.reason}</>} end={<State tone={tone(candidate.call)}>{candidate.call || "review"}</State>} key={`${candidate.repo}-${candidate.title}-${index}`} title={candidate.title || "Untitled"} />)}</div> : null}
      <details><summary>The Scout's answer as it came</summary><pre className="comb-pre">{JSON.stringify(report, null, 2)}</pre></details>
    </div>
  );
}
