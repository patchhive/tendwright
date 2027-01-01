// The gate, its limits and the map of files.
import { State } from "@patchhivehq/ui";
import { budgets, causes, fileMap, plural, tidy, verdictOf } from "./review.js";

const TONES = { block: "bad", warn: "warn", safe: "good" };
export const fileTone = (file) => TONES[file.status] || "neutral";
const RAISED = { open: -58, half: -26, closed: 0 };

function Portcullis({ gate, tone }) {
  return (
    <svg aria-hidden="true" className="portcullis" data-tone={tone} viewBox="0 0 120 110">
      <defs><clipPath id="gate-opening"><path d="M22 104V46a38 38 0 0 1 76 0v58Z" /></clipPath></defs>
      <path className="portcullis-light" d="M22 104V46a38 38 0 0 1 76 0v58Z" />
      <g clipPath="url(#gate-opening)"><path className="portcullis-bars" d="M32 -20V98l3 5 3-5V-20M46.7 -20V98l3 5 3-5V-20M61.3 -20V98l3 5 3-5V-20M76 -20V98l3 5 3-5V-20M20 24H100M20 50H100M20 76H100" style={{ transform: `translateY(${RAISED[gate]}px)` }} /></g>
      <path className="portcullis-wall" d="M22 104V46a38 38 0 0 1 76 0v58M10 104H32M88 104H110" />
    </svg>
  );
}

export function Gate({ result }) {
  const verdict = verdictOf(result);
  const why = causes(result);
  return (
    <div className="gate">
      <div><Portcullis gate={verdict.gate} tone={verdict.tone} /><State tone={verdict.tone}>{verdict.label}</State><p className="comb-fine">Risk <b>{result.risk_score ?? "unknown"}</b> of 100</p></div>
      <div className="gate-why">
        <p>{tidy(result.summary)}</p>
        {why.length ? <ol>{why.map((finding) => <li data-tone={TONES[finding.severity]} key={finding.key || finding.label}><b>{finding.label}</b><span>{finding.detail}</span>{finding.evidence?.length ? <small>{finding.evidence.slice(0, 2).join(" · ")}{finding.evidence.length > 2 ? `, and ${finding.evidence.length - 2} more` : ""}</small> : null}</li>)}</ol> : null}
      </div>
      <div className="budgets">
        <h3>Limits of this repository</h3>
        {budgets(result).map(({ label, limit, most, over, share, used }) => (
          <div data-tone={over ? "warn" : "neutral"} key={label}><span>{label}</span><b>{used}<small> of {most}</small></b><i><i style={{ width: `${share * 100}%` }} /><u style={{ left: `${limit * 100}%` }} /></i>{over ? <em>{used - most} over</em> : null}</div>
        ))}
        {budgets(result).length ? null : <p className="comb-fine">The limits were not saved with this review.</p>}
      </div>
    </div>
  );
}

export function FileMap({ chosen, files, onChoose }) {
  const nameOf = (file) => {
    const name = file.path.split("/").pop();
    return files.some((other) => other !== file && other.path.split("/").pop() === name) ? file.path.split("/").slice(-2).join("/") : name;
  };
  return (
    <div aria-label="Changed files" className="file-map" role="group">
      {fileMap(files, 2.6).map(({ file, height, left, top, width }) => (
        <button aria-label={`${file.path}: ${verdictOf({ recommendation: file.status }).label.toLowerCase()}, ${plural(file.additions, "line")} added and ${file.deletions} removed`} aria-pressed={file.path === chosen} data-generated={file.generated || undefined} data-tone={fileTone(file)} key={file.path} onClick={() => onChoose(file.path)} style={{ left: `${left}%`, top: `${top}%`, width: `${width}%`, height: `${height}%` }} title={`${file.path}\n+${file.additions} -${file.deletions}`} type="button">
          {width > 9 && height > 15 ? <><b>{nameOf(file)}</b><small>+{file.additions} -{file.deletions}</small></> : null}
        </button>
      ))}
    </div>
  );
}
