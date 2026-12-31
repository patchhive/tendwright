import { useCallback, useEffect, useState } from "react";
import { pageAfterSignIn, readSession, type Session } from "@patchhivehq/ui/tendwright";

import { Home } from "./home";
import { Setup } from "./setup";
import { SignIn } from "./sign-in";

type View = Session | { state: "checking" | "unreachable" };

/** Tendwright's front page: setup until there is a key, then sign-in, then home. */
export function Front() {
  const [view, setView] = useState<View>({ state: "checking" });

  const enter = useCallback(() => {
    const next = pageAfterSignIn(window.location.search, window.location.origin);
    if (next) window.location.replace(next);
    else setView({ state: "signed-in" });
  }, []);

  useEffect(() => {
    readSession().then(
      (session) => (session.state === "signed-in" ? enter() : setView(session)),
      () => setView({ state: "unreachable" }),
    );
  }, [enter]);

  switch (view.state) {
    case "checking":
      return <p className="front-wait">Opening Tendwright…</p>;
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
      return <Home />;
  }
}
