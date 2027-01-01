// What every page of HiveCore has: the command palette, shortcuts, the display menu, and the
// dialogs that open from anywhere.
import { createContext, useCallback, useContext, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { Bell, BellOff, ChevronDown, CircleHelp, Compass, OctagonPause, OctagonX, Play, Palette, ScanLine, Search, Sparkles, Zap } from "lucide-react";
import { Dialog } from "@patchhivehq/ui";
import type { SuiteRead } from "@patchhivehq/ui/suite-home";
import { statusWord } from "@patchhivehq/ui/sidebar";

import type { PauseTarget } from "@/lib/control-plane";
import { go } from "./address";
import { AskDialog, useAsk } from "./ask";
import { DispatchDialog } from "./dispatch";
import { flip, useAlarm, useDisplay } from "./display";
import { EmergencyDialog, STOP_ADDRESS } from "./emergency";
import { Notices } from "./notices";
import { Palette as CommandPalette } from "./palette";
import { PauseDialog, resumeWork } from "./pause";
import { PARTS, SECTIONS } from "./sections";
import { Tour, startTour } from "./tour";

type Open = { name: "palette" | "keys" | "ask" | "dispatch" | "emergency" } | { name: "pause"; target: PauseTarget } | null;

interface ShellValue {
  ask: () => void;
  dispatch: () => void;
  emergency: () => void;
  keys: () => void;
  palette: () => void;
  pause: (target: PauseTarget) => void;
  /** Read everything on the page again now. */
  refresh: () => void;
  suite: SuiteRead;
}

const Context = createContext<ShellValue | null>(null);

export function useShell(): ShellValue {
  const value = useContext(Context);
  if (!value) throw new Error("useShell needs a Shell around it.");
  return value;
}

const typing = (target: EventTarget | null) => target instanceof HTMLElement && (target.isContentEditable || ["INPUT", "TEXTAREA", "SELECT"].includes(target.tagName));

export function Shell({ children, onRefresh, suite }: { children: ReactNode; onRefresh: () => void; suite: SuiteRead }) {
  const [open, setOpen] = useState<Open>(null);
  const display = useDisplay();
  const question = useAsk();
  const close = useCallback(() => setOpen(null), []);
  const { home, refresh: readSuite } = suite;
  const refresh = useCallback(() => { onRefresh(); void readSuite(); }, [onRefresh, readSuite]);
  useAlarm(display.alarm, home ? home.products.filter((product) => product.enabled && statusWord(product.status) === "down").length : null);

  const gone = useRef(0);
  const isOpen = open !== null;
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (event.key.toLowerCase() === "k" && (event.metaKey || event.ctrlKey) && !event.shiftKey && !event.altKey) {
        event.preventDefault();
        setOpen((now) => (now?.name === "palette" ? null : { name: "palette" }));
        return;
      }
      if (isOpen || event.defaultPrevented || event.metaKey || event.ctrlKey || event.altKey || event.repeat || typing(event.target) || document.querySelector("dialog[open]")) return;
      const key = event.key.toLowerCase();
      if (Date.now() - gone.current < 900) {
        gone.current = 0;
        const place = [...SECTIONS, ...PARTS].find((section) => section.key === key);
        if (place) { event.preventDefault(); go(place.href); return; }
      }
      if (key === "g") gone.current = Date.now();
      else if (key === "/") { event.preventDefault(); setOpen({ name: "palette" }); }
      else if (key === "?") { event.preventDefault(); setOpen({ name: "keys" }); }
      else if (key === "t") flip("accent");
      else if (key === "s") flip("scanline");
      else if (key === "m") flip("alarm");
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [isOpen]);

  const value = useMemo<ShellValue>(() => ({
    ask: () => setOpen({ name: "ask" }),
    dispatch: () => setOpen({ name: "dispatch" }),
    emergency: () => setOpen({ name: "emergency" }),
    keys: () => setOpen({ name: "keys" }),
    palette: () => setOpen({ name: "palette" }),
    pause: (target) => setOpen({ name: "pause", target }),
    refresh,
    suite,
  }), [refresh, suite]);

  return (
    <Context.Provider value={value}>
      {children}
      {open?.name === "palette" ? <CommandPalette onClose={close} /> : null}
      {open?.name === "keys" ? <Keys onClose={close} /> : null}
      {open?.name === "ask" ? <AskDialog ask={question} onClose={close} /> : null}
      {open?.name === "dispatch" ? <DispatchDialog onClose={close} onDone={refresh} /> : null}
      {open?.name === "pause" ? <PauseDialog onClose={close} onDone={() => { close(); refresh(); }} target={open.target} /> : null}
      {open?.name === "emergency" ? <EmergencyDialog onClose={close} onDone={() => { close(); refresh(); go(STOP_ADDRESS); }} /> : null}
      <Tour />
      <Notices />
    </Context.Provider>
  );
}

const mac = /mac|iphone|ipad/i.test(navigator.platform);

/** The buttons at the end of the bar over every page. */
export function ShellBar() {
  const shell = useShell();
  const display = useDisplay();
  const menu = useRef<HTMLDetailsElement>(null);
  const paused = shell.suite.home?.pause;
  const stopped = shell.suite.home?.emergency_stop;
  const choose = (run: () => void) => () => { if (menu.current) menu.current.open = false; run(); };

  useEffect(() => {
    const leave = (event: Event) => {
      const box = menu.current;
      if (!box?.open || (event instanceof KeyboardEvent ? event.key !== "Escape" : box.contains(event.target as Node))) return;
      box.open = false;
      if (event instanceof KeyboardEvent) box.querySelector("summary")?.focus();
    };
    window.addEventListener("pointerdown", leave);
    window.addEventListener("keydown", leave);
    return () => { window.removeEventListener("pointerdown", leave); window.removeEventListener("keydown", leave); };
  }, []);

  const items: [string, typeof Bell, () => void, string?, boolean?][] = [
    ["Ask the Hive", Sparkles, shell.ask],
    ["Dispatch an action", Zap, shell.dispatch],
    [display.accent === "amber" ? "Cyan instead of amber" : "Amber instead of cyan", Palette, () => flip("accent"), "t"],
    ["Scanline", ScanLine, () => flip("scanline"), "s", display.scanline],
    ["Alarm when one goes down", display.alarm ? Bell : BellOff, () => flip("alarm"), "m", display.alarm],
    ["Take the tour", Compass, startTour],
    ["Keyboard shortcuts", CircleHelp, shell.keys, "?"],
  ];
  return (
    <div className="shell-bar">
      <Clock />
      <button className="comb-button shell-search" data-small onClick={shell.palette} type="button"><Search aria-hidden="true" size={15} /><span>Find anything</span><kbd>{mac ? "⌘K" : "Ctrl K"}</kbd></button>
      <details className="shell-menu" ref={menu}>
        <summary className="comb-button" data-small>More<ChevronDown aria-hidden="true" size={15} /></summary>
        <div>
          {items.map(([label, Icon, run, key, on]) => <button aria-pressed={on} key={label} onClick={choose(run)} type="button"><Icon aria-hidden="true" size={16} /><span>{label}</span>{on === undefined ? null : <small>{on ? "on" : "off"}</small>}{key ? <kbd>{key}</kbd> : null}</button>)}
        </div>
      </details>
      {stopped ? null : paused ? <button aria-label="Resume new work" className="comb-button" data-small onClick={() => void resumeWork({ scope: "suite" }, shell.refresh)} type="button"><Play aria-hidden="true" size={16} /><span className="shell-words">Resume new work</span></button>
        : paused === "" ? <button aria-label="Pause new work" className="comb-button" data-danger data-small onClick={() => shell.pause({ scope: "suite" })} type="button"><OctagonPause aria-hidden="true" size={16} /><span className="shell-words">Pause new work</span></button> : null}
      {stopped ? <a aria-label="The emergency stop is on. Show it" className="comb-button" data-alarm data-small href={STOP_ADDRESS}><OctagonX aria-hidden="true" size={16} /><span className="shell-words">Emergency stop is on</span></a>
        : <button aria-label="Emergency stop" className="comb-button" data-alarm data-small onClick={shell.emergency} type="button"><OctagonX aria-hidden="true" size={16} /><span className="shell-words">Emergency stop</span></button>}
    </div>
  );
}

function Clock() {
  const [now, setNow] = useState(() => new Date());
  useEffect(() => {
    const timer = setInterval(() => setNow(new Date()), 1000);
    return () => clearInterval(timer);
  }, []);
  return <time className="shell-clock" dateTime={now.toISOString()}>{now.toLocaleTimeString([], { hour: "numeric", minute: "2-digit", second: "2-digit" })}</time>;
}

const Key = ({ children }: { children: string }) => <kbd>{children}</kbd>;

function Keys({ onClose }: { onClose: () => void }) {
  const groups: [string, [string[], string][]][] = [
    ["Anywhere", [[[mac ? "⌘" : "Ctrl", "K"], "Find anything"], [["/"], "Find anything"], [[mac ? "⌘" : "Ctrl", "B"], "Hide or show the sidebar"], [["Esc"], "Close a window"], [["?"], "This list"]]],
    ["Display", [[["T"], "Amber or cyan"], [["S"], "Scanline on or off"], [["M"], "Alarm on or off"]]],
    ["Go to", [...SECTIONS, ...PARTS].map((section) => [["G", section.key.toUpperCase()], section.label])],
  ];
  return (
    <Dialog onClose={onClose} title="Keyboard shortcuts">
      <p>Press G and then a letter to change page. The single letters do nothing while you type.</p>
      <div className="keys">{groups.map(([name, rows]) => (
        <section key={name}><h3>{name}</h3><dl>{rows.map(([keys, label]) => <div key={keys.join()}><dt>{keys.map((key) => <Key key={key}>{key}</Key>)}</dt><dd>{label}</dd></div>)}</dl></section>
      ))}</div>
    </Dialog>
  );
}
