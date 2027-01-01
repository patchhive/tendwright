import { useMemo, useState } from "react";
import { Sparkles } from "lucide-react";

import { summarizeIncident } from "@/lib/ai.functions";
import type { Incident } from "@/lib/hive-extra";
import { wordDiff } from "@/lib/word-diff";
import { messageOf, tell } from "@/shell/notices";
import { remember } from "@/shell/session-log";

/** An AI drafts it from what is known, and a person decides what stays. */
export function Postmortem({ incident, name }: { incident: Incident; name: string }) {
  const [draft, setDraft] = useState("");
  const [original, setOriginal] = useState("");
  const [accepted, setAccepted] = useState(false);
  const [compare, setCompare] = useState<"" | "inline" | "split">("");
  const [busy, setBusy] = useState(false);
  const closed = Boolean(incident.to);
  const edited = Boolean(original) && draft !== original;
  const parts = useMemo(() => (compare && edited ? wordDiff(original, draft) : []), [compare, draft, edited, original]);

  async function write() {
    setBusy(true);
    try {
      const { model, text } = await summarizeIncident({
        product_name: name, severity: incident.severity, summary: incident.summary, closed, resolution: incident.resolution,
        opened_minutes_ago: Math.round((Date.now() - Date.parse(incident.from)) / 60_000),
      });
      setDraft(text);
      setOriginal(text);
      setAccepted(false);
      setCompare("");
      remember({ kind: "ai", title: "Drafted a postmortem", detail: `${name}, by ${model}` });
    } catch (cause) {
      tell("bad", "There is no draft", messageOf(cause));
    } finally {
      setBusy(false);
    }
  }
  function accept() {
    setAccepted(true);
    remember({ kind: "ai", title: "Accepted a postmortem", detail: `${name}. ${draft}`, diff: edited ? { before: original, after: draft } : undefined });
    tell("good", "Accepted", "It is in this tab's list in the change log. Copy it if you want to keep it, because the server does not save postmortems.");
  }

  if (!original) return <div><button className="comb-button" data-small disabled={busy} onClick={write} type="button"><Sparkles aria-hidden="true" size={14} />{busy ? "Writing…" : closed ? "Draft a postmortem" : "Draft a status note"}</button></div>;
  const piece = (type: "add" | "del") => parts.filter((part) => part.type !== (type === "add" ? "del" : "add")).map((part, index) => (part.type === "eq" ? <span key={index}>{part.text}</span> : part.type === "add" ? <ins key={index}>{part.text}</ins> : <del key={index}>{part.text}</del>));
  return (
    <div className="postmortem">
      <p className="comb-fine">{accepted ? `You accepted this${edited ? " with your changes" : ""}.` : closed ? "A draft by an AI. Change what is wrong, then accept it." : "A draft by an AI. You can edit and accept one when the incident has ended."}</p>
      {compare && edited ? compare === "split" ? <div className="comb-pair"><div><h4>The draft</h4><p className="diff">{piece("del")}</p></div><div><h4>Yours</h4><p className="diff">{piece("add")}</p></div></div>
        : <p className="diff">{parts.map((part, index) => (part.type === "eq" ? <span key={index}>{part.text}</span> : part.type === "add" ? <ins key={index}>{part.text}</ins> : <del key={index}>{part.text}</del>))}</p>
        : closed && !accepted ? <textarea aria-label="Postmortem" className="comb-input" onChange={(event) => setDraft(event.target.value)} rows={Math.min(12, Math.max(4, draft.split("\n").length + 2))} value={draft} /> : <p className="diff">{draft}</p>}
      <div className="comb-actions">
        {closed && !accepted ? <button className="comb-button" data-main data-small disabled={!draft.trim()} onClick={accept} type="button">Accept</button> : null}
        {edited ? <button className="comb-button" data-small onClick={() => setCompare(compare ? "" : "inline")} type="button">{compare ? "Back to the text" : "Compare with the draft"}</button> : null}
        {edited && compare ? <button className="comb-button" data-small onClick={() => setCompare(compare === "split" ? "inline" : "split")} type="button">{compare === "split" ? "In one text" : "Side by side"}</button> : null}
        {accepted ? null : <button className="comb-button" data-small disabled={busy} onClick={write} type="button">{busy ? "Writing…" : "Write another"}</button>}
        {accepted ? null : <button className="comb-button" data-small onClick={() => { setDraft(""); setOriginal(""); setCompare(""); }} type="button">Discard</button>}
      </div>
    </div>
  );
}
