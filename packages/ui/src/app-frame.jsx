import { useCallback, useEffect, useRef, useState } from "react";
import { Menu } from "lucide-react";
import { Badge, Sidebar } from "./sidebar.jsx";
import { isSidebarShortcut, readSidebar, rememberWorkspace, setSidebar, toggleSidebar } from "./sidebar-store.js";
import { attentionOf, useSuiteHome } from "./suite-home.js";
import { IN_TENDWRIGHT, signOut } from "./tendwright.js";

const NARROW = "(max-width: 1100px)";

function useNarrow() {
  const [narrow, setNarrow] = useState(() => window.matchMedia(NARROW).matches);
  useEffect(() => {
    const media = window.matchMedia(NARROW);
    const look = () => setNarrow(media.matches);
    media.addEventListener("change", look);
    return () => media.removeEventListener("change", look);
  }, []);
  return narrow;
}

async function leaveTendwright() {
  await signOut().catch(() => {});
  window.sessionStorage.clear();
  window.location.assign("/");
}

/**
 * The sidebar and the page beside it. `header` fills the bar at the top. A page without one
 * gets the bar only when it has to hold the menu button.
 */
export function AppFrame({ activeSection = "", children, failedRuns = 0, header = null, icon, name, onSection = () => {}, onSignOut, productKey, sections = [], suite: given }) {
  const narrow = useNarrow();
  const [side, setSide] = useState(readSidebar);
  const [open, setOpen] = useState(false);
  const menuButton = useRef(null);
  const own = useSuiteHome(IN_TENDWRIGHT && !given);
  const suite = IN_TENDWRIGHT ? given || own : null;
  const drawer = narrow;
  const hidden = drawer ? !open : side.state === "hidden";

  const change = useCallback((state) => setSide((current) => setSidebar(current, state)), []);
  const close = useCallback(() => setOpen(false), []);

  useEffect(() => { if (IN_TENDWRIGHT) rememberWorkspace(productKey); }, [productKey]);
  useEffect(() => { if (!narrow) setOpen(false); }, [narrow]);
  useEffect(() => {
    const onKey = (event) => {
      if (event.key === "Escape" && open) close();
      if (!isSidebarShortcut(event)) return;
      event.preventDefault();
      if (narrow) setOpen((current) => !current);
      else setSide(toggleSidebar);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [close, narrow, open]);

  // Focus follows the menu: into the drawer, and to the menu button when the menu goes away.
  // A window that only changes its width moves the menu too, but nobody asked for the focus then.
  const was = useRef({ hidden, narrow });
  useEffect(() => {
    const before = was.current;
    was.current = { hidden, narrow };
    if (before.hidden === hidden || before.narrow !== narrow) return;
    if (hidden) menuButton.current?.focus();
    else document.querySelector("#comb-side a, #comb-side button")?.focus({ preventScroll: true });
  }, [hidden, narrow]);

  const attention = suite ? attentionOf(suite.home) : { total: failedRuns, words: "failed runs" };
  return (
    <div className="comb-frame" data-drawer={drawer || undefined} data-open={open || undefined} data-side={drawer ? undefined : side.state}>
      <Sidebar
        activeSection={activeSection}
        drawer={drawer}
        icon={icon}
        name={name}
        onChangeState={change}
        onClose={close}
        onSection={onSection}
        onSignOut={suite ? leaveTendwright : onSignOut}
        productKey={productKey}
        sections={sections}
        state={side.state}
        suite={suite}
      />
      {drawer && open ? <div aria-hidden="true" className="comb-shade" onClick={close} /> : null}
      <div className="comb-page" inert={drawer && open}>
        {header || hidden ? (
          <div className="comb-bar">
            {hidden ? <button aria-controls="comb-side" aria-expanded="false" className="comb-icon-button comb-menu" onClick={() => (drawer ? setOpen(true) : change(side.shown))} ref={menuButton} type="button"><Menu aria-hidden="true" size={19} /><span className="sr-only">Open the menu</span><Badge count={attention.total} label={suite ? `need attention: ${attention.words}` : attention.words} title={suite ? `Needs attention: ${attention.words}` : undefined} /></button> : null}
            {header}
          </div>
        ) : null}
        {children}
      </div>
    </div>
  );
}
