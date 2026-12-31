import { createContext, useContext, useEffect, useMemo, useState, type FormEvent, type ReactNode } from "react";
import { Hexagon, KeyRound, Loader2, ShieldAlert } from "lucide-react";

import { API } from "@/config";
import { clearApiKey, readApiKey, storeApiKey } from "@/lib/http";
import { IN_TENDWRIGHT, leaveIfSignedOut, readSession, signOut } from "@patchhivehq/ui/tendwright";

/**
 * Operator session for the deck.
 *
 * The suite API is fail-closed: with no key configured the backend refuses every
 * protected route with 503 rather than running open, so this gate has three states
 * and not two — needs bootstrap, needs login, authenticated.
 *
 * The key lives only in this JavaScript module's memory and travels as X-API-Key.
 * Reloading the page requires login again. There is no cookie, Web Storage copy, or
 * server-side session holding the cleartext credential.
 *
 * Inside Tendwright none of that applies: the front page signs people in for every
 * product, and this gate only checks that session.
 */
type Phase = "checking" | "bootstrap" | "login" | "ready" | "unreachable";

interface AuthStatus {
  auth_enabled: boolean;
  bootstrap_required: boolean;
  setup_code_required?: boolean;
}

interface SessionContextValue {
  signOut: () => void;
}

const SessionContext = createContext<SessionContextValue | null>(null);

export function useOperatorSession(): SessionContextValue {
  const value = useContext(SessionContext);
  if (!value) throw new Error("useOperatorSession must be used inside SessionGate");
  return value;
}

export const SessionGate = IN_TENDWRIGHT ? TendwrightGate : KeyGate;

const tendwrightSession: SessionContextValue = {
  signOut: () => {
    signOut().finally(() => window.location.assign("/"));
  },
};

function TendwrightGate({ children }: { children: ReactNode }) {
  const [phase, setPhase] = useState<"checking" | "ready" | "unreachable">("checking");
  useEffect(() => {
    readSession().then(
      ({ state }) => (state === "signed-in" ? setPhase("ready") : leaveIfSignedOut()),
      () => setPhase("unreachable"),
    );
  }, []);
  if (phase === "ready") {
    return <SessionContext.Provider value={tendwrightSession}>{children}</SessionContext.Provider>;
  }
  return (
    <main className="grid min-h-screen place-items-center bg-background text-sm text-muted-foreground">
      {phase === "checking" ? "Opening HiveCore…" : "Tendwright does not answer, or had too many requests in the last minute. Wait a moment, then reload."}
    </main>
  );
}

function KeyGate({ children }: { children: ReactNode }) {
  const [phase, setPhase] = useState<Phase>("checking");
  const [error, setError] = useState("");
  const [key, setKey] = useState("");
  const [busy, setBusy] = useState(false);
  const [generated, setGenerated] = useState("");
  const [setupCode, setSetupCode] = useState("");
  const [setupCodeRequired, setSetupCodeRequired] = useState(false);
  const session = useMemo<SessionContextValue>(
    () => ({
      signOut: () => {
        clearApiKey();
        setKey("");
        setGenerated("");
        setError("");
        setPhase("login");
      },
    }),
    [],
  );

  useEffect(() => {
    let cancelled = false;

    async function check() {
      try {
        const response = await fetch(`${API}/api/auth/status`);
        if (!response.ok) throw new Error(`HTTP ${response.status}`);
        const status = (await response.json()) as AuthStatus;
        if (cancelled) return;

        if (!status.auth_enabled) {
          setSetupCodeRequired(Boolean(status.setup_code_required));
          setPhase("bootstrap");
          return;
        }

        const stored = readApiKey();
        if (!stored) {
          setPhase("login");
          return;
        }

        // An in-memory key can be stale — the hash may have been rotated in .env.
        const probe = await fetch(`${API}/api/auth/login`, {
          method: "POST",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify({ api_key: stored }),
        });
        if (cancelled) return;
        setPhase(probe.ok ? "ready" : "login");
        if (!probe.ok) {
          clearApiKey();
          setError("The active key was rejected. It may have been rotated.");
        }
      } catch {
        if (!cancelled) setPhase("unreachable");
      }
    }

    check();
    return () => {
      cancelled = true;
    };
  }, []);

  async function submit(event: FormEvent) {
    event.preventDefault();
    if (!key.trim() || busy) return;
    setBusy(true);
    setError("");
    try {
      const response = await fetch(`${API}/api/auth/login`, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ api_key: key.trim() }),
      });
      if (response.ok) {
        storeApiKey(key);
        setPhase("ready");
      } else {
        setError("That key was rejected.");
      }
    } catch {
      setError("Could not reach the control plane.");
    } finally {
      setBusy(false);
    }
  }

  async function bootstrap() {
    setBusy(true);
    setError("");
    try {
      const response = await fetch(`${API}/api/auth/generate-key`, {
        method: "POST",
        headers: setupCode.trim() ? { "X-PatchHive-Setup-Code": setupCode.trim() } : {},
      });
      const payload = (await response.json()) as { api_key?: string; message?: string };
      if (response.ok && payload.api_key) {
        storeApiKey(payload.api_key);
        setGenerated(payload.api_key);
      } else {
        setError(payload.message ?? `Bootstrap failed (HTTP ${response.status}).`);
      }
    } catch {
      setError("Could not reach the control plane.");
    } finally {
      setBusy(false);
    }
  }

  if (phase === "ready") {
    return <SessionContext.Provider value={session}>{children}</SessionContext.Provider>;
  }

  return (
    <main className="hex-grid relative flex min-h-screen items-center justify-center px-6">
      <div className="pointer-events-none absolute inset-0 scanline opacity-40" />
      <div className="relative w-full max-w-md rounded-2xl border border-border bg-card/60 p-8 backdrop-blur">
        <div className="mb-6 flex items-center gap-3">
          <div className="relative grid h-10 w-10 place-items-center">
            <Hexagon
              className="absolute inset-0 h-full w-full text-[var(--honey)]"
              strokeWidth={1.4}
            />
            <Hexagon className="h-5 w-5 fill-[var(--honey)] text-[var(--honey)]" />
          </div>
          <div className="leading-tight">
            <div className="font-display text-lg font-bold tracking-tight">
              <span className="text-gradient-honey">HIVE</span>
              <span className="text-foreground">CORE</span>
            </div>
            <div className="font-display text-[10px] uppercase tracking-[0.25em] text-muted-foreground">
              operator session
            </div>
          </div>
        </div>

        {phase === "checking" && (
          <div className="flex items-center gap-2 text-xs text-muted-foreground">
            <Loader2 className="h-3.5 w-3.5 animate-spin" /> Checking the control plane…
          </div>
        )}

        {phase === "unreachable" && (
          <div className="rounded-lg border border-[var(--crit)]/40 bg-[var(--crit)]/[0.06] p-4">
            <div className="flex items-center gap-2 font-display text-[10px] font-bold uppercase tracking-wider text-[var(--crit)]">
              <ShieldAlert className="h-3 w-3" /> Control plane unreachable
            </div>
            <p className="mt-1 text-xs text-muted-foreground">
              Nothing is listening at <code className="font-mono">{API || window.location.origin}</code>. Start
              patchhive-backend and reload.
            </p>
          </div>
        )}

        {phase === "bootstrap" &&
          (generated ? (
            <div>
              <p className="text-xs text-muted-foreground">
                Key generated and held for this page. Save it somewhere — it will not be
                shown again, and reloading will require it.
              </p>
              <code className="mt-3 block break-all rounded border border-[var(--honey)]/40 bg-background/60 p-3 font-mono text-[11px] text-[var(--honey)]">
                {generated}
              </code>
              <button
                onClick={() => setPhase("ready")}
                className="glow-honey mt-4 w-full rounded-md bg-[var(--honey)] px-4 py-2.5 font-display text-xs font-bold uppercase tracking-wider text-primary-foreground transition hover:brightness-110"
              >
                Enter the deck
              </button>
            </div>
          ) : (
            <div>
              <p className="text-xs text-muted-foreground">
                No suite key is configured, so the control plane is refusing every protected
                route.{" "}
                {setupCodeRequired
                  ? "Copy the setup code from the server log to generate the first one."
                  : "Generate the first one — this only works from localhost, and only once."}
              </p>
              {setupCodeRequired && (
                <input
                  aria-label="Setup code"
                  value={setupCode}
                  onChange={(event) => setSetupCode(event.target.value)}
                  placeholder="Setup code"
                  autoComplete="off"
                  spellCheck={false}
                  className="mt-3 w-full rounded border border-border bg-background/60 px-3 py-2 font-mono text-sm text-foreground outline-none focus:border-[var(--honey)]/60"
                />
              )}
              <button
                onClick={bootstrap}
                disabled={busy}
                className="glow-honey mt-4 inline-flex w-full items-center justify-center gap-2 rounded-md bg-[var(--honey)] px-4 py-2.5 font-display text-xs font-bold uppercase tracking-wider text-primary-foreground transition hover:brightness-110 disabled:opacity-50"
              >
                {busy ? <Loader2 className="h-3.5 w-3.5 animate-spin" /> : <KeyRound className="h-3.5 w-3.5" />}
                Generate suite key
              </button>
            </div>
          ))}

        {phase === "login" && (
          <form onSubmit={submit}>
            <label
              htmlFor="suite-key"
              className="font-display text-[10px] uppercase tracking-wider text-muted-foreground"
            >
              Suite API key
            </label>
            <input
              id="suite-key"
              type="password"
              value={key}
              onChange={(event) => setKey(event.target.value)}
              placeholder="ph-suite-…"
              autoFocus
              className="mt-2 w-full rounded border border-border bg-background/60 px-3 py-2 font-mono text-sm text-foreground outline-none focus:border-[var(--honey)]/60"
            />
            <button
              type="submit"
              disabled={busy || !key.trim()}
              className="glow-honey mt-4 inline-flex w-full items-center justify-center gap-2 rounded-md bg-[var(--honey)] px-4 py-2.5 font-display text-xs font-bold uppercase tracking-wider text-primary-foreground transition hover:brightness-110 disabled:opacity-50"
            >
              {busy ? <Loader2 className="h-3.5 w-3.5 animate-spin" /> : <KeyRound className="h-3.5 w-3.5" />}
              Unlock
            </button>
          </form>
        )}

        {error && <p className="mt-3 text-xs text-[var(--crit)]">{error}</p>}

        <p className="mt-6 text-[10px] leading-relaxed text-muted-foreground">
          The key is held in memory for this page and sent as{" "}
          <code className="font-mono">X-API-Key</code> to {API || window.location.origin} only. It is not saved in
          browser storage, a cookie, or a server-side session.
        </p>
      </div>
    </main>
  );
}
