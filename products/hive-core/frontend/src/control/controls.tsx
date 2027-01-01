// The rules of the suite: what is stopped, which repositories are off limits, and how much may
// be open at once. Changes stay a draft until someone saves them, and a refresh keeps the draft.
import { useState } from "react";
import { RotateCcw, Save } from "lucide-react";
import { PanelTabs } from "@patchhivehq/ui";

import { fetchGovernance, fetchPrBudgets, fetchRepositoryPolicies, fetchSettings, savePrBudgets, saveRepositoryPolicies, saveResourcePolicy, saveSettings, type PrBudgetStatus, type RepositoryPoliciesResponse, type ResourcePolicy, type SettingsResponse } from "@/lib/control-plane";
import { fetchEmergencyStop } from "@/lib/emergency-stop";
import { messageOf, tell } from "@/shell/notices";
import { remember } from "@/shell/session-log";
import { EmergencyPanel } from "./controls-emergency";
import { Health } from "./controls-health";
import { Budgets, Repositories } from "./controls-rules";
import { ProductSettings, SuiteDefaults } from "./controls-suite";
import { Authority, Limits, pausesOf } from "./controls-stops";
import { Head, ReadNote, count, useRead, useRefresh } from "./parts";

/** Only what someone changed here. Everything else comes from the last read. */
export interface Draft {
  settings?: SettingsResponse;
  policies?: RepositoryPoliciesResponse["policies"];
  suiteLimit?: number;
  limits?: Record<string, number>;
  resources?: ResourcePolicy;
}

async function readRules(signal: AbortSignal) {
  const [settings, policies, budgets] = await Promise.all([fetchSettings(signal), fetchRepositoryPolicies(signal), fetchPrBudgets(signal)]);
  return { settings, policies, budgets };
}

export function withLimits(budgets: PrBudgetStatus, draft: Draft): PrBudgetStatus {
  return { ...budgets, suite_limit: draft.suiteLimit ?? budgets.suite_limit, products: budgets.products.map((item) => ({ ...item, limit: draft.limits?.[item.product] ?? item.limit })) };
}

const names = (policies: RepositoryPoliciesResponse["policies"], field: "allowlisted" | "operator_excluded") => policies.filter((policy) => policy[field]).map((policy) => policy.repository).join(", ");
const PARTS = { settings: "suite and product settings", policies: "repository rules", budgets: "pull request limits", resources: "limits on shared resources" };

/** No pause is only a permission. What may really start without a person depends on the smoke tests. */
const READY: Record<string, string> = {
  observe: "No pause is active, but automatic work is blocked", propose: "No pause is active. Automatic work can only be proposed",
  act_with_approval: "No pause is active. Automatic work needs your approval", act: "No pause is active. Automatic work may run within your limits",
};

export function Controls() {
  const rules = useRead(readRules, 20_000);
  const governance = useRead(fetchGovernance, 15_000);
  const [following, setFollowing] = useState(false);
  const emergency = useRead(fetchEmergencyStop, following ? 3_000 : 15_000);
  const held = Boolean(emergency.data?.on);
  if (held !== following) setFollowing(held);
  const refresh = useRefresh();
  const [draft, setDraft] = useState<Draft>({});
  const [tab, setTab] = useState("stops");
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState("");
  const change = (patch: Draft) => setDraft((now) => ({ ...now, ...patch }));
  const changed = [draft.settings && "settings", draft.policies && "policies", (draft.suiteLimit !== undefined || draft.limits) && "budgets", draft.resources && "resources"].filter(Boolean) as (keyof typeof PARTS)[];
  const settings = draft.settings ?? rules.data?.settings;
  const policies = draft.policies ?? rules.data?.policies.policies;
  const budgets = rules.data && withLimits(rules.data.budgets, draft);
  const stopped = pausesOf(governance.data);

  // The lists inside the suite settings are another view of the repository rules, so the
  // settings go first and carry the same rules. One after the other, or they undo each other.
  async function save() {
    if (!rules.data || !settings || !policies || !budgets) return;
    setBusy(true);
    setProblem("");
    const done: string[] = [];
    const settled = async (part: keyof typeof PARTS, write: () => Promise<unknown>, clear: (keyof Draft)[]) => {
      if (!changed.includes(part)) return;
      await write();
      done.push(PARTS[part]);
      setDraft((now) => Object.fromEntries(Object.entries(now).filter(([key]) => !clear.includes(key as keyof Draft))));
    };
    try {
      await settled("settings", () => saveSettings({ ...settings, suite_settings: { ...settings.suite_settings, repo_allowlist: names(policies, "allowlisted"), repo_denylist: names(policies, "operator_excluded") } }), ["settings"]);
      await settled("policies", () => saveRepositoryPolicies({ ...rules.data!.policies, policies }), ["policies"]);
      await settled("budgets", () => savePrBudgets(budgets), ["suiteLimit", "limits"]);
      await settled("resources", () => saveResourcePolicy(draft.resources!), ["resources"]);
      tell("good", "Saved", `${done.join(", ")}.`);
    } catch (cause) {
      const message = `${done.length ? `Saved: ${done.join(", ")}. The rest is not saved. ` : "Nothing was saved. "}${messageOf(cause)}`;
      setProblem(message);
      tell("bad", "Not everything was saved", message);
    }
    if (done.length) remember({ kind: "action", title: "Changed the rules", detail: done.join(", ") });
    await Promise.all([rules.refresh(), governance.refresh()]);
    setBusy(false);
    refresh();
  }

  const afterStop = () => { void governance.refresh(); refresh(); };
  const all = stopped.find((record) => record.target.scope === "suite");
  const title = held ? "The emergency stop is on" : !governance.data ? "Controls" : all ? "New work is paused for the whole suite" : stopped.length ? `${count(stopped.length, "pause is", "pauses are")} active` : READY[governance.data.earned_autonomy] ?? "No pause is active";
  return (
    <>
      <Head label="Controls" title={title}>Pauses, limits and repository rules. Changes apply when you save them.</Head>
      <ReadNote of="The rules" read={rules} />
      {held ? <EmergencyPanel onDone={afterStop} read={emergency} /> : null}
      <div className="section-tabs"><PanelTabs active={tab} label="Controls" onChange={setTab} tabs={[{ id: "stops", label: "Pauses and limits", count: stopped.length || undefined }, { id: "repositories", label: "Repositories", count: policies?.length }, { id: "budgets", label: "Pull requests" }, { id: "suite", label: "Suite defaults" }, { id: "products", label: "Products" }, { id: "health", label: "Health" }]} /></div>
      {tab === "stops" ? <>{held ? null : <EmergencyPanel onDone={afterStop} read={emergency} />}<Authority governance={governance} held={held} onDone={() => { void governance.refresh(); refresh(); }} /><Limits draft={draft.resources} governance={governance.data} onChange={(resources) => change({ resources })} /></> : null}
      {tab === "repositories" && rules.data && policies ? <Repositories onChange={(next) => change({ policies: next })} policies={policies} sync={rules.data.policies.public_opt_out_sync} /> : null}
      {tab === "budgets" && budgets ? <Budgets budgets={budgets} onDone={() => void rules.refresh()} onLimit={(product, limit) => (product ? change({ limits: { ...draft.limits, [product]: limit } }) : change({ suiteLimit: limit }))} /> : null}
      {tab === "suite" && settings && policies ? <SuiteDefaults allowed={names(policies, "allowlisted")} excluded={names(policies, "operator_excluded")} onChange={(next) => change({ settings: next })} settings={settings} /> : null}
      {tab === "products" && settings ? <ProductSettings onChange={(next) => change({ settings: next })} settings={settings} /> : null}
      {tab === "health" ? <Health /> : null}
      {changed.length ? (
        <div className="save-bar" role="status">
          <span><b>Unsaved changes</b><small>{problem || changed.map((part) => PARTS[part]).join(", ")}</small></span>
          <button className="comb-button" data-small disabled={busy} onClick={() => { setDraft({}); setProblem(""); void rules.refresh(); void governance.refresh(); }} type="button"><RotateCcw aria-hidden="true" size={15} />Undo</button>
          <button className="comb-button" data-main data-small disabled={busy || !rules.data} onClick={save} type="button"><Save aria-hidden="true" size={15} />{busy ? "Saving…" : "Save"}</button>
        </div>
      ) : null}
    </>
  );
}
