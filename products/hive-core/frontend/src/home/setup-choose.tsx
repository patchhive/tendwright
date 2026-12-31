import { useEffect, useState } from "react";
import { Honeycomb, ProductIcon } from "@patchhivehq/ui/honeycomb";
import { HONEYCOMB_ROWS, suiteProduct } from "@patchhivehq/ui/suite-products";

import { fetchSettings, saveSettings, type SettingsResponse } from "@/lib/control-plane";
import { Problem, messageOf } from "./frame";

const ROWS = HONEYCOMB_ROWS.map((row) => row.filter((slug) => slug !== "hive-core"));
const SPECIALISTS = ROWS.flat();

export function ChooseStep({ onDone }: { onDone: () => void }) {
  const [settings, setSettings] = useState<SettingsResponse | null>(null);
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState("");

  useEffect(() => {
    fetchSettings().then(setSettings, (cause) => setProblem(messageOf(cause)));
  }, []);

  const isOn = (slug: string) => Boolean(settings?.products.find((product) => product.slug === slug)?.enabled);
  const toggle = (slug: string) =>
    setSettings(
      (current) =>
        current && {
          ...current,
          products: current.products.map((product) =>
            product.slug === slug ? { ...product, enabled: !product.enabled } : product,
          ),
        },
    );
  const count = SPECIALISTS.filter(isOn).length;

  async function save() {
    if (!settings) return;
    setBusy(true);
    setProblem("");
    try {
      await saveSettings(settings);
      onDone();
    } catch (cause) {
      setProblem(messageOf(cause));
      setBusy(false);
    }
  }

  return (
    <section className="step">
      <h1>Choose your specialists</h1>
      <p>Pick the ones you want to use. You can change this later.</p>
      {settings && (
        <Honeycomb
          aria-label="Specialists"
          cell={(slug) => {
            const product = suiteProduct(slug);
            return (
              <button
                aria-pressed={isOn(slug)}
                className="honeycomb-cell"
                data-product={slug}
                key={slug}
                onClick={() => toggle(slug)}
                type="button"
              >
                <ProductIcon product={product} size={24} />
                <span className="honeycomb-name">{product.name}</span>
              </button>
            );
          }}
          className="setup-comb"
          role="group"
          rows={ROWS}
        />
      )}
      <Problem>{problem}</Problem>
      <div className="field-row">
        <button className="button button-main" disabled={busy || !settings || count === 0} onClick={save} type="button">
          {busy ? "Saving…" : "Continue"}
        </button>
        {settings && (
          <span role="status">
            {count} of {SPECIALISTS.length} chosen
          </span>
        )}
      </div>
    </section>
  );
}
