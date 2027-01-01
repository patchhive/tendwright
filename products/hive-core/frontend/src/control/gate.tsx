// Who may see these pages. Inside Tendwright the front page signs people in, and this only
// checks. On its own, HiveCore asks for the suite key and keeps it in memory until a reload.
import { useEffect, useState, type FormEvent, type ReactNode } from "react";
import { IN_TENDWRIGHT, leaveIfSignedOut, readSession } from "@patchhivehq/ui/tendwright";

import { API } from "@/config";
import { clearApiKey, readApiKey, storeApiKey } from "@/lib/http";
import { CopyText } from "./copy";

type Children = { children: (leave?: () => void) => ReactNode };

export const Gate = IN_TENDWRIGHT ? SessionGate : KeyGate;

function SessionGate({ children }: Children) {
  const [state, setState] = useState<"checking" | "in" | "unreachable">("checking");
  useEffect(() => {
    readSession().then((session) => (session.state === "signed-in" ? setState("in") : leaveIfSignedOut()), () => setState("unreachable"));
  }, []);
  if (state === "in") return children();
  return state === "checking" ? <p className="comb-wait" role="status">Opening HiveCore…</p> : (
    <main className="comb-wait" role="alert"><h1>Tendwright does not answer</h1><p>It may be off, or it had too many requests in the last minute. Wait a moment, then try again.</p><button className="comb-button" data-main onClick={() => window.location.reload()} type="button">Try again</button></main>
  );
}

const ask = (path: string, init?: RequestInit) => fetch(`${API}/api/auth/${path}`, init);
const login = (key: string) => ask("login", { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ api_key: key }) });

function KeyGate({ children }: Children) {
  const [state, setState] = useState<"checking" | "new" | "out" | "in" | "unreachable">("checking");
  const [needsCode, setNeedsCode] = useState(false);
  const [text, setText] = useState("");
  const [made, setMade] = useState("");
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState("");

  useEffect(() => {
    let gone = false;
    (async () => {
      const response = await ask("status");
      if (!response.ok) throw new Error(`HTTP ${response.status}`);
      const status = await response.json();
      const key = readApiKey();
      const good = status.auth_enabled && key ? (await login(key)).ok : false;
      if (gone) return;
      setNeedsCode(Boolean(status.setup_code_required));
      if (key && !good) clearApiKey();
      setState(!status.auth_enabled ? "new" : good ? "in" : "out");
    })().catch(() => { if (!gone) setState("unreachable"); });
    return () => { gone = true; };
  }, []);

  async function submit(event: FormEvent) {
    event.preventDefault();
    setBusy(true);
    setProblem("");
    try {
      if (state === "new") {
        const response = await ask("generate-key", { method: "POST", headers: text.trim() ? { "X-PatchHive-Setup-Code": text.trim() } : {} });
        const body = await response.json().catch(() => null);
        if (!response.ok || !body?.api_key) throw new Error(body?.message ?? `No key was made (HTTP ${response.status}).`);
        storeApiKey(body.api_key);
        setMade(body.api_key);
      } else {
        if (!(await login(text.trim())).ok) throw new Error("This key is not right.");
        storeApiKey(text);
        setState("in");
      }
      setText("");
    } catch (cause) {
      setProblem(cause instanceof TypeError ? "HiveCore does not answer." : (cause as Error).message);
    }
    setBusy(false);
  }

  if (state === "in") return children(() => { clearApiKey(); setMade(""); setState("out"); });
  if (state === "checking") return <p className="comb-wait" role="status">Opening HiveCore…</p>;
  if (state === "unreachable") return <main className="comb-wait" role="alert"><h1>HiveCore does not answer</h1><p>Nothing answers at {API || window.location.origin}. Start the backend, then reload.</p></main>;
  const fresh = state === "new";
  return (
    <main className="comb-wait gate comb-tones">
      <h1>{made ? "Keep this key" : fresh ? "Make the first key" : "Sign in to HiveCore"}</h1>
      {made ? <>
        <p>It is shown only once, and you need it again after a reload.</p>
        <code className="comb-pre">{made}</code>
        <div className="comb-actions"><CopyText label="Copy the key" value={made} /><button className="comb-button" data-main onClick={() => setState("in")} type="button">I saved it</button></div>
      </> : (
        <form className="comb-stack" onSubmit={submit}>
          {fresh ? <p>{needsCode ? "The server's log shows a setup code. Copy it from there." : "HiveCore refuses everything until there is a key. This works once, and only on the computer it runs on."}</p> : null}
          {fresh && !needsCode ? null : <label className="comb-field"><span>{fresh ? "Setup code" : "Suite key"}</span><input autoComplete={fresh ? "off" : "current-password"} autoFocus className="comb-input" onChange={(event) => setText(event.target.value)} placeholder={fresh ? "" : "ph-suite-…"} type={fresh ? "text" : "password"} value={text} /></label>}
          {problem ? <p className="comb-notice" data-tone="bad" role="alert">{problem}</p> : null}
          <button className="comb-button" data-main disabled={busy || ((!fresh || needsCode) && !text.trim())} type="submit">{busy ? "One moment…" : fresh ? "Generate key" : "Sign in"}</button>
        </form>
      )}
      <p className="comb-fine">The key stays in this page's memory and goes to {API || window.location.origin} only. It is never stored in the browser.</p>
    </main>
  );
}
