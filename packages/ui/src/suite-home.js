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

/** So many failures one after the other are a pattern, and no longer one bad run. */
export const FAILING_STREAK = 3;

/** A product can answer perfectly well while everything it does fails. Those are two facts. */
export function isFailing(product) {
  return (product.counts?.failed_in_a_row || 0) >= FAILING_STREAK;
}

const plural = (count, one, many = `${one}s`) => `${count} ${count === 1 ? one : many}`;

/**
 * What needs someone: one for each approval and message, and one for each product that is down
 * or had a failed run in the last day. The badge, the tile and the list all count this way, so
 * ten failures of one product are one thing to look at. `total` is null when nothing was read.
 */
export function attentionOf(home) {
  if (!home) return { total: null, words: "" };
  const inUse = home.products.filter((product) => product.enabled);
  const down = inUse.filter((product) => product.status === "offline");
  const failed = inUse.filter((product) => product.status !== "offline" && product.counts?.failed);
  const approvals = home.approvals?.length || 0;
  const messages = home.messages?.length || 0;
  const total = approvals + messages + down.length + failed.length;
  const read = home.approvals || home.messages || inUse.some((product) => product.counts);
  const words = [
    approvals && plural(approvals, "approval"), messages && plural(messages, "message"),
    down.length && `${plural(down.length, "product")} down`, failed.length && `${plural(failed.length, "product")} with failed runs`,
  ].filter(Boolean).join(", ");
  return { down, failed, total: total || (read ? 0 : null), words };
}
