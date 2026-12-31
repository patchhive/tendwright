// What the sidebar remembers in this browser, and the order in which it lists the products.
// Tendwright's pages share one address, so they share these choices.

const DESKTOP_KEY = "patchhive.sidebar.desktop";
const PINS_KEY = "tendwright.pins";
const LAST_KEY = "tendwright.last";
const OPENED_KEY = "tendwright.opened";
const VISIBLE = ["expanded", "compact"];

function read(storage, key) {
  try {
    return JSON.parse(storage().getItem(key) || "null");
  } catch {
    return null;
  }
}

function write(storage, key, value) {
  try {
    storage().setItem(key, JSON.stringify(value));
  } catch {
    // The page works without it. It only forgets.
  }
}

const browser = () => window.localStorage;
const thisTab = () => window.sessionStorage;

/** `state` is expanded, compact or hidden. `shown` is what the shortcut brings back. */
export function readSidebar() {
  const saved = read(browser, DESKTOP_KEY) || {};
  const shown = VISIBLE.includes(saved.shown) ? saved.shown : "expanded";
  return { state: saved.state === "hidden" ? "hidden" : shown, shown };
}

export function setSidebar(current, state) {
  const next = { state, shown: state === "hidden" ? current.shown : state };
  write(browser, DESKTOP_KEY, next);
  return next;
}

export function toggleSidebar(current) {
  return setSidebar(current, current.state === "hidden" ? current.shown : "hidden");
}

/** Ctrl+B or ⌘B, but not while someone is typing. */
export function isSidebarShortcut(event) {
  if (event.key?.toLowerCase() !== "b" || !(event.ctrlKey || event.metaKey)) return false;
  if (event.altKey || event.shiftKey || event.repeat || event.defaultPrevented) return false;
  const target = event.target;
  return !target?.isContentEditable && !["INPUT", "TEXTAREA", "SELECT"].includes(target?.tagName);
}

export function readPins() {
  const pins = read(browser, PINS_KEY);
  return Array.isArray(pins) ? pins.filter((slug) => typeof slug === "string") : [];
}

export function savePins(pins) {
  write(browser, PINS_KEY, pins);
  return pins;
}

export function togglePin(pins, slug) {
  return pins.includes(slug) ? pins.filter((pin) => pin !== slug) : [...pins, slug];
}

/** Put one pin where another one is. The rest keep their order. */
export function movePin(pins, slug, target) {
  const to = pins.indexOf(target);
  if (to < 0 || !pins.includes(slug)) return pins;
  const next = pins.filter((pin) => pin !== slug);
  next.splice(to, 0, slug);
  return next;
}

/** Pins first, in their own order. */
export function inSidebarOrder(products, pins) {
  const pinned = pins.flatMap((slug) => products.filter((product) => product.slug === slug));
  return [...pinned, ...products.filter((product) => !pins.includes(product.slug))];
}

/** Every page says so when it opens, so that Tendwright can return here next time. */
export function rememberWorkspace(slug) {
  write(browser, LAST_KEY, slug);
  write(thisTab, OPENED_KEY, true);
}

/**
 * The specialist to return to when someone opens Tendwright's own address. None on a first
 * visit, or when this tab is already in Tendwright: then the front page was asked for.
 */
export function workspaceToReopen({ search, hash }) {
  if (search || hash || read(thisTab, OPENED_KEY)) return null;
  const last = read(browser, LAST_KEY);
  return typeof last === "string" && last !== "hive-core" ? last : null;
}
