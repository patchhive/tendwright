import { useCallback, useEffect, useMemo, useState } from "react";
import { CircleDot, Gauge, RefreshCw, ShieldCheck } from "lucide-react";
import { createApiFetcher, useApiKeyAuth } from "@patchhivehq/product-shell/auth";
import { AppFrame, Facts, Hero, Panel, PanelHead, ProductLoginScreen, ProductShell, StartupPanel, V3_TEXT } from "@patchhivehq/ui";
import { API } from "./config.js";

const config = {
  icon: CircleDot,
  name: "__PRODUCT_TITLE__",
  productKey: "__PRODUCT_SLUG__",
  subtitle: "__PRODUCT_TAGLINE__",
};
const SECTIONS = [
  { id: "workspace", label: "Workspace", icon: Gauge },
  { id: "checks", label: "Checks", icon: ShieldCheck },
];

/*
 * A starting point in the Honeycomb look. Once the backend has runs, its history and a form,
 * give `ProductPage` a config and a `Workspace` instead of growing this file. The workspace
 * needs a view that only this product could have: see docs/specialist-ui-architecture.md.
 */
export default function App() {
  const auth = useApiKeyAuth({ apiBase: API, storageKey: "__PRODUCT_SLUG___api_key" });
  const fetcher = useMemo(() => createApiFetcher(auth.apiKey), [auth.apiKey]);
  const [section, setSection] = useState("workspace");
  const [health, setHealth] = useState({});
  const [checks, setChecks] = useState([]);
  const [overview, setOverview] = useState(null);
  const [error, setError] = useState("");
  const [loading, setLoading] = useState(false);

  const refresh = useCallback(async () => {
    setError("");
    setLoading(true);
    try {
      const read = async (path) => {
        const response = await fetcher(`${API}/${path}`);
        if (!response.ok) throw new Error("The starter backend returned an error.");
        return response.json();
      };
      const [nextHealth, nextChecks, nextOverview] = await Promise.all(["health", "startup/checks", "overview"].map(read));
      setHealth(nextHealth);
      setChecks(nextChecks.checks || []);
      setOverview(nextOverview);
    } catch (requestError) {
      setError(requestError.message || "Cannot reach the backend.");
    } finally {
      setLoading(false);
    }
  }, [fetcher]);

  useEffect(() => {
    if (!auth.needsAuth && auth.checked) void refresh();
  }, [auth.checked, auth.needsAuth, refresh]);

  if (!auth.checked) return <ProductShell productKey={config.productKey}><div className={`grid min-h-screen place-items-center ${V3_TEXT.mute}`}>Connecting…</div></ProductShell>;
  if (auth.needsAuth) return <ProductLoginScreen apiBase={API} auth={auth} config={config} />;

  const home = section === "workspace";
  return (
    <AppFrame activeSection={section} header={<div className="comb-target">{config.name}</div>} icon={config.icon} name={config.name} onSection={setSection} onSignOut={auth.logout} productKey={config.productKey} sections={SECTIONS}>
      <main className="comb-main">
        <Hero
          actions={<button className="comb-button" data-main disabled={loading} onClick={refresh} type="button"><RefreshCw aria-hidden="true" size={15} />{loading ? "Refreshing…" : "Refresh"}</button>}
          compact={!home}
          icon={config.icon}
          label={`PatchHive / ${config.subtitle}`}
          title={home ? config.name : "Checks"}
        >{home ? overview?.message || config.subtitle : null}</Hero>
        {error ? <div className="comb-notice" data-tone="bad" role="alert">{error}</div> : null}
        {home ? (
          <Panel>
            <PanelHead note="Replace this with the view that only this product could have" title="Server" />
            <Facts facts={[["Status", health.status || "Unknown"], ["Database", health.db_ok === undefined ? "Unknown" : health.db_ok ? "Ready" : "Not available"]]} />
          </Panel>
        ) : <StartupPanel checks={checks} loading={loading} onRefresh={refresh} />}
        <footer className="comb-footer"><b>{config.name} by PatchHive</b><span>{config.subtitle}</span><span>Autonomous maintenance suite</span></footer>
      </main>
    </AppFrame>
  );
}
