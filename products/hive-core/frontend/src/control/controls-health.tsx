import { Facts, OutsideLink, Panel, PanelHead, State } from "@patchhivehq/ui";

import { describeRuns, fetchDiagnostics, fetchFleetRuntime, type ProductRuntimeDetail, type RuntimeObservation } from "@/lib/control-plane";
import { ProductMark, ReadNote, count, useRead, when, words } from "./parts";

const LEVELS: Record<string, string> = { ok: "good", info: "neutral", warn: "warn", error: "bad" };
const STATUS: Record<string, string> = { online: "good", degraded: "warn", offline: "bad" };
const seen = <T,>(evidence: RuntimeObservation<T>, text: (value: T) => string = String) => (evidence.state === "observed" ? text(evidence.value) : `${words(evidence.state)}: ${evidence.reason}`);

function Contract({ product }: { product: ProductRuntimeDetail }) {
  const { health } = product;
  const failed = product.contract_checks.filter((check) => !check.ok).length;
  return (
    <details className="suite-run" data-product={product.slug}>
      <summary><span className="comb-row-mark"><ProductMark slug={product.slug} /></span><span><b>{product.title}</b><small>{[product.auth_mode, product.machine_auth_configured ? "HiveCore is authorized" : "HiveCore is not authorized", product.contract_checks.length ? (failed ? `${failed} of ${count(product.contract_checks.length, "check")} failed` : `${count(product.contract_checks.length, "check")} passed`) : ""].filter(Boolean).join(", ")}</small></span><State tone={STATUS[product.status] ?? "neutral"}>{words(product.status)}</State></summary>
      <Facts facts={[["Health", seen(health.health_endpoint, (value) => `${seen(value.reported_status)}, in ${value.latency_ms} ms`)], ["Version", seen(health.version)], ["Database", seen(health.database_ok, (value) => (value ? "healthy" : "failed"))], ["Startup checks", seen(health.startup_checks, (value) => `${count(value.errors, "error")}, ${count(value.warnings, "warning")}, ${value.infos} notes`)], ["Actions", seen(health.capabilities, (value) => String(value.action_count))], ["Runs", describeRuns(health)], ["Checked", when(health.checked_at)]]} />
      {product.contract_checks.length ? <ul className="comb-evidence">{product.contract_checks.map((check) => <li key={check.id}><State tone={check.ok ? "good" : "warn"}>{check.ok ? "passed" : words(check.status)}</State> <span className="comb-path">{check.path}</span><p>{check.error || check.label}</p></li>)}</ul> : null}
      <div className="comb-actions">{product.frontend_url ? <OutsideLink href={product.frontend_url}>Open page</OutsideLink> : null}{product.api_url ? <OutsideLink href={`${product.api_url.replace(/\/$/, "")}/health`}>Health endpoint</OutsideLink> : null}</div>
    </details>
  );
}

export function Health() {
  const diagnostics = useRead(fetchDiagnostics, 30_000);
  const fleet = useRead(fetchFleetRuntime, 30_000);
  const data = diagnostics.data;
  const level = (name: string) => data?.startup.filter((check) => check.level === name).length ?? 0;
  const good = data && data.suite.status === "ok" && data.hiveCore.status === "ok" && data.hiveCore.db_ok && !level("error");
  return (
    <>
      <Panel>
        <PanelHead note="HiveCore's own self-checks" title={!data ? "HiveCore" : good ? "HiveCore is healthy" : "HiveCore needs attention"} />
        <ReadNote of="HiveCore's health" read={diagnostics} />
        {data ? <>
          <Facts facts={[["Backend", `${data.suite.status}, ${data.suite.enabled_products} products in use`], ["HiveCore", `${data.hiveCore.status}, version ${data.hiveCore.version}`], ["Database", data.hiveCore.db_ok ? data.hiveCore.db_path : "Failed"], ["Startup", `${count(level("error"), "error")}, ${count(level("warn"), "warning")}`], ["Repository rules", data.hiveCore.repository_policy_count], ["Pull request limit", data.hiveCore.suite_pr_limit]]} />
          {data.startup.length ? <ul className="comb-evidence comb-after">{data.startup.map((check, index) => <li key={index}><State tone={LEVELS[check.level]}>{check.level}</State> {check.msg}{check.code ? <p className="comb-fine comb-path">{check.code}: {check.status ?? "unknown"}</p> : null}</li>)}</ul> : null}
        </> : null}
      </Panel>
      <Panel><PanelHead note="Results of the latest check of each product" title="Product health" /><ReadNote of="The products" read={fleet} />{fleet.data?.length === 0 ? <p className="comb-fine">No product has been checked yet.</p> : fleet.data?.map((product) => <Contract key={product.slug} product={product} />)}</Panel>
    </>
  );
}
