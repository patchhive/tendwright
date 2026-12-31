import { useEffect, useState, type FormEvent } from "react";

import { Problem, messageOf } from "./frame";
import { readGitHub, saveGitHub, type GitHubConnection } from "./setup-api";

export function GitHubStep({ onDone }: { onDone: () => void }) {
  const [token, setToken] = useState("");
  const [github, setGitHub] = useState<GitHubConnection | null>(null);
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState("");

  useEffect(() => {
    readGitHub().then(setGitHub, (cause) => setProblem(messageOf(cause)));
  }, []);

  async function check(event: FormEvent) {
    event.preventDefault();
    setBusy(true);
    setProblem("");
    try {
      setGitHub(await saveGitHub(token));
      setToken("");
    } catch (cause) {
      setProblem(messageOf(cause));
    } finally {
      setBusy(false);
    }
  }

  const connected = Boolean(github?.login);
  return (
    <section className="step">
      <h1>Connect GitHub</h1>
      <p>
        The specialists use this token to read your repositories. RepoReaper needs a separate one to make changes.
      </p>
      {github?.fixed ? (
        <p className="hint">
          This server is started with <code>PATCHHIVE_GITHUB_TOKEN_RO</code>. Change the token there.
        </p>
      ) : (
        <form className="field" onSubmit={check}>
          <label htmlFor="github-token">{connected ? "Another GitHub token" : "GitHub token"}</label>
          <div className="field-row">
            <input
              autoComplete="off"
              className="input"
              id="github-token"
              onChange={(event) => setToken(event.target.value)}
              type="password"
              value={token}
            />
            <button className="button button-main" disabled={busy || !token.trim()} type="submit">
              {busy ? "Checking…" : "Check and save"}
            </button>
          </div>
        </form>
      )}
      <Problem>{problem}</Problem>
      {connected ? (
        <p className="success" role="status">
          GitHub accepted the token for {github?.login}.
        </p>
      ) : github?.configured ? (
        <Problem>There is a token, but GitHub does not accept it right now.</Problem>
      ) : null}
      <div>
        <button className={connected ? "button button-main" : "button"} onClick={onDone} type="button">
          {connected ? "Continue" : "Skip for now"}
        </button>
      </div>
    </section>
  );
}
