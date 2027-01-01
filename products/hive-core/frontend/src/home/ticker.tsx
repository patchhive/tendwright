import { useEffect, useState } from "react";
import { Pause, Play } from "lucide-react";
import { State, age } from "@patchhivehq/ui";

import type { Entry } from "./overview";

const EACH = 6_000;
const still = () => window.matchMedia("(prefers-reduced-motion: reduce)").matches;

/** The newest runs, one at a time. It stands still for someone who asked for less motion. */
export function Ticker({ entries }: { entries: Entry[] }) {
  const [at, setAt] = useState(0);
  const [moving, setMoving] = useState(() => !still());
  const turns = entries.length > 1;
  useEffect(() => {
    if (!moving || !turns) return undefined;
    const timer = setInterval(() => { if (!document.hidden) setAt((now) => now + 1); }, EACH);
    return () => clearInterval(timer);
  }, [moving, turns]);
  const entry = entries[at % entries.length];
  if (!entry) return null;
  return (
    <div className="ticker" data-product={entry.product}>
      <b>Latest</b>
      <a href={entry.href}>{entry.title}</a>
      <span>{[entry.detail, entry.at && age(entry.at)].filter(Boolean).join(", ")}</span>
      <State tone={entry.tone}>{entry.state}</State>
      {turns ? <button aria-label={moving ? "Hold this run" : "Go on through the newest runs"} className="comb-icon-button" onClick={() => setMoving(!moving)} type="button">{moving ? <Pause aria-hidden="true" size={15} /> : <Play aria-hidden="true" size={15} />}</button> : null}
    </div>
  );
}
