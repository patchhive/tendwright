// The five roles that an issue goes through, and what each of them does now.
import { useState } from "react";
import { Braces, ListFilter, ScanSearch, ShieldCheck, Wrench } from "lucide-react";
import { Dialog, EmptyNote, Row, State } from "@patchhivehq/ui";
import { tasksOf, workOf } from "./stream.js";
import { ROLES } from "./words.js";

const ICONS = { scout: ScanSearch, judge: ListFilter, reaper: Braces, smith: Wrench, gatekeeper: ShieldCheck };

/** Agents are null when the squad could not be read, which is not an empty squad. */
export function Pipeline({ agents, dry, run }) {
  const [open, setOpen] = useState(null);
  const roles = ROLES.map((role) => ({ ...role, ...workOf(run, agents || [], role.id), off: dry && role.id !== "scout" }));
  const chosen = roles.find((role) => role.id === open);
  return (
    <>
      <ol aria-label="The roles of a run" className="reaper-pipeline">
        {roles.map((role) => {
          const Icon = ICONS[role.id];
          const state = role.off ? "Not used in a dry run" : role.numbers.length ? `Working on ${role.numbers.slice(0, 3).join(", ")}${role.numbers.length > 3 ? ` and ${role.numbers.length - 3} more` : ""}` : role.working.length ? "Working" : role.team.length || !agents ? role.job : "Nobody in this role";
          return (
            <li data-off={role.off || undefined} data-working={role.working.length > 0 || undefined} key={role.id}>
              <button onClick={() => setOpen(role.id)} type="button"><span className="comb-row-mark"><Icon aria-hidden="true" size={20} /></span><span><b>{role.name}</b><small>{state}</small></span></button>
            </li>
          );
        })}
      </ol>
      {chosen ? (
        <Dialog onClose={() => setOpen(null)} title={chosen.name}>
          <p>{chosen.about}</p>
          {chosen.off ? <p className="comb-fine">A dry run stops after the Scout, so this role has nothing to do in it.</p> : null}
          <div>
            {chosen.team.map((agent) => {
              const tasks = tasksOf(run, agent);
              const working = tasks.length > 0;
              return <Row detail={<>{agent.provider} / {agent.model}{tasks.map(({ issue, task }) => <span className="reaper-task" key={issue?.id ?? ""}>{[issue ? `${issue.repo} #${issue.number}` : "", task].filter(Boolean).join(": ")}</span>)}</>} end={<State tone={working ? "run" : "neutral"}>{working ? "Working" : "Idle"}</State>} key={agent.id} title={agent.name} />;
            })}
            {chosen.team.length ? null : <EmptyNote>{agents ? "The squad has nobody in this role. Add an agent in Squad." : "The squad could not be read, so its agents are unknown."}</EmptyNote>}
          </div>
        </Dialog>
      ) : null}
    </>
  );
}
