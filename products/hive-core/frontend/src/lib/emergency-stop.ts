// The emergency stop, as HiveCore reports it. What was not confirmed is unknown, never stopped.
import { request } from "./control-plane";

export type OperationState = "stopping" | "cancelled" | "ended" | "cannot_cancel";

export interface StoppedOperation {
  run_id: string | null;
  kind: string;
  repository: string | null;
  started_at: string | null;
  state: OperationState;
}

export interface ProductStop {
  product: string;
  /** It has the newest order, and obeys it. */
  confirmed: boolean;
  problem: string;
  answered_at: string | null;
  /** Null when it did not say, which is not nothing. */
  operations: StoppedOperation[] | null;
}

export interface StopPublication {
  product: string;
  repository: string;
  run_id: string;
  /** It had begun before the stop. */
  started: boolean;
  outcome: "not_published" | "published" | "unconfirmed" | "unknown";
  pr_url: string | null;
}

export interface EmergencyStop {
  on: boolean;
  /** The newest stop, also once it is over. Null if there never was one. */
  stop: { id: string; reason: string; engaged_at: string; ended_at: string | null } | null;
  /** Every product that can write to GitHub. */
  products: ProductStop[];
  /** Jobs of products that only read, which the stop leaves alone. */
  reading: StoppedOperation[];
  reading_is_known: boolean;
  publications: StopPublication[];
}

export const fetchEmergencyStop = (signal?: AbortSignal) => request<EmergencyStop>("/governance/emergency-stop", { signal });
export const engageEmergencyStop = (reason: string) => request<EmergencyStop>("/governance/emergency-stop", { method: "POST", body: JSON.stringify({ reason }) });
/** Needs the id of the stop that the page shows, so that an old page cannot end a newer one. */
export const endEmergencyStop = (id: string) => request<EmergencyStop>("/governance/emergency-stop/end", { method: "POST", body: JSON.stringify({ id }) });

type Word = [tone: "good" | "warn" | "bad" | "neutral", label: string];

/** The state of one operation. A state that this page does not know is unknown. */
export function operationWord(state: string): Word {
  const known: Record<string, Word> = {
    stopping: ["warn", "cancelling"], cancelled: ["good", "cancelled"],
    ended: ["neutral", "already ended"], cannot_cancel: ["warn", "cannot be cancelled"],
  };
  return known[state] ?? ["bad", "unknown"];
}

export function publicationWord({ outcome }: Pick<StopPublication, "outcome">): Word {
  const known: Record<string, Word> = { not_published: ["good", "not published"], published: ["warn", "published"], unconfirmed: ["bad", "not confirmed"] };
  return known[outcome] ?? ["bad", "unknown"];
}

const some = (value: number, one: string, many = `${one}s`) => `${value} ${value === 1 ? one : many}`;

/** What is still open about a stop, worst first. Empty when every product confirmed and nothing is left. */
export function openPoints({ products, publications }: EmergencyStop): string[] {
  const silent = products.filter((product) => !product.confirmed).length;
  const states = products.flatMap((product) => product.operations ?? []).map((operation) => operation.state);
  const stopping = states.filter((state) => state === "stopping").length;
  const kept = states.filter((state) => state === "cannot_cancel").length;
  const unsure = publications.filter((publication) => !["not_published", "published"].includes(publication.outcome)).length;
  const sent = publications.filter((publication) => publication.outcome === "published").length;
  return [
    silent && `${some(silent, "product has", "products have")} not confirmed, so ${silent === 1 ? "its" : "their"} state is unknown`,
    unsure && `${some(unsure, "publication")} may have reached GitHub`,
    sent && `${some(sent, "pull request was", "pull requests were")} published anyway`,
    stopping && `${some(stopping, "operation is", "operations are")} being cancelled`,
    kept && `${some(kept, "operation")} cannot be cancelled`,
  ].filter((point): point is string => Boolean(point));
}
