import { useMemo } from "react";
import { Skull } from "lucide-react";
import { createApiFetcher, useApiKeyAuth } from "@patchhivehq/product-shell/auth";
import { ProductLoginScreen, ProductShell, V3_TEXT } from "@patchhivehq/ui";
import { API } from "./config.js";
import Page from "./page.jsx";

const PRODUCT = { productKey: "repo-reaper", name: "RepoReaper", subtitle: "autonomous patch execution", icon: Skull };

export default function App() {
  const auth = useApiKeyAuth({ apiBase: API, storageKey: "repo-reaper_api_key" });
  const fetcher = useMemo(() => createApiFetcher(auth.apiKey), [auth.apiKey]);
  if (!auth.checked) return <ProductShell productKey="repo-reaper"><div className={`grid min-h-screen place-items-center ${V3_TEXT.mute}`}>Connecting…</div></ProductShell>;
  if (auth.needsAuth) return <ProductLoginScreen apiBase={API} auth={auth} config={PRODUCT} />;
  return <Page fetcher={fetcher} onSignOut={auth.logout} />;
}
