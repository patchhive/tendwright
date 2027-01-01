import { useState } from "react";
import { KeyRound, RefreshCw } from "lucide-react";
import { Panel, PanelHead, State } from "@patchhivehq/ui";

import { provisionThroughHiveCore } from "@/lib/dispatch";
import { TOKEN_STATE_LABEL, fetchTokenStatuses, type TokenState, type TokenStatus } from "@/lib/token-status";
import { tell } from "@/shell/notices";
import { remember } from "@/shell/session-log";
import { ProductMark, ReadNote, count, useRead, useRefresh } from "./parts";

const TONES: Record<TokenState, string> = { broker: "neutral", built_in: "good", healthy: "good", legacy: "warn", expiring: "warn", expired: "bad", missing: "bad", rate_limited: "warn", unsupported: "neutral", unreachable: "neutral" };
/** These say nothing about what the token allows. */
const SILENT: TokenState[] = ["broker", "built_in", "unsupported", "rate_limited", "unreachable"];
const DISPATCH = "actions:dispatch";
const cannot = (row: TokenStatus) => !SILENT.includes(row.state) && !row.scopes.includes(DISPATCH);
const day = (value: string) => new Date(value).toLocaleDateString([], { dateStyle: "medium" });

export function Tokens() {
  const read = useRead(fetchTokenStatuses, 30_000);
  const refresh = useRefresh();
  const [busy, setBusy] = useState("");
  const rows = read.data ?? [];
  const blocked = rows.filter(cannot).length;
  const silent = rows.filter((row) => row.state === "unreachable" || row.state === "rate_limited").length;
  async function renew(row: TokenStatus) {
    setBusy(row.slug);
    const result = await provisionThroughHiveCore(row.slug);
    tell(result.ok ? "good" : "bad", result.ok ? `${row.productName} has a new token` : `${row.productName} got no token`, result.message);
    if (result.ok) remember({ kind: "action", title: "Made a service token", detail: row.productName });
    setBusy("");
    void read.refresh();
    refresh();
  }
  return (
    <Panel>
      <PanelHead note="HiveCore makes them, and each product keeps its own. You only see their state here, never a token." title={!read.data ? "Service tokens" : blocked ? `HiveCore cannot send work to ${count(blocked, "product")}` : silent ? `${count(silent, "product")} did not say what HiveCore may send` : "HiveCore can send work to every product that takes it"} />
      <ReadNote of="Token states" read={read} />
      <div className="tokens">{rows.map((row) => (
        <article data-product={row.slug} key={row.productId}>
          <header><span className="comb-row-mark"><ProductMark slug={row.slug} /></span><h3>{row.productName}</h3><State tone={TONES[row.state]}>{TOKEN_STATE_LABEL[row.state]}</State></header>
          <p>{row.detail}</p>
          {row.knownScopes.length && !["broker", "built_in"].includes(row.state) ? <ul aria-label="What it allows">{row.knownScopes.map((scope) => <li className="comb-pill" data-off={row.scopes.includes(scope) ? undefined : "true"} key={scope}>{scope}{row.scopes.includes(scope) ? "" : ": no"}</li>)}</ul> : null}
          <p className="comb-fine">{[row.name, row.rotatedAt && `renewed ${day(row.rotatedAt)}`, row.expiresAt && `runs out ${day(row.expiresAt)}`, row.fingerprint && `fingerprint ${row.fingerprint}`, cannot(row) && "HiveCore cannot send it work"].filter(Boolean).join(", ")}</p>
          {["missing", "legacy", "expired", "expiring"].includes(row.state) ? <button className="comb-button" data-small disabled={Boolean(busy)} onClick={() => void renew(row)} type="button">{row.state === "missing" ? <KeyRound aria-hidden="true" size={14} /> : <RefreshCw aria-hidden="true" size={14} />}{busy === row.slug ? "Working…" : row.state === "missing" ? "Make a token" : "Renew it"}</button> : null}
        </article>
      ))}</div>
    </Panel>
  );
}
