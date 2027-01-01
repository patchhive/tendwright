import {
  Activity, ClipboardCheck, Command, FileClock, Flame, ListTodo, MessagesSquare, Play, Plug, Radar, Radio, Settings,
} from "lucide-react";
import { IN_TENDWRIGHT } from "@patchhivehq/ui/tendwright";

/** HiveCore's sections, as the sidebar and the command palette list them. The deck is
 * Tendwright's front page, so HiveCore on its own has none. */
export const SECTIONS = [
  { id: "deck", label: "Command deck", icon: Command, href: "/#home", key: "d" },
  { id: "approvals", label: "Approvals", icon: ClipboardCheck, key: "p" },
  { id: "runs", label: "Runs", icon: Activity, key: "u" },
  { id: "suite-runs", label: "Suite runs", icon: Play, key: "s" },
  { id: "mandates", label: "Mandates", icon: Radar, key: "a" },
  { id: "ledger", label: "Work ledger", icon: ListTodo, key: "l" },
  { id: "engagements", label: "Engagements", icon: MessagesSquare, key: "e" },
  { id: "incidents", label: "Incidents", icon: Flame, key: "i" },
  { id: "registry", label: "Fleet", icon: Radio, key: "r" },
  { id: "controls", label: "Controls", icon: Settings, key: "c" },
  { id: "setup", label: "Setup", icon: Plug, key: "b" },
  { id: "audit", label: "Change log", icon: FileClock, key: "h" },
].filter((section) => IN_TENDWRIGHT || section.id !== "deck").map((section) => ({ href: `/control/#${section.id}`, ...section }));

/** Parts of a section that have an address of their own. */
export const PARTS = [
  { id: "tokens", label: "Service tokens", key: "t" },
  { id: "drift", label: "Contract drift", key: "x" },
  { id: "capabilities", label: "Capabilities", key: "q" },
  { id: "wiring", label: "Dependency map", key: "w" },
  { id: "heatmap", label: "Activity by hour", key: "v" },
  { id: "runbook-history", label: "Runbook history", key: "k" },
].map((part) => ({ href: `/control/#${part.id}`, ...part }));
