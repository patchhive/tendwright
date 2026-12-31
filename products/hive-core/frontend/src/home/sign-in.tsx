import { useState, type FormEvent } from "react";
import { signIn } from "@patchhivehq/ui/tendwright";

import { BrandFrame, Problem, messageOf } from "./frame";

export function SignIn({ onDone }: { onDone: () => void }) {
  const [key, setKey] = useState("");
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState("");

  async function submit(event: FormEvent) {
    event.preventDefault();
    setBusy(true);
    setProblem("");
    try {
      await signIn(key);
      onDone();
    } catch (cause) {
      setProblem(messageOf(cause));
      setBusy(false);
    }
  }

  return (
    <BrandFrame>
      <form className="step" onSubmit={submit}>
        <h1>Sign in to Tendwright</h1>
        <p>One key opens every specialist. You stay signed in on this browser.</p>
        <label className="field">
          <span>Tendwright key</span>
          <input
            autoComplete="current-password"
            autoFocus
            className="input"
            onChange={(event) => setKey(event.target.value)}
            placeholder="ph-suite-…"
            type="password"
            value={key}
          />
        </label>
        <Problem>{problem}</Problem>
        <div>
          <button className="button button-main" disabled={busy || !key.trim()} type="submit">
            {busy ? "Signing in…" : "Sign in"}
          </button>
        </div>
      </form>
    </BrandFrame>
  );
}
