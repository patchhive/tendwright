import type { SuiteRunStepInput } from "./suite-runs";

/** A step while it is put together. `raw` is the input as typed, which may not be valid yet. */
export interface DraftStep extends Omit<SuiteRunStepInput, "payload"> {
  key: number;
  raw: string;
}

export function inputProblem(raw: string): string {
  if (!raw.trim()) return "";
  try {
    const value: unknown = JSON.parse(raw);
    return typeof value === "object" && value !== null && !Array.isArray(value) ? "" : "It has to be a JSON object, in braces.";
  } catch {
    return "This is not valid JSON yet.";
  }
}

/** A step that took its targets from the removed one loses them. Later numbers move up. */
export function withoutStep(steps: DraftStep[], index: number): DraftStep[] {
  return steps.filter((_, at) => at !== index).map((step) => {
    if (!step.targets || step.targets.from_step - 1 < index) return step;
    return { ...step, targets: step.targets.from_step - 1 === index ? undefined : { ...step.targets, from_step: step.targets.from_step - 1 } };
  });
}

export function toSend(steps: DraftStep[]): SuiteRunStepInput[] {
  return steps.map(({ key: _key, raw, ...step }) => ({ ...step, payload: raw.trim() ? JSON.parse(raw) : undefined }));
}
