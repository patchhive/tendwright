// What was recorded, and what this browser tab remembers of its own.
import { useState } from "react";
import { EmptyNote, MoreList, Panel, PanelHead, PanelTabs, State } from "@patchhivehq/ui";

import { fetchRecentActions, type ProductActionEvent } from "@/lib/control-plane";
import { fetchSuiteEvents, groupEvents, type SuiteEventGroup } from "@/lib/suite-events";
import { forgetActs, useSessionLog, type Act } from "@/shell/session-log";
import { Evidence, Head, ReadNote, age, nameOf, useRead, when, words } from "./parts";

const TONES = { info: "neutral", warn: "warn", crit: "bad" } as const;
const KINDS: Record<Act["kind"], [string, string]> = { info: ["neutral", "looked"], action: ["run", "did"], destructive: ["warn", "stopped"], ai: ["good", "AI"] };
const sent = (status: string) => (/fail|error|denied|blocked/.test(status) ? "bad" : /pending|approval/.test(status) ? "warn" : /run|queued/.test(status) ? "run" : "good");

export function Audit() {
  const events = useRead(fetchSuiteEvents, 15_000);
  const actions = useRead(fetchRecentActions, 15_000);
  const acts = useSessionLog();
  const [tab, setTab] = useState("suite");
  const groups = groupEvents(events.data ?? []);
  const newest = groups[0]?.event;
  return (
    <>
      <Head label="Change log" title={!events.data ? "Change log" : newest ? `The last change was ${age(newest.createdAt)}` : "Nothing has been recorded yet"}>What HiveCore wrote down about the suite, every action it sent, and what you did in this tab.</Head>
      <Panel>
        <div className="lists-head"><PanelTabs active={tab} label="Change log" onChange={setTab} tabs={[{ id: "suite", label: "The suite", count: events.data?.length }, { id: "sent", label: "Actions sent", count: actions.data?.length }, { id: "tab", label: "This tab", count: acts.length }]} /></div>
        {tab === "suite" ? <><ReadNote of="The suite's events" read={events} />{events.data ? <MoreList empty="No event has been recorded yet." first={20} items={groups} more={20} noun="events" renderItem={(group: SuiteEventGroup) => <div className="event" key={group.event.id}><State tone={TONES[group.event.tone]}>{words(group.event.kind)}</State><p>{group.event.message}{group.count > 1 ? <span className="comb-pill" title={`The first was ${when(group.since)}`}>{group.count} times</span> : null}</p><time dateTime={group.event.createdAt}>{when(group.event.createdAt)}</time></div>} /> : null}</> : null}
        {tab === "sent" ? <><ReadNote of="Sent actions" read={actions} />{actions.data ? <MoreList empty="HiveCore has not sent an action yet." first={20} items={actions.data} more={20} noun="actions" renderItem={(action: ProductActionEvent) => <div className="event" data-product={action.product_slug} key={action.id}><State tone={sent(action.status)}>{words(action.status)}</State><div><p><b>{nameOf(action.product_slug)}: {action.action_label || action.action_id}</b></p><p className="comb-fine">{action.method} {action.path}, {action.remote_status === null ? "no answer" : `HTTP ${action.remote_status}`}{action.error ? `. ${action.error}` : ""}</p><Evidence label="What was sent and what came back" value={{ target: action.target_url, request: action.request_json, response: action.response_json }} /></div><time dateTime={action.created_at}>{when(action.created_at)}</time></div>} /> : null}</> : null}
        {tab === "tab" ? <>
          <PanelHead note="Only this browser tab keeps this list. It goes when you close the tab." title="What you did here"><button className="comb-button" data-small disabled={!acts.length} onClick={forgetActs} type="button">Clear it</button></PanelHead>
          {acts.length ? <div>{acts.map((act) => <div className="event" key={act.id}><State tone={KINDS[act.kind][0]}>{KINDS[act.kind][1]}</State><div><p><b>{act.title}</b></p>{act.detail ? <p className="diff">{act.detail}</p> : null}{act.diff ? <p className="diff"><del>{act.diff.before}</del> <ins>{act.diff.after}</ins></p> : null}</div><time>{when(new Date(act.at).toISOString())}</time></div>)}</div> : <EmptyNote>Nothing yet in this tab.</EmptyNote>}
        </> : null}
      </Panel>
    </>
  );
}
