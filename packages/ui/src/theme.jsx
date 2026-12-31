import { useCallback, useEffect, useState } from "react";
import { PATCHHIVE_THEME_KEY, resolvePatchHiveTheme } from "./theme-choice.js";

export { PATCHHIVE_THEME_BOOTSTRAP, PATCHHIVE_THEME_KEY } from "./theme-choice.js";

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
    const onStorage = (event) => {
      if (event.key === PATCHHIVE_THEME_KEY || event.key === null) {
        setTheme(readPatchHiveTheme());
      }
    };
    media.addEventListener("change", onSystemTheme);
    window.addEventListener("storage", onStorage);
    return () => {
      media.removeEventListener("change", onSystemTheme);
      window.removeEventListener("storage", onStorage);
    };
  }, []);

  const toggleTheme = useCallback(() => {
    setTheme((current) => {
      const next = current === "dark" ? "light" : "dark";
      storage()?.setItem(PATCHHIVE_THEME_KEY, next);
      applyPatchHiveTheme(next);
      return next;
    });
  }, []);

  return { dark: theme === "dark", theme, toggleTheme };
}
