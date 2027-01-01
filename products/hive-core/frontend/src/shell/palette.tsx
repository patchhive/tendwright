import { useEffect, useMemo, useRef, useState } from "react";
import { Search } from "lucide-react";
import { Dialog, age } from "@patchhivehq/ui";
import { productWord } from "@patchhivehq/ui/sidebar";
import { productAddress, suiteProduct } from "@patchhivehq/ui/suite-products";

import { startReadyFleet } from "@/lib/bootstrap";
import { KINDS, SHORTEST, recordAddress, recordState, recordTitle, searchRecords, type Records } from "@/lib/search";
import { go } from "./address";
import { flip } from "./display";
import { STOP_ADDRESS } from "./emergency";
import { messageOf, tell } from "./notices";
import { clearHabits, habits, used } from "./habits";
import { remember } from "./session-log";
import { PARTS, SECTIONS } from "./sections";
import { useShell } from "./shell";
import { startTour } from "./tour";

export interface Command {
  key: string;
  group: string;
  label: string;
  hint?: string;
  words?: string;
  run: () => void;
}

/** Every word someone types has to be somewhere in the command. */
export function findCommands(commands: Command[], query: string): Command[] {
  const words = query.toLowerCase().split(/\s+/).filter(Boolean);
  return commands.filter((command) => {
    const text = `${command.group} ${command.label} ${command.hint ?? ""} ${command.words ?? ""}`.toLowerCase();
    return words.every((word) => text.includes(word));
  });
}

/** What the server knows about this search. Nothing while it is still being asked. */
function useRecords(query: string): { records: Records | null; problem: string; asked: boolean } {
  const [answer, setAnswer] = useState<{ query: string; records: Records | null; problem: string }>({ query: "", records: null, problem: "" });
  const asked = query.length >= SHORTEST;
  useEffect(() => {
    if (!asked) return;
    const call = new AbortController();
    const settle = (records: Records | null, problem: string) => { if (!call.signal.aborted) setAnswer({ query, records, problem }); };
    const timer = setTimeout(() => void searchRecords(query, call.signal).then((records) => settle(records, ""), (cause) => settle(null, messageOf(cause))), 250);
    return () => { clearTimeout(timer); call.abort(); };
  }, [asked, query]);
  return answer.query === query ? { ...answer, asked } : { records: null, problem: "", asked };
}

const RECORD = "record:";

/** Each record as a command that opens it. */
export function recordCommands(records: Records): Command[] {
  return KINDS.flatMap(({ id, label }) => {
    const { items, total } = records[id];
    return items.map((found): Command => {
      const address = recordAddress(id, found);
      return {
        key: `${RECORD}${id}:${found.product ?? ""}:${found.id}`,
        group: total > items.length ? `${label}, the newest ${items.length} of ${total}` : label,
        label: recordTitle(id, found),
        hint: [found.product && id !== "incidents" && suiteProduct(found.product)?.name, recordState(id, found), id === "runs" && found.at && age(found.at)].filter(Boolean).join(", "),
        run: () => (id === "pull_requests" ? address && window.open(address, "_blank", "noopener") : go(address)),
      };
    });
  });
}

/** What the search could not cover. */
function Limits({ records }: { records: Records }) {
  const silent = records.silent.map(({ product }) => suiteProduct(product)?.name ?? product);
  return (
    <>
      {silent.length ? <p className="comb-notice" data-tone="warn" role="status">Runs of {silent.join(", ")} were not searched. {[...new Set(records.silent.map(({ problem }) => problem))].join(" ")}</p> : null}
      <p className="comb-fine">Runs are the newest of each specialist. The full id of a run also finds an older one.</p>
    </>
  );
}

async function startFleet(refresh: () => void) {
  const { data, message } = await startReadyFleet();
  if (!data) return tell("bad", "The specialists could not be started", message);
  remember({ kind: "action", title: "Started every ready specialist" });
  tell("good", "Starting every ready specialist", "See Setup for its progress.");
  refresh();
  go("/control/#setup");
}

export function Palette({ onClose }: { onClose: () => void }) {
  const shell = useShell();
  const [query, setQuery] = useState("");
  const [at, setAt] = useState(0);
  const [confirming, setConfirming] = useState(false);
  const [known, setKnown] = useState(habits);
  const list = useRef<HTMLDivElement>(null);
  const { products } = shell.suite;

  const commands = useMemo<Command[]>(() => {
    const inUse = products.filter((product) => product.enabled && product.slug !== "hive-core" && suiteProduct(product.slug));
    const snapshot = () => navigator.clipboard.writeText(JSON.stringify(products.map(({ slug, enabled, status, latency_ms, counts }) => ({ slug, enabled, status, latency_ms, counts })), null, 2));
    return [
      ...SECTIONS.map((section): Command => ({ key: `nav:${section.id}`, group: "Pages", label: section.label, hint: `G ${section.key.toUpperCase()}`, run: () => go(section.href) })),
      ...PARTS.map((part): Command => ({ key: `nav:${part.id}`, group: "Pages", label: part.label, hint: `G ${part.key.toUpperCase()}`, run: () => go(part.href) })),
      ...inUse.map((product): Command => ({ key: `product:${product.slug}`, group: "Specialists", label: suiteProduct(product.slug).name, hint: productWord(product), words: suiteProduct(product.slug).job, run: () => go(productAddress(product.slug)) })),
      { key: "action:ask", group: "Actions", label: "Ask the Hive", words: "question ai", run: shell.ask },
      { key: "action:dispatch", group: "Actions", label: "Dispatch an action", words: "send run specialist", run: shell.dispatch },
      { key: "action:pause", group: "Actions", label: "Pause new work", words: "stop halt suite", run: () => shell.pause({ scope: "suite" }) },
      shell.suite.home?.emergency_stop
        ? { key: "action:emergency", group: "Actions", label: "Show the emergency stop", hint: "on", words: "end cancel halt", run: () => go(STOP_ADDRESS) }
        : { key: "action:emergency", group: "Actions", label: "Emergency stop", hint: "asks first", words: "cancel halt kill abort suite", run: shell.emergency },
      { key: "action:bootstrap", group: "Actions", label: "Start every ready specialist", hint: "asks first", words: "bootstrap fleet launch", run: () => setConfirming(true) },
      { key: "action:repoll", group: "Actions", label: "Refresh now", words: "repoll read again", run: () => { shell.refresh(); tell("neutral", "Refreshing"); } },
      { key: "action:copy-registry", group: "Actions", label: "Copy the state of every specialist", hint: "JSON", words: "registry clipboard", run: () => void snapshot().then(() => tell("good", "Copied"), () => tell("bad", "The browser did not allow copying")) },
      { key: "action:theme", group: "Actions", label: "Amber or cyan", hint: "T", words: "theme color display", run: () => flip("accent") },
      { key: "action:scanline", group: "Actions", label: "Scanline on or off", hint: "S", words: "display", run: () => flip("scanline") },
      { key: "action:sound", group: "Actions", label: "Alarm on or off", hint: "M", words: "sound mute", run: () => flip("alarm") },
      { key: "action:tour", group: "Actions", label: "Take the tour", words: "help guide", run: startTour },
      { key: "action:cheatsheet", group: "Actions", label: "Keyboard shortcuts", hint: "?", words: "help keys", run: shell.keys },
      { key: "filter:warn", group: "Filters", label: "Only degraded specialists", run: () => go("/control/?filter=warn#registry") },
      { key: "filter:crit", group: "Filters", label: "Only specialists that are down", run: () => go("/control/?filter=crit#registry") },
      { key: "filter:all", group: "Filters", label: "Every specialist, without a filter", words: "clear", run: () => go("/control/#registry") },
    ];
  }, [products, shell]);

  const recent = query.trim() ? [] : known.flatMap((key) => commands.filter((command) => command.key === key)).map((command): Command => ({ ...command, group: "Recent" }));
  const search = useRecords(query.trim());
  const found = [...recent, ...findCommands(commands, query), ...(search.records ? recordCommands(search.records) : [])];
  const chosen = Math.min(at, found.length - 1);

  function choose(command: Command) {
    if (!command.key.startsWith(RECORD)) used(command.key);
    if (command.key !== "action:bootstrap") onClose();
    command.run();
  }
  function onKeyDown(event: React.KeyboardEvent) {
    const step = { ArrowDown: 1, ArrowUp: -1 }[event.key];
    if (step && found.length) {
      event.preventDefault();
      const next = (chosen + step + found.length) % found.length;
      setAt(next);
      list.current?.querySelector(`#command-${next}`)?.scrollIntoView({ block: "nearest" });
    } else if (event.key === "Enter" && found[chosen]) {
      event.preventDefault();
      choose(found[chosen]);
    }
  }

  if (confirming) {
    return (
      <Dialog onClose={onClose} title="Start every ready specialist?">
        <p>The launcher starts each specialist that is fully configured. Setup lists what is missing for the others.</p>
        <div className="comb-actions"><button className="comb-button" data-main onClick={() => { onClose(); void startFleet(shell.refresh); }} type="button">Start them</button><button className="comb-button" onClick={onClose} type="button">Not now</button></div>
      </Dialog>
    );
  }
  return (
    <Dialog onClose={onClose} title="Find anything">
      <label className="comb-search palette-search"><Search aria-hidden="true" size={16} /><input aria-activedescendant={found.length ? `command-${chosen}` : undefined} aria-autocomplete="list" aria-controls="commands" aria-expanded="true" aria-label="Find a page, an action or a record" data-autofocus onChange={(event) => { setQuery(event.target.value); setAt(0); }} onKeyDown={onKeyDown} placeholder="A page, a repository, a run, a pull request…" role="combobox" value={query} /></label>
      <div aria-label="Commands" className="palette" id="commands" ref={list} role="listbox">
        {found.map((command, index) => (
          <div key={`${command.group}-${command.key}`} role="presentation">
            {found[index - 1]?.group === command.group ? null : <h3 role="presentation">{command.group}</h3>}
            <div aria-selected={index === chosen} id={`command-${index}`} onClick={() => choose(command)} onPointerMove={() => setAt(index)} role="option"><span>{command.label}</span>{command.hint ? <small>{command.hint}</small> : null}</div>
          </div>
        ))}
        {found.length || (search.asked && !search.records && !search.problem) ? null : <p className="comb-fine">No matches.</p>}
      </div>
      {search.problem ? <p className="comb-notice" data-tone="bad" role="alert">Records could not be searched. {search.problem}</p> : search.records ? <Limits records={search.records} /> : search.asked ? <p className="comb-fine" role="status">Searching records…</p> : null}
      <div className="palette-foot"><small>Arrow keys to move, Enter to choose</small>{known.length ? <button className="comb-button" data-small onClick={() => { clearHabits(); setKnown([]); setAt(0); }} type="button">Forget recent ones</button> : null}</div>
    </Dialog>
  );
}
