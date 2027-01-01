import { useEffect, useRef, useState } from "react";
import { readJson } from "./use-product-app.js";

/**
 * Reads several saved runs in full, because the list of runs has only their summaries.
 * `entries` are items of that list and `result` is the run on the page, which is not read again.
 * A run that cannot be read is counted in `failed`, so the page can say so.
 */
export function useSavedRuns({ apiBase, entries, fetcher, result }) {
  const known = useRef(new Map());
  const [loaded, setLoaded] = useState({ runs: [], failed: 0, loading: true });
  const wanted = entries.map((entry) => entry.id).join(",");
  useEffect(() => {
    let current = true;
    if (!result) return undefined;
    known.current.set(result.id, result);
    const ids = wanted ? wanted.split(",") : [result.id];
    setLoaded((before) => ({ ...before, loading: true }));
    Promise.all(ids.map(async (id) => {
      if (!known.current.has(id)) await fetcher(`${apiBase}/history/${encodeURIComponent(id)}`).then(readJson).then((run) => known.current.set(id, run)).catch(() => {});
      return known.current.get(id);
    })).then((runs) => { if (current) setLoaded({ runs: runs.filter(Boolean), failed: runs.filter((run) => !run).length, loading: false }); });
    return () => { current = false; };
  }, [apiBase, fetcher, result, wanted]);
  return loaded;
}
