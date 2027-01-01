import { useState } from "react";
import { KeyRound } from "lucide-react";
import { ProductShell, ThemeToggle, V3_TEXT } from "./index.jsx";
import { IN_TENDWRIGHT } from "./tendwright.js";

export function ProductLoginScreen({ auth, config }) {
  const [key, setKey] = useState("");
  const [setupCode, setSetupCode] = useState("");
  const [generatedKey, setGeneratedKey] = useState("");
  const [error, setError] = useState(auth.authError || "");
  const [busy, setBusy] = useState(false);
  const Icon = config.icon;

  async function submit(event) {
    event.preventDefault();
    if (!key.trim()) return;
    setBusy(true);
    setError("");
    try {
      await auth.authenticate(key);
    } catch (err) {
      setError(err.message || "Invalid API key.");
    } finally {
      setBusy(false);
    }
  }

  async function generate() {
    setBusy(true);
    setError("");
    try {
      const value = await auth.generateKey({ autoLogin: false, setupCode });
      setGeneratedKey(value);
      setKey(value);
    } catch (err) {
      setError(err.message || "Could not generate an API key.");
    } finally {
      setBusy(false);
    }
  }

  // Tendwright's front page signs people in, so this page can only say why it has to wait.
  if (IN_TENDWRIGHT) {
    return (
      <ProductShell productKey={config.productKey}>
        <div className="comb-wait" role="alert">
          <h1>{config.name} has to wait</h1>
          <p>{auth.authError}</p>
          <button className="comb-button" data-main onClick={() => window.location.reload()} type="button">Try again</button>
        </div>
      </ProductShell>
    );
  }

  return (
    <ProductShell productKey={config.productKey}>
      <div className="min-h-[calc(100vh-80px)] grid place-items-center px-6 py-20">
        <section className="surface w-full max-w-lg p-8 overflow-hidden">
          <div className="relative">
            <div className="flex items-center justify-between">
              <div className="accent-badge h-12 w-12 rounded-xl grid place-items-center"><Icon size={20} /></div>
              <ThemeToggle />
            </div>
            <div className={`mt-7 text-[12px] uppercase tracking-[0.22em] ${V3_TEXT.mute}`}>PatchHive · Secure product session</div>
            <h1 className={`font-display mt-2 text-[38px] leading-tight tracking-[-0.03em] font-semibold ${V3_TEXT.strong}`}>Open {config.name}.</h1>
            <p className={`mt-3 text-[15px] leading-relaxed ${V3_TEXT.body}`}>Sign in with this workspace's API key.</p>
            <form className="mt-7 space-y-3" onSubmit={submit}>
              {auth.setupCodeRequired ? <>
                <label className={`block text-[12px] uppercase tracking-[0.2em] ${V3_TEXT.mute}`} htmlFor="setup-code">Setup code</label>
                <div className="surface-inset h-11 rounded-xl px-3 flex items-center gap-2"><KeyRound size={14} className={V3_TEXT.dim} /><input id="setup-code" value={setupCode} onChange={(event) => setSetupCode(event.target.value)} className={`bg-transparent outline-none w-full text-[15px] ${V3_TEXT.strong}`} autoComplete="off" spellCheck={false} /></div>
                <p className={`text-[14px] ${V3_TEXT.mute}`}>First start: copy the code from this product's log, then generate a key and save it.</p>
              </> : null}
              <label className={`block text-[12px] uppercase tracking-[0.2em] ${V3_TEXT.mute}`} htmlFor="api-key">API key</label>
              <div className="surface-inset h-11 rounded-xl px-3 flex items-center gap-2"><KeyRound size={14} className={V3_TEXT.dim} /><input id="api-key" value={key} onChange={(event) => setKey(event.target.value)} className={`bg-transparent outline-none w-full text-[15px] ${V3_TEXT.strong}`} type="password" autoComplete="current-password" /></div>
              {error ? <p className="text-[14px] text-red-700 dark:text-red-300">{error}</p> : null}
              {generatedKey ? <p className={`text-[14px] ${V3_TEXT.mute}`}>Save this key now. It will not be shown again.<code className={`surface-inset mt-2 block select-all break-all rounded-xl p-3 font-mono text-[14px] ${V3_TEXT.strong}`}>{generatedKey}</code></p> : null}
              <div className="flex gap-2 pt-2">
                <button disabled={busy || !key.trim()} className="accent-button h-10 flex-1 rounded-full text-[14px] font-semibold disabled:opacity-50" type="submit">{busy ? "Connecting…" : "Connect"}</button>
                {auth.bootstrapRequired ? <button disabled={busy} onClick={generate} className={`surface-inset h-10 px-4 rounded-full text-[14px] ${V3_TEXT.body}`} type="button">Generate key</button> : null}
              </div>
            </form>
          </div>
        </section>
      </div>
    </ProductShell>
  );
}
