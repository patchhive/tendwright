// Which commands someone uses most. It stays in this browser.
const KEY = "hive.frecency";
const SHOWN = 5;

type Uses = Record<string, { count: number; last: number }>;

function read(): Uses {
  try {
    const saved = JSON.parse(window.localStorage.getItem(KEY) ?? "{}");
    return saved && typeof saved === "object" ? saved : {};
  } catch {
    return {};
  }
}

/** Used often and lately comes first. */
export function rank(uses: Uses, now: number): string[] {
  const score = ({ count, last }: Uses[string]) => count / (1 + Math.max(0, (now - last) / 3_600_000) * 0.5);
  return Object.entries(uses).sort(([, left], [, right]) => score(right) - score(left)).slice(0, SHOWN).map(([key]) => key);
}

export const habits = () => rank(read(), Date.now());

export function used(key: string): void {
  const uses = read();
  try {
    window.localStorage.setItem(KEY, JSON.stringify({ ...uses, [key]: { count: (uses[key]?.count ?? 0) + 1, last: Date.now() } }));
  } catch {
    // Nothing is remembered then.
  }
}

export function clearHabits(): void {
  try {
    window.localStorage.removeItem(KEY);
  } catch {
    // There was nothing to forget.
  }
}
