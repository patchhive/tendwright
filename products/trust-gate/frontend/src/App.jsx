import { useMemo } from "react";
import { createApiFetcher, useApiKeyAuth } from "@patchhivehq/product-shell/auth";
import { ProductLoginScreen, ProductPage, ProductShell, V3_TEXT } from "@patchhivehq/ui";
import { API } from "./config.js";
import { config } from "./product.js";
import { oldAddress } from "./review.js";

const moved = oldAddress(window.location.href);
if (moved) window.history.replaceState({}, "", moved);

export default function App() {
  const auth = useApiKeyAuth({ apiBase: API, storageKey: "trust-gate_api_key" });
  const fetcher = useMemo(() => createApiFetcher(auth.apiKey), [auth.apiKey]);
  if (!auth.checked) return <ProductShell productKey={config.productKey}><div className={`min-h-screen grid place-items-center ${V3_TEXT.mute}`}>Connecting…</div></ProductShell>;
  if (auth.needsAuth) return <ProductLoginScreen apiBase={API} auth={auth} config={config} />;
  return <ProductPage apiBase={API} auth={auth} config={config} fetcher={fetcher} />;
}
