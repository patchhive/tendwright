import { useEffect, useState } from "react";
import { tendwrightJson } from "@patchhivehq/ui/tendwright";

import { fetchSettings } from "@/lib/control-plane";
import { readGitHub } from "./setup-api";

interface Check {
  state: "ready" | "to do" | "unknown";
  text: string;
}

const LABELS = { ready: "Ready", "to do": "To do", unknown: "Unknown" };

/** What the server can confirm now. A question it does not answer is unknown, not ready. */
async function readChecks(): Promise<Check[]> {
  const github = readGitHub().then(
    ({ configured, login }): Check =>
      login
        ? { state: "ready", text: `GitHub accepts your token for ${login}.` }
        : configured
          ? { state: "to do", text: "There is a GitHub token, but GitHub does not accept it." }
          : { state: "to do", text: "GitHub is not connected. Most scans need it." },
    (): Check => ({ state: "unknown", text: "The server could not check the GitHub token." }),
  );
  const specialists = fetchSettings().then(
    ({ products }): [Check, boolean] => {
      const on = products.filter((product) => product.enabled && product.slug !== "hive-core");
      return [
        { state: "ready", text: `${on.length} ${on.length === 1 ? "specialist is" : "specialists are"} switched on.` },
        on.some((product) => product.slug === "repo-reaper"),
      ];
    },
    (): [Check, boolean] => [{ state: "unknown", text: "The server could not read your specialists." }, false],
  );
  const [chosen, usesReaper] = await specialists;
  const checks: Check[] = [
    { state: "ready", text: "Your key is saved, and it opens all of Tendwright." },
    await github,
    chosen,
  ];
  if (usesReaper) checks.push(await readReaper());
  return checks;
}

async function readReaper(): Promise<Check> {
  try {
    const config = await tendwrightJson<Record<string, unknown>>("/api/products/repo-reaper/config");
    const missing = [
      !config.PROVIDER_API_KEY_SET && !config.PATCHHIVE_AI_URL && "an AI provider key",
      !config.REPO_REAPER_GITHUB_TOKEN_RW_SET && "a GitHub token that can write",
    ].filter(Boolean);
    return missing.length
      ? { state: "to do", text: `RepoReaper still needs ${missing.join(" and ")}. The others work without that.` }
      : { state: "ready", text: "RepoReaper has an AI provider and a GitHub token that can write." };
  } catch {
    return { state: "unknown", text: "RepoReaper did not say what it still needs." };
  }
}

export function ReadyStep({ onBack, onDone }: { onBack: () => void; onDone: () => void }) {
  const [checks, setChecks] = useState<Check[] | null>(null);
  useEffect(() => {
    readChecks().then(setChecks);
  }, []);

  const open = checks?.some((check) => check.state !== "ready");
  return (
    <section className="step">
      <h1>{!checks ? "Checking…" : open ? "Tendwright is ready, with a few things left" : "Everything is ready"}</h1>
      <p>This is what the server can confirm right now.</p>
      <ul className="checks">
        {checks?.map((check) => (
          <li key={check.text}>
            <span className="check-state" data-state={check.state}>
              {LABELS[check.state]}
            </span>
            <span>{check.text}</span>
          </li>
        ))}
      </ul>
      <div className="field-row">
        <button className="button button-main" onClick={onDone} type="button">
          Open Tendwright
        </button>
        <button className="button" onClick={onBack} type="button">
          Back to GitHub
        </button>
      </div>
    </section>
  );
}
