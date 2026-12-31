export const PATCHHIVE_THEME_KEY = "patchhive.theme";
export const PATCHHIVE_THEME_DEFAULT_KEY = "patchhive.theme.default";

// Every index.html holds this text, so that the theme is set before the first paint.
// The tests compare the copies. A stored choice wins. Without one, a browser that already
// used PatchHive keeps following the system, and a new one starts dark. That answer is
// saved, because each page stores its open tab and would look "already used" next time.
export const PATCHHIVE_THEME_BOOTSTRAP = `(function(){var d=true,r=document.documentElement;try{var s=localStorage,v=s.getItem("${PATCHHIVE_THEME_KEY}"),k="${PATCHHIVE_THEME_DEFAULT_KEY}",f=s.getItem(k);if(f!=="dark"&&f!=="system"){f="dark";for(var i=0;i<s.length;i++)if(/\\.v3\\.tab$/.test(s.key(i)))f="system";s.setItem(k,f)}d=v==="dark"||(v!=="light"&&(f==="dark"||matchMedia("(prefers-color-scheme: dark)").matches))}catch(_){}r.classList.toggle("dark",d);r.style.colorScheme=d?"dark":"light"})();`;

/** The theme for this browser, once the page's inline script has saved its default. */
export function resolvePatchHiveTheme(storage, systemPrefersDark) {
  const chosen = storage?.getItem(PATCHHIVE_THEME_KEY);
  if (chosen === "dark" || chosen === "light") return chosen;
  const followsSystem = storage?.getItem(PATCHHIVE_THEME_DEFAULT_KEY) === "system";
  return !followsSystem || systemPrefersDark ? "dark" : "light";
}
