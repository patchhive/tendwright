import { Panel, PanelHead, State } from "@patchhivehq/ui";

import type { ProductSetting, SettingsResponse, SuiteSettings } from "@/lib/control-plane";
import { ProductMark, when } from "./parts";

type Change = { onChange: (settings: SettingsResponse) => void; settings: SettingsResponse };

export function SuiteDefaults({ allowed, excluded, onChange, settings }: Change & { allowed: string; excluded: string }) {
  const suite = settings.suite_settings;
  const set = (patch: Partial<SuiteSettings>) => onChange({ ...settings, suite_settings: { ...suite, ...patch } });
  const line = (label: string, key: keyof SuiteSettings, placeholder = "") => <label className="comb-field"><span>{label}</span><input className="comb-input" onChange={(event) => set({ [key]: event.target.value })} placeholder={placeholder} value={suite[key]} /></label>;
  const area = (label: string, key: keyof SuiteSettings) => <label className="comb-field"><span>{label}</span><textarea className="comb-input" onChange={(event) => set({ [key]: event.target.value })} rows={3} value={suite[key]} /></label>;
  return (
    <Panel>
      <PanelHead note={`Last saved ${when(suite.updated_at)}`} title="Suite defaults" />
      <div className="comb-form">
        {line("What to call you", "operator_label")}
        <label className="comb-field"><span>Product to open first</span><select className="comb-input" onChange={(event) => set({ preferred_launch_product: event.target.value })} value={suite.preferred_launch_product}>{settings.products.map((product) => <option key={product.slug} value={product.slug}>{product.title}</option>)}</select></label>
        {line("Topics", "default_topics", "cli, developer-tools")}
        {line("Languages", "default_languages", "rust, typescript")}
      </div>
      <div className="comb-pair comb-after">{area("What the suite is for", "mission")}{area("Notes", "notes")}{area("Notes on opt-outs", "opt_out_notes")}
        <div className="comb-field"><span>Repository lists</span><p className="comb-fine">Allowed: {allowed || "none"}</p><p className="comb-fine">Left alone: {excluded || "none"}</p><p className="comb-fine">Change them under Repositories.</p></div></div>
    </Panel>
  );
}

function Product({ onChange, product }: { onChange: (patch: Partial<ProductSetting>) => void; product: ProductSetting }) {
  const line = (label: string, key: "override_frontend_url" | "override_api_url", usual: string) => <label className="comb-field"><span>{label}</span><input className="comb-input" onChange={(event) => onChange({ [key]: event.target.value })} placeholder={usual} value={product[key]} /></label>;
  return (
    <details className="suite-run" data-product={product.slug}>
      <summary><span className="comb-row-mark"><ProductMark slug={product.slug} /></span><span><b>{product.title}</b><small>{product.auth_mode}{product.slug === "hive-core" ? "" : product.service_token_configured ? ", has a service token" : ", no service token"}</small></span><State tone={product.enabled ? "good" : "neutral"}>{product.enabled ? "in use" : "switched off"}</State></summary>
      <div className="comb-stack">
        <label className="comb-check"><input checked={product.enabled} onChange={(event) => onChange({ enabled: event.target.checked })} type="checkbox" /> In use</label>
        <div className="comb-form">{line("Page at another address", "override_frontend_url", product.default_frontend_url)}{line("API at another address", "override_api_url", product.default_api_url)}</div>
        {product.slug === "hive-core" ? null : <label className="comb-field"><span>New service token</span><input autoComplete="off" className="comb-input" onChange={(event) => onChange({ service_token: event.target.value })} placeholder={product.service_token_configured ? "It has one. Write here only to replace it" : "It has none"} type="password" value={product.service_token ?? ""} /><small className="comb-fine">It can be written here, but never read back.</small></label>}
        <label className="comb-field"><span>Notes</span><textarea className="comb-input" onChange={(event) => onChange({ notes: event.target.value })} rows={2} value={product.notes} /></label>
      </div>
    </details>
  );
}

export function ProductSettings({ onChange, settings }: Change) {
  return <Panel><PanelHead note="Which products HiveCore works with, and where it finds them" title="Products" />{settings.products.map((product) => <Product key={product.slug} onChange={(patch) => onChange({ ...settings, products: settings.products.map((item) => (item.slug === product.slug ? { ...item, ...patch } : item)) })} product={product} />)}</Panel>;
}
