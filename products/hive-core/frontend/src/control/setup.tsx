// Bringing the suite up from nothing. HiveCore plans and checks. Another program, the launcher,
// writes files and starts containers. The browser does neither.
import { useEffect, useState, type ReactNode } from "react";
import { Play, ShieldCheck } from "lucide-react";
import { Panel, State } from "@patchhivehq/ui";
import { IN_TENDWRIGHT } from "@patchhivehq/ui/tendwright";

import { SMOKE_TIERS, fetchBootstrap, pairFirstStack, runSmoke, type BootstrapState } from "@/lib/bootstrap";
import { tell } from "@/shell/notices";
import { remember } from "@/shell/session-log";
import { Head, ReadNote, count, useRead, when } from "./parts";
import { Credentials } from "./setup-credentials";
import { Launch, jobTone } from "./setup-launch";

const STATES: Record<string, [string, string]> = { ok: ["good", "done"], warn: ["warn", "needs attention"], fail: ["bad", "failed"], unknown: ["neutral", "unknown"], none: ["neutral", "not needed"] };
const SMOKE: Record<string, string> = { ok: "good", pass: "good", ready: "good", warn: "warn", attention: "warn", fail: "bad", error: "bad", blocked: "bad" };

function Step({ children, detail, index, status, title }: { children?: ReactNode; detail: ReactNode; index: number; status: keyof typeof STATES; title: string }) {
  const [tone, label] = STATES[status];
  return <Panel className="setup-step"><header><b className="step-number" data-tone={tone}>{index}</b><div><h2>{title}</h2><p>{detail}</p></div><State tone={tone}>{label}</State></header>{children}</Panel>;
}

function authority({ suite_bootstrap_authority: right }: BootstrapState, unpaired: number): [keyof typeof STATES, string] {
  switch (right.state) {
    case "ready": {
      const from = right.source === "environment" ? "Permission to issue tokens comes from a secret in the environment." : `Permission to issue tokens is stored encrypted${right.established_at ? `, since ${when(right.established_at)}` : ""}.`;
      return [unpaired ? "warn" : "ok", `${unpaired ? `${count(unpaired, "product answers", "products answer")} but ${unpaired === 1 ? "has" : "have"} no token yet.` : "Every product that answers has its own token."} ${from}`];
    }
    case "not_configured": return ["warn", `HiveCore cannot issue tokens yet. ${right.reason}`];
    case "invalid": return ["fail", `The permission to issue tokens is not valid. ${right.reason}`];
    case "unknown": return ["unknown", right.reason];
  }
}

export function Setup() {
  const [every, setEvery] = useState(20_000);
  const read = useRead(fetchBootstrap, every);
  const [busy, setBusy] = useState("");
  const state = read.data;
  const job = state?.latest_fleet_launch.state === "observed" ? state.latest_fleet_launch.value : null;
  const starting = job?.lifecycle.state === "queued" || job?.lifecycle.state === "running";
  useEffect(() => setEvery(starting ? 2_000 : 20_000), [starting]);

  /** Does one thing at a time, and shows the state that comes back. */
  async function act(name: string, title: string, work: () => Promise<{ data: BootstrapState | null; message: string }>, good?: (next: BootstrapState) => { tone: "good" | "warn"; title: string; detail?: string }) {
    setBusy(name);
    const { data, message } = await work();
    setBusy("");
    if (!data) return tell("bad", `${title}: it did not work`, message);
    read.set(data);
    const said = good?.(data) ?? { tone: "good" as const, title };
    tell(said.tone, said.title, said.detail);
    remember({ kind: "action", title: said.title, detail: said.detail });
  }

  const unpaired = state?.products.filter((product) => product.pairing_ready) ?? [];
  const missing = state?.products.filter((product) => product.credentials.some((item) => item.required && !item.configured)) ?? [];
  const unread = state?.products.filter((product) => !product.credentials_known) ?? [];
  const smoke = state?.latest_smoke;
  // Tendwright holds every product in one program. Then there is nothing to launch or to pair.
  const inside = IN_TENDWRIGHT && state?.launcher.available === false;
  const title = !state ? "Setup" : inside ? (!smoke ? "Every product is built in. Run a smoke test to verify them" : smoke.status === "ready" ? "Every product is built in and tested" : "The last smoke test needs attention") : !state.launcher.available ? "The launcher is not reachable" : missing.length ? `${count(missing.length, "product still needs", "products still need")} credentials` : unread.length ? `The requirements of ${count(unread.length, "product")} could not be read` : unpaired.length ? `${count(unpaired.length, "product needs", "products need")} a token` : starting ? "The fleet is starting" : smoke?.status === "ready" ? "The suite is set up and tested" : "The suite is set up. Run a smoke test to verify it";
  return (
    <>
      <Head label="Setup" title={title}>Five steps from a new installation to a tested suite. Each step shows what was actually checked.</Head>
      <ReadNote of="The setup" read={read} />
      {state ? <>
        {inside ? <>
          <Step detail="It starts products in containers of their own, for an installation from the source code. Tendwright has every product built in already." index={1} status="none" title="The launcher" />
          <Step detail={<>One GitHub token serves every product. <a href="/?setup=github">Open the GitHub connection</a></>} index={2} status="none" title="Credentials for each product" />
          <Step detail="HiveCore and the products are one program, so it can send them work without a token." index={3} status="none" title="Service tokens" />
          <Step detail={<>They started together with Tendwright. The setting PATCHHIVE_PRODUCTS says which ones, and a restart applies it. <a href="/control/#registry">Open the fleet</a></>} index={4} status="none" title="Start the products" />
        </> : <>
        <Step detail={state.launcher.available ? `It answers. Docker is ${state.launcher.docker_available ? "there" : "missing"}, and so ${state.launcher.docker_available === state.launcher.docker_compose_available ? "is" : "not"} Docker Compose${state.launcher.image_mode ? `. Images: ${state.launcher.image_mode}${state.launcher.image_tag ? `, ${state.launcher.image_tag}` : ""}` : ""}.` : state.launcher.message} index={1} status={!state.launcher.available ? "fail" : state.launcher.docker_available && state.launcher.docker_compose_available ? "ok" : "warn"} title="The launcher">
          {state.launcher.available ? null : <div className="comb-notice" data-tone="neutral"><p>Without it, HiveCore cannot read or write a product's settings file, start a container, or say what a product still needs. Start it and refresh: <code>cargo run --manifest-path services/patchhive-launcher/Cargo.toml</code></p></div>}
        </Step>
        <Step detail={!state.requirements_known ? state.requirements_error || "HiveCore could not ask the launcher what each product needs." : missing.length ? `${missing.map((product) => product.runtime.title).join(", ")} still ${missing.length === 1 ? "needs" : "need"} something.` : unread.length ? "The others have everything they require." : "Every product has everything it requires."} index={2} status={!state.requirements_known ? "unknown" : missing.length ? "warn" : unread.length ? "unknown" : "ok"} title="Credentials">
          {state.requirements_known ? state.products.filter((product) => product.credentials.length).map((product) => <Credentials key={product.runtime.slug} onSaved={() => void read.refresh()} product={product} />) : null}
          {state.requirements_known && unread.length ? <p className="comb-notice" data-tone="warn">What {unread.map((product) => product.runtime.title).join(", ")} {unread.length === 1 ? "needs" : "need"} could not be read.</p> : null}
        </Step>
        <Step detail={authority(state, unpaired.length)[1]} index={3} status={authority(state, unpaired.length)[0]} title="Service tokens">
          {unpaired.length && state.suite_bootstrap_authority.state === "ready" ? <div className="comb-actions"><button className="comb-button" data-main disabled={Boolean(busy)} onClick={() => void act("pair", "Tokens created", pairFirstStack, (next) => { const left = next.products.filter((product) => product.pairing_ready).length; return left ? { tone: "warn", title: `${count(left, "product")} still without a token`, detail: "See Service tokens under Fleet for the reason." } : { tone: "good", title: "Every product has its token" }; })} type="button"><ShieldCheck aria-hidden="true" size={16} />{busy === "pair" ? "Creating…" : `Create ${count(unpaired.length, "token")}`}</button><span className="comb-fine">For {unpaired.map((product) => product.runtime.title).join(", ")}</span></div> : null}
        </Step>
        <Step detail={job ? job.summary : state.latest_fleet_launch.state === "observed" ? "" : state.latest_fleet_launch.reason} index={4} status={job ? jobTone(job)[0] : state.latest_fleet_launch.state === "failed" ? "fail" : "unknown"} title="Start the products">
          <Launch act={act} busy={busy} job={job} starting={starting} state={state} />
        </Step>
        </>}
        <Step detail={smoke ? `${SMOKE_TIERS.find((tier) => tier.slug === smoke.tier)?.label ?? smoke.tier}, ${when(smoke.finished_at)}. ${smoke.summary}` : "No smoke test has run yet, so it is unknown whether everything works together."} index={5} status={!smoke ? "unknown" : smoke.status === "ready" ? "ok" : "warn"} title="Smoke tests">
          <div className="comb-actions">{SMOKE_TIERS.map((tier) => <button className="comb-button" data-small disabled={Boolean(busy)} key={tier.slug} onClick={() => void act(tier.slug, tier.label, () => runSmoke(tier.slug), (next) => ({ tone: next.latest_smoke?.status === "ready" ? "good" : "warn", title: `${tier.label}: ${next.latest_smoke?.status ?? "not recorded"}`, detail: next.latest_smoke?.summary }))} type="button"><Play aria-hidden="true" size={14} />{busy === tier.slug ? "Testing…" : tier.label}</button>)}</div>
          {smoke?.steps.length ? <ul className="comb-evidence">{smoke.steps.map((step, index) => <li data-product={step.slug} key={index}><State tone={SMOKE[step.status]}>{step.title}</State><p>{step.message}{step.remote_status === null ? "" : ` (HTTP ${step.remote_status})`}</p></li>)}</ul> : null}
        </Step>
      </> : null}
    </>
  );
}
