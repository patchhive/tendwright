import { useEffect, useState } from "react";
import { ProductIcon } from "./honeycomb.jsx";
import { Panel, PanelHead, State } from "./page-parts.jsx";
import { age } from "./product-page.jsx";
import { NEIGHBORS, entriesIn, relatedWork } from "./related-work.js";
import { suiteProduct } from "./suite-products.js";
import { IN_TENDWRIGHT, tendwrightFetch } from "./tendwright.js";

const FRESH = 20_000;
const asked = new Map();

/** Several panels on one page ask each neighbor only once. */
function listOf(neighbor) {
  const path = `/api/products/${neighbor.slug}/${neighbor.path || "history"}`;
  const before = asked.get(path);
  if (before && Date.now() - before.at < FRESH) return before.answer;
  const answer = tendwrightFetch(path).then(async (response) => {
    // A product that is switched off has nothing to say, and that is not a failure.
    if (response.status === 404) return { entries: [], neighbor };
    if (!response.ok) return { entries: [], failed: true, neighbor };
    const entries = entriesIn(neighbor, await response.json());
    return { entries: entries || [], failed: !entries, neighbor };
  }).catch(() => ({ entries: [], failed: true, neighbor }));
  asked.set(path, { answer, at: Date.now() });
  return answer;
}

/**
 * Links to what other products saved about the same thing, each to that exact run.
 * `about` is `{ repo, number }` or a list of them, and `number` is a pull request. `product`
 * is the page's own product. Draws nothing outside Tendwright, or when nobody has anything.
 */
export function RelatedWork({ about, product, title = "Elsewhere in Tendwright" }) {
  const subjects = (Array.isArray(about) ? about : [about]).filter((one) => one?.repo);
  const key = JSON.stringify(subjects);
  const [lists, setLists] = useState([]);
  useEffect(() => {
    let current = true;
    if (!IN_TENDWRIGHT || key === "[]") return undefined;
    Promise.all(NEIGHBORS.map(listOf)).then((answers) => { if (current) setLists(answers); });
    return () => { current = false; };
  }, [key]);
  const rows = relatedWork(subjects, lists, product);
  const failed = [...new Set(lists.filter((list) => list.failed && list.neighbor.slug !== product).map((list) => suiteProduct(list.neighbor.slug).name))];
  if (!rows.length && !failed.length) return null;
  return (
    <Panel>
      <PanelHead note="What the other specialists saved about the same pull request or repository. Each link opens that exact answer." title={title} />
      <ul className="comb-related">
        {rows.map((row) => {
          const suite = suiteProduct(row.neighbor.slug);
          return (
            <li data-product={suite.slug} key={`${row.neighbor.name || suite.slug}-${row.id}`}>
              <a href={row.address}><ProductIcon product={suite} size={20} /><span><b>{row.neighbor.name || suite.name}</b><small>{row.subject}, {age(row.when)}</small></span><State tone={row.tone}>{row.label}</State></a>
            </li>
          );
        })}
      </ul>
      {failed.length ? <p className="comb-fine">{failed.join(", ")} did not answer, so links may be missing.</p> : null}
    </Panel>
  );
}
