import { useEffect, useRef, useState, type FormEvent } from "react";
import { createKey } from "@patchhivehq/ui/tendwright";

import { Problem, messageOf } from "./frame";

export function KeyStep({ setupCodeRequired, onDone }: { setupCodeRequired: boolean; onDone: () => void }) {
  const [code, setCode] = useState("");
  const [key, setKey] = useState("");
  const [saved, setSaved] = useState(false);
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState("");

  // The key is gone for good once the page is, so leaving asks first.
  useEffect(() => {
    if (!key || saved) return;
    const ask = (event: BeforeUnloadEvent) => event.preventDefault();
    window.addEventListener("beforeunload", ask);
    return () => window.removeEventListener("beforeunload", ask);
  }, [key, saved]);

  async function create(event: FormEvent) {
    event.preventDefault();
    setBusy(true);
    setProblem("");
    try {
      setKey(await createKey(code));
    } catch (cause) {
      setProblem(messageOf(cause));
    } finally {
      setBusy(false);
    }
  }

  return (
    <section className="step">
      <h1>Welcome. Let’s set up Tendwright.</h1>
      {key ? (
        <NewKey onDone={onDone} saved={saved} setSaved={setSaved} value={key} />
      ) : (
        <form className="step" onSubmit={create}>
          {setupCodeRequired ? (
            <>
              <p>
                Tendwright is already running. The setup code proves this server is yours. You will find it in the
                server log.
              </p>
              <div className="field">
                <label htmlFor="setup-code">Setup code</label>
                <div className="field-row">
                  <input
                    autoComplete="off"
                    autoFocus
                    className="input"
                    id="setup-code"
                    onChange={(event) => setCode(event.target.value)}
                    spellCheck={false}
                    value={code}
                  />
                  <button className="button button-main" disabled={busy || !code.trim()} type="submit">
                    {busy ? "Creating…" : "Create my key"}
                  </button>
                </div>
              </div>
              <p className="hint">
                Where is it? Run <code>docker logs tendwright</code>, with your container’s name if you chose
                another one.
              </p>
            </>
          ) : (
            <>
              <p>Tendwright is already running. Create the key that opens it. This works once.</p>
              <div>
                <button className="button button-main" disabled={busy} type="submit">
                  {busy ? "Creating…" : "Create my key"}
                </button>
              </div>
            </>
          )}
          <Problem>{problem}</Problem>
        </form>
      )}
    </section>
  );
}

interface NewKeyProps {
  value: string;
  saved: boolean;
  setSaved: (saved: boolean) => void;
  onDone: () => void;
}

function NewKey({ value, saved, setSaved, onDone }: NewKeyProps) {
  const [copied, setCopied] = useState("");
  const code = useRef<HTMLElement>(null);

  async function copy() {
    try {
      await navigator.clipboard.writeText(value);
      setCopied("Copied");
    } catch {
      // Browsers allow this only on https and localhost.
      if (code.current) window.getSelection()?.selectAllChildren(code.current);
      setCopied("Selected. Press Ctrl+C or ⌘C.");
    }
  }

  return (
    <div className="key-card">
      <strong>Save this key now. It is shown only once.</strong>
      <code ref={code}>{value}</code>
      <div className="field-row">
        <button className="button" onClick={copy} type="button">
          Copy key
        </button>
        <span className="hint" role="status">
          {copied}
        </span>
      </div>
      <label className="check">
        <input checked={saved} onChange={(event) => setSaved(event.target.checked)} type="checkbox" />I have saved
        my key
      </label>
      <div>
        <button className="button button-main" disabled={!saved} onClick={onDone} type="button">
          Continue
        </button>
      </div>
    </div>
  );
}
