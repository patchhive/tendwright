import { useEffect, useState } from "react";
import { Panel, PanelHead, RunField } from "@patchhivehq/ui";

const PLAIN = [
  { key: "BOT_GITHUB_USER", label: "GitHub user of the bot" },
  { key: "BOT_GITHUB_EMAIL", label: "Email in its commits" },
  { key: "COST_BUDGET_USD", label: "AI budget per run (USD)", type: "number", min: 0, step: "0.01" },
  { key: "MIN_REVIEW_CONFIDENCE", label: "Minimum review confidence", type: "number", min: 0, max: 100, help: "A patch below it is not published." },
  { key: "PATCHHIVE_AI_URL", label: "PatchHive Local AI URL" },
  { key: "OLLAMA_BASE_URL", label: "Ollama URL" },
];
const SECRET = [
  { key: "REPO_REAPER_GITHUB_TOKEN_RW", label: "GitHub write token" },
  { key: "PROVIDER_API_KEY", label: "Provider key for every agent" },
  { key: "WEBHOOK_SECRET", label: "Webhook secret" },
];

const startOf = (config) => Object.fromEntries([...PLAIN.map(({ key }) => [key, config?.[key] || ""]), ...SECRET.map(({ key }) => [key, ""])]);

export default function Settings({ reaper }) {
  const { act, config } = reaper;
  const [form, setForm] = useState(null);
  const [message, setMessage] = useState("");
  // A refresh must not take away what someone is typing.
  useEffect(() => { if (config) setForm((current) => current || startOf(config)); }, [config]);

  async function save(event) {
    event.preventDefault();
    setMessage("");
    const answer = await act("config", { body: form });
    if (!answer) return;
    if (answer.error) return setMessage(`Nothing was saved. ${answer.error}.`);
    setForm((current) => ({ ...current, ...Object.fromEntries(SECRET.map(({ key }) => [key, ""])) }));
    setMessage(answer.restart_required ? "The settings are saved. Restart the server, because it reads them when it starts." : "There was nothing to save.");
  }

  return (
    <Panel>
      <PanelHead note="Kept in the server's .env file, and read when it starts. An empty field clears a setting, but an empty secret keeps the saved one." title="Server settings" />
      {form ? (
        <form onSubmit={save}>
          <div className="comb-form">
            {PLAIN.map((field) => <RunField field={field} form={form} key={field.key} setForm={setForm} />)}
            {SECRET.map((field) => <RunField field={{ ...field, type: "password", placeholder: config?.[`${field.key}_SET`] ? "Saved. Empty keeps it." : "Not set" }} form={form} key={field.key} setForm={setForm} />)}
          </div>
          <button className="comb-button" data-main type="submit">Save settings</button>
        </form>
      ) : <p className="comb-fine">The settings have not been read yet.</p>}
      <div aria-live="polite">{message ? <p className="comb-notice reaper-after" data-tone="good">{message}</p> : null}</div>
    </Panel>
  );
}
