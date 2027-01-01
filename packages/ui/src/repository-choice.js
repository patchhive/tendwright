// Which repository a page is about. In Tendwright the choice follows someone from page to page.
import { useCallback, useState } from "react";

const same = (left, right) => String(left).toLowerCase() === String(right).toLowerCase();

/** Whether something is about the chosen repository. No choice stands for all of them. */
export function inRepository(name, chosen) {
  return !chosen || Boolean(name && same(name, chosen));
}

/** Every repository in `names` once, in order. The chosen one is always there. */
export function repositoryList(names, chosen = "") {
  const list = [];
  for (const name of [chosen, ...names]) if (name && !list.some((known) => same(known, name))) list.push(name);
  return list.sort((left, right) => left.localeCompare(right));
}

export function readRepository(storage, key) {
  try {
    const name = storage.getItem(key) || "";
    return /^[^/\s]+\/[^/\s]+$/.test(name) ? name : "";
  } catch {
    return "";
  }
}

export function useRepositoryChoice(key = "tendwright.repository") {
  const [chosen, setChosen] = useState(() => (key ? readRepository(window.localStorage, key) : ""));
  const choose = useCallback((name) => {
    setChosen(name);
    try {
      if (name) window.localStorage.setItem(key, name);
      else window.localStorage.removeItem(key);
    } catch {
      // The choice lasts until the page closes.
    }
  }, [key]);
  return [chosen, choose];
}
