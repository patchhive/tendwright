import { useState } from "react";
import { V3_TEXT } from "@patchhivehq/ui";
import { Action, Field } from "./failguard-fields.jsx";

export const EMPTY_GUARD = { guard_path: "", guard_text: "", guard_check: "" };

/** The guard as the server takes it. Null when no test was filled in. */
export function guardFrom(form) {
  const [path, text, check] = [form.guard_path, form.guard_text, form.guard_check];
  return path.trim() || text.trim() ? { path: path.trim(), text, check: check.trim() } : null;
}

export function GuardFields({ form, onChange }) {
  return <fieldset className="grid gap-4 sm:col-span-2 sm:grid-cols-2">
    <legend className={`text-[12px] leading-relaxed ${V3_TEXT.body}`}>Test that guards this lesson · optional. TrustGate lets a change through while this test stays as it is, and MergeKeeper holds it until the check below passes. Without a test, it warns about or blocks every change to the affected files.</legend>
    <Field label="Test file" onChange={(value) => onChange("guard_path", value)} placeholder="backend/tests/webhook.rs" value={form.guard_path} />
    <Field label="GitHub check that runs it" onChange={(value) => onChange("guard_check", value)} placeholder="Name as GitHub shows it" value={form.guard_check} />
    <Field full label="The whole test, copied from the file" onChange={(value) => onChange("guard_text", value)} placeholder="Include the lines right above it, such as #[test]" rows={6} value={form.guard_text} />
  </fieldset>;
}

/** Shows the test of a saved lesson, and lets an operator add, change or remove it. */
export function GuardEditor({ busy, guard, onSave }) {
  const [form, setForm] = useState(null);
  const edit = () => setForm({ guard_path: guard?.path || "", guard_text: guard?.text || "", guard_check: guard?.check || "" });
  const save = async (next) => { if (await onSave(next)) setForm(null); };

  if (form) return <div className="mt-4"><GuardFields form={form} onChange={(key, value) => setForm((current) => ({ ...current, [key]: value }))} /><div className="mt-3 flex flex-wrap gap-2"><Action disabled={busy || !guardFrom(form)} onClick={() => save(guardFrom(form))} primary>Save test</Action>{guard ? <Action danger disabled={busy} onClick={() => save(null)}>Remove test</Action> : null}<Action onClick={() => setForm(null)}>Cancel</Action></div></div>;
  return <div className="mt-4 flex flex-col gap-3 sm:flex-row sm:items-center sm:justify-between"><p className={`min-w-0 break-words text-[11px] leading-relaxed ${V3_TEXT.body}`}>{guard ? <>Guarded by a test in <span className="font-mono">{guard.path}</span>{guard.check ? `, run by ${guard.check}` : ""}.</> : "No test guards this lesson, so it applies to every change of its files."}</p><div className="shrink-0"><Action disabled={busy} onClick={edit}>{guard ? "Change test" : "Add its test"}</Action></div></div>;
}
