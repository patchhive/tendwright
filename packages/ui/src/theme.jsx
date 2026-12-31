import { useCallback, useEffect, useState } from "react";
import { PATCHHIVE_THEME_KEY, resolvePatchHiveTheme } from "./theme-choice.js";

export { PATCHHIVE_THEME_BOOTSTRAP, PATCHHIVE_THEME_KEY } from "./theme-choice.js";

// A page can have two theme buttons. This keeps them the same.
const THEME_CHOSEN = "patchhive-theme-chosen";

function storage() {
  if (typeof window === "undefined") return null;
  try {
    return window.localStorage;
  } catch {
    return null;
  }
}

export function readPatchHiveTheme() {
  const systemPrefersDark = Boolean(window.matchMedia?.("(prefers-color-scheme: dark)").matches);
  return resolvePatchHiveTheme(storage(), systemPrefersDark);
}

export function applyPatchHiveTheme(theme) {
  if (typeof document === "undefined") return;
  document.documentElement.classList.toggle("dark", theme === "dark");
  document.documentElement.style.colorScheme = theme;
}

export function usePatchHiveTheme() {
  const [theme, setTheme] = useState(() => (
    typeof window === "undefined" ? "dark" : readPatchHiveTheme()
  ));

  useEffect(() => {
    applyPatchHiveTheme(theme);
  }, [theme]);

  useEffect(() => {
    const media = window.matchMedia("(prefers-color-scheme: dark)");
    const onSystemTheme = () => setTheme(readPatchHiveTheme());
    const onChosen = (event) => setTheme(event.detail);
    const onStorage = (event) => {
      if (event.key === PATCHHIVE_THEME_KEY || event.key === null) {
        setTheme(readPatchHiveTheme());
      }
    };
    media.addEventListener("change", onSystemTheme);
    window.addEventListener("storage", onStorage);
    window.addEventListener(THEME_CHOSEN, onChosen);
    return () => {
      media.removeEventListener("change", onSystemTheme);
      window.removeEventListener("storage", onStorage);
      window.removeEventListener(THEME_CHOSEN, onChosen);
    };
  }, []);

  const toggleTheme = useCallback(() => {
    const next = theme === "dark" ? "light" : "dark";
    storage()?.setItem(PATCHHIVE_THEME_KEY, next);
    setTheme(next);
    applyPatchHiveTheme(next);
    window.dispatchEvent(new CustomEvent(THEME_CHOSEN, { detail: next }));
  }, [theme]);

  return { dark: theme === "dark", theme, toggleTheme };
}
