import bee from "@patchhivehq/ui/brand/tendwright.webp";
import { Honeycomb, ProductIcon } from "@patchhivehq/ui/honeycomb";
import { StatusDot, statusWord } from "@patchhivehq/ui/sidebar";
import type { HomeJob, HomeProduct } from "@patchhivehq/ui/suite-home";
import { HONEYCOMB_ROWS, productAddress, suiteProduct } from "@patchhivehq/ui/suite-products";

import { delay } from "./overview";

/** One cell for each specialist in use, around HiveCore. A cell opens its specialist. */
export function Comb({ products, working }: { products: HomeProduct[]; working: HomeJob[] }) {
  const find = (slug: string) => products.find((product) => product.slug === slug && product.enabled);
  const rows = HONEYCOMB_ROWS.map((row) => {
    const shown = row.filter((slug) => slug !== "hive-core" && find(slug));
    // HiveCore stays in the middle of its row, also when a specialist beside it is off.
    if (row.includes("hive-core")) shown.splice(Math.floor(shown.length / 2), 0, "hive-core");
    return shown;
  }).filter((row) => row.length);
  return (
    <nav aria-label="Open a specialist" className="home-comb">
      <Honeycomb
        cell={(slug) => {
          const known = suiteProduct(slug);
          const product = find(slug);
          if (slug === "hive-core" || !product) {
            return <span className="honeycomb-cell" data-product="hive-core" key={slug}><img alt="HiveCore" src={bee} /></span>;
          }
          const busy = working.some((job) => job.product === slug);
          const words = `${known.name}: ${busy ? "working now, " : ""}${statusWord(product.status)}, ${delay(product)}`;
          return (
            <a aria-label={words} className="honeycomb-cell" data-product={slug} data-working={busy || undefined} href={productAddress(slug)} key={slug} title={words}>
              <ProductIcon product={known} size={26} />
              <span className="honeycomb-name">{known.name}</span>
              <StatusDot status={product.status} />
            </a>
          );
        }}
        rows={rows}
      />
    </nav>
  );
}
