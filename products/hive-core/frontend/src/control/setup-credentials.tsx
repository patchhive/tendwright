import { useState } from "react";
import { KeyRound, Save, ShieldCheck } from "lucide-react";
import { State } from "@patchhivehq/ui";

import { saveProductEnv, validateGitHubToken, type CredentialRequirement, type SetupProduct } from "@/lib/bootstrap";
import { tell } from "@/shell/notices";
import { remember } from "@/shell/session-log";
import { ProductMark, count } from "./parts";

/** What someone types stays in this form until it is saved, and never comes back from the server. */
export function Credentials({ onSaved, product }: { onSaved: () => void; product: SetupProduct }) {
  const [values, setValues] = useState<Record<string, string>>({});
  const [busy, setBusy] = useState("");
  const missing = product.credentials.filter((item) => item.required && !item.configured).length;
  const filled = Object.entries(values).filter(([, value]) => value.trim());
  const set = (key: string, value: string) => setValues((now) => ({ ...now, [key]: value }));
  const { slug, title } = product.runtime;

  function generate({ key }: CredentialRequirement) {
    const secret = Array.from(crypto.getRandomValues(new Uint8Array(24)), (byte) => byte.toString(16).padStart(2, "0")).join("");
    set(key, `${key.includes("WEBHOOK_SECRET") ? "ph-webhook" : "ph-local"}-${secret}`);
  }
  async function check({ key }: CredentialRequirement) {
    setBusy(key);
    const { data, message } = await validateGitHubToken(values[key].trim(), values.BOT_GITHUB_USER ?? "");
    setBusy("");
    if (data?.ok && data.user_matches) tell("good", `GitHub knows this token${data.login ? ` as ${data.login}` : ""}`, data.message);
    else if (data?.ok) tell("warn", "The token belongs to someone else", data.message);
    else tell("bad", "GitHub did not take the token", data?.message ?? message);
  }
  async function save() {
    setBusy("save");
    const { message } = await saveProductEnv(slug, Object.fromEntries(filled));
    setBusy("");
    if (message) return tell("bad", `${title} was not changed`, message);
    setValues({});
    tell("good", `${title} has its credentials`, "It was started again with them.");
    remember({ kind: "action", title: "Saved credentials", detail: `${title}: ${filled.map(([key]) => key).join(", ")}` });
    onSaved();
  }

  return (
    <details className="suite-run" data-product={slug}>
      <summary><span className="comb-row-mark"><ProductMark slug={slug} /></span><span><b>{title}</b><small>{count(product.credentials.length, "credential")}</small></span><State tone={missing ? "warn" : "good"}>{missing ? `${missing} missing` : "complete"}</State></summary>
      <form className="comb-stack" onSubmit={(event) => { event.preventDefault(); if (filled.length) void save(); }}>
        {product.credentials.map((item) => {
          const github = item.kind === "github_token";
          const typed = Boolean(values[item.key]?.trim());
          return (
            <div className="credential" key={item.key}>
              <label className="comb-field"><span>{item.label}{item.required ? "" : " (optional)"}</span><input autoComplete="off" className="comb-input" onChange={(event) => set(item.key, event.target.value)} placeholder={item.configured ? "It has one. Write here only to replace it" : item.placeholder ? "Only an example value so far" : ""} type={item.redact || github ? "password" : item.kind === "email" ? "email" : "text"} value={values[item.key] ?? ""} />{item.description || item.message ? <small className="comb-fine">{item.description || item.message}</small> : null}</label>
              {github ? <button className="comb-button" data-small disabled={!typed || Boolean(busy)} onClick={() => void check(item)} type="button"><ShieldCheck aria-hidden="true" size={14} />{busy === item.key ? "Asking GitHub…" : "Check it"}</button> : item.kind === "generated_secret" ? <button className="comb-button" data-small onClick={() => generate(item)} type="button"><KeyRound aria-hidden="true" size={14} />Make one</button> : null}
            </div>
          );
        })}
        <div className="comb-actions"><button className="comb-button" data-main data-small disabled={!filled.length || Boolean(busy)} type="submit"><Save aria-hidden="true" size={14} />{busy === "save" ? "Saving…" : "Save and start it again"}</button></div>
      </form>
    </details>
  );
}
