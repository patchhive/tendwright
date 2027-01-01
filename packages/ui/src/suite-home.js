// What Tendwright's sidebar and front page show: one small answer from HiveCore.
import { useCallback, useEffect, useState } from "react";
import { tendwrightJson } from "./tendwright.js";

const ADDRESS = "/api/products/hive-core/home";
const KNOWN_KEY = "tendwright.products";
const EVERY = 15_000;

/** Which products were in use a page ago, so that the list does not blink. Their status is old. */
function knownProducts() {
  try {
    const slugs = JSON.parse(window.sessionStorage.getItem(KNOWN_KEY) || "[]");
    return slugs.map((slug) => ({ slug, enabled: true, status: "unknown", latency_ms: null, counts: null }));
  } catch {
    return [];
  }
}

function keep(products) {
  try {
    window.sessionStorage.setItem(KNOWN_KEY, JSON.stringify(products.filter((product) => product.enabled).map((product) => product.slug)));
  } catch {
    // The list only blinks.
  }
}

/** `home` is null until the first answer. After a failed read its statuses are unknown. */
export function useSuiteHome(on = true, every = EVERY) {
  const [read, setRead] = useState(() => ({ home: null, products: on ? knownProducts() : [], failed: false }));

  const refresh = useCallback(async () => {
    try {
      const { data } = await tendwrightJson(ADDRESS);
      keep(data.products);
      setRead({ home: data, products: data.products, failed: false });
    } catch {
      setRead(({ products }) => ({
        home: null,
        products: products.map((product) => ({ ...product, status: "unknown", latency_ms: null, counts: null })),
        failed: true,
      }));
    }
  }, []);

  useEffect(() => {
    if (!on) return undefined;
    const look = () => { if (!document.hidden) refresh(); };
    refresh();
    const timer = setInterval(look, every);
    document.addEventListener("visibilitychange", look);
    return () => {
      clearInterval(timer);
      document.removeEventListener("visibilitychange", look);
    };
  }, [every, on, refresh]);

  return { ...read, refresh };
}

/** Approvals that wait and runs that failed in the last day. Null when neither could be read. */
export function waitingCount(home) {
  if (!home) return null;
  const failed = home.products.filter((product) => product.enabled && product.counts).reduce((sum, product) => sum + product.counts.failed, 0);
  const total = (home.approvals?.length || 0) + failed;
  return total || (home.approvals ? 0 : null);
}
