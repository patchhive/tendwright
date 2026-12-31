import { useCallback, useEffect, useState } from "react";
import { workspaceToReopen } from "@patchhivehq/ui/sidebar-store";
import { productAddress } from "@patchhivehq/ui/suite-products";
import type { SuiteHome } from "@patchhivehq/ui/suite-home";
import { pageAfterSignIn, readSession, tendwrightJson, type Session } from "@patchhivehq/ui/tendwright";

import { BrandFrame } from "./frame";
import { Home } from "./home";
import { Setup } from "./setup";
import { GitHubStep } from "./setup-github";
import { SignIn } from "./sign-in";

/** Where someone worked last, if that specialist is still in use. */
async function lastWorkspace(): Promise<string | null> {
  const slug = workspaceToReopen(window.location);
  if (!slug) return null;
  try {
    const { data } = await tendwrightJson<{ data: SuiteHome }>("/api/products/hive-core/home");
    return data.products.some((product) => product.slug === slug && product.enabled) ? productAddress(slug) : null;
  } catch {
    return null;
  }
}

type View = Session | { state: "checking" | "unreachable" } | { state: "busy"; waitSeconds: number };

/** Tendwright's front page: setup until there is a key, then sign-in, then home. */
export function Front() {
  const [view, setView] = useState<View>({ state: "checking" });

  const enter = useCallback(async () => {
    const next = pageAfterSignIn(window.location.search, window.location.origin) ?? (await lastWorkspace());
    if (next) window.location.replace(next);
    else setView({ state: "signed-in" });
  }, []);

  useEffect(() => {
    readSession().then(
      (session) => (session.state === "signed-in" ? enter() : setView(session)),
      ({ waitSeconds }: { waitSeconds?: number }) => setView(waitSeconds ? { state: "busy", waitSeconds } : { state: "unreachable" }),
    );
  }, [enter]);

  useEffect(() => {
    if (view.state !== "busy") return undefined;
    const timer = setTimeout(() => window.location.reload(), view.waitSeconds * 1000);
    return () => clearTimeout(timer);
  }, [view]);

  switch (view.state) {
    case "checking":
      return <p className="front-wait">Opening Tendwright…</p>;
    case "busy":
      return (
        <main className="front-wait" role="status">
          <h1>Tendwright needs a moment</h1>
          <p>It had too many requests in the last minute. This page tries again in {view.waitSeconds} seconds.</p>
        </main>
      );
    case "unreachable":
      return (
        <main className="front-wait" role="alert">
          <h1>Tendwright does not answer</h1>
          <p>Check that it is running, then try again.</p>
          <button className="button button-main" onClick={() => window.location.reload()} type="button">
            Try again
          </button>
        </main>
      );
    case "new":
      return <Setup onDone={enter} setupCodeRequired={view.setupCodeRequired} />;
    case "signed-out":
      return <SignIn onDone={enter} />;
    default:
      if (new URLSearchParams(window.location.search).get("setup") === "github") {
        return <BrandFrame><GitHubStep onDone={() => window.location.assign("/#home")} /></BrandFrame>;
      }
      return <Home />;
  }
}
