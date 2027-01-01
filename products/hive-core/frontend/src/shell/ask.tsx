import { useCallback, useRef, useState } from "react";
import { Repeat, Send, Square } from "lucide-react";
import { Dialog } from "@patchhivehq/ui";

import { apiFetch } from "@/lib/http";
import { messageOf } from "./notices";
import { remember } from "./session-log";

const SUGGESTIONS = ["Which specialists are degraded, and why?", "What failed in the last hour?", "Which specialists can I not send work to?", "What should I look at first today?"];

interface Asked {
  question: string;
  answer: string;
  state: "idle" | "waiting" | "answering" | "stopped" | "done" | "failed";
}

const NOTHING: Asked = { question: "", answer: "", state: "idle" };

/** The question and its answer. They stay when the window closes, until the page does. */
export function useAsk() {
  const [asked, setAsked] = useState(NOTHING);
  const running = useRef<AbortController | null>(null);

  const ask = useCallback(async (question: string) => {
    running.current?.abort();
    const call = new AbortController();
    running.current = call;
    const show = (change: Partial<Asked>) => { if (running.current === call) setAsked((now) => ({ ...now, ...change })); };
    setAsked({ question, answer: "", state: "waiting" });
    try {
      const response = await apiFetch("/api/products/hive-core/ask", { method: "POST", body: JSON.stringify({ question }), signal: call.signal });
      if (!response.ok || !response.body) {
        const body = (await response.json().catch(() => null)) as { error?: { message?: string } } | null;
        throw new Error(body?.error?.message ?? `HiveCore answered ${response.status}.`);
      }
      const reader = response.body.pipeThrough(new TextDecoderStream()).getReader();
      let answer = "";
      for (;;) {
        const { done, value } = await reader.read();
        if (done) break;
        answer += value;
        show({ answer, state: "answering" });
      }
      show({ state: "done" });
      remember({ kind: "ai", title: "Asked the Hive", detail: question });
    } catch (cause) {
      if (call.signal.aborted) return;
      show({ answer: messageOf(cause), state: "failed" });
    }
  }, []);

  const stop = useCallback(() => {
    running.current?.abort();
    setAsked((now) => ({ ...now, state: "stopped" }));
    remember({ kind: "ai", title: "Stopped an answer" });
  }, []);

  const clear = useCallback(() => { running.current?.abort(); setAsked(NOTHING); }, []);
  return { ...asked, ask, clear, stop };
}

export function AskDialog({ ask: now, onClose }: { ask: ReturnType<typeof useAsk>; onClose: () => void }) {
  const [text, setText] = useState("");
  const busy = now.state === "waiting" || now.state === "answering";
  return (
    <Dialog onClose={onClose} title="Ask the Hive">
      <p>HiveCore answers from what it has recorded: the specialists, their runs and their incidents. An AI writes the answer, so check anything you act on.</p>
      <form className="ask-form" onSubmit={(event) => { event.preventDefault(); if (text.trim()) void now.ask(text.trim()); }}>
        <input aria-label="Your question" data-autofocus className="comb-input" onChange={(event) => setText(event.target.value)} placeholder="What failed this morning?" value={text} />
        {busy ? <button className="comb-button" onClick={now.stop} type="button"><Square aria-hidden="true" size={14} />Stop</button> : <button className="comb-button" data-main disabled={!text.trim()} type="submit"><Send aria-hidden="true" size={15} />Ask</button>}
      </form>
      {now.state === "idle" ? <div className="comb-inline">{SUGGESTIONS.map((question) => <button className="comb-button" data-small key={question} onClick={() => { setText(question); void now.ask(question); }} type="button">{question}</button>)}</div> : (
        <div aria-busy={busy} aria-live="polite" className="ask-answer" data-tone={now.state === "failed" ? "bad" : undefined}>
          <b>{now.question}</b>
          <p>{now.state === "waiting" ? "Reading what the suite recorded…" : now.answer}</p>
          {now.state === "stopped" ? <p className="comb-fine">You stopped this answer, so it is not complete.</p> : null}
        </div>
      )}
      {busy || now.state === "idle" ? null : <div className="comb-actions"><button className="comb-button" data-small onClick={() => void now.ask(now.question)} type="button"><Repeat aria-hidden="true" size={14} />Ask it again</button><button className="comb-button" data-small onClick={() => { setText(""); now.clear(); }} type="button">Clear</button></div>}
    </Dialog>
  );
}
