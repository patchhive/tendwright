import { V3_TEXT } from "@patchhivehq/ui";

export function lines(value) {
  return String(value || "").split("\n").map((item) => item.trim()).filter(Boolean);
}

export function Field({ full = false, label, onChange, placeholder, rows, value }) {
  return <label className={full ? "block sm:col-span-2" : "block"}><span className={`text-[9px] uppercase tracking-[0.18em] ${V3_TEXT.mute}`}>{label}</span><div className="surface-inset mt-2 rounded-xl px-3 py-2">{rows ? <textarea className={`w-full resize-y bg-transparent text-[12px] leading-relaxed outline-none ${V3_TEXT.strong}`} onChange={(event) => onChange(event.target.value)} placeholder={placeholder} rows={rows} value={value} /> : <input className={`h-8 w-full bg-transparent text-[12px] outline-none ${V3_TEXT.strong}`} onChange={(event) => onChange(event.target.value)} placeholder={placeholder} value={value} />}</div></label>;
}

export function Action({ children, danger = false, disabled, primary = false, onClick }) {
  return <button className={`inline-flex h-9 items-center gap-2 rounded-full px-4 text-[11px] font-medium disabled:opacity-40 ${primary ? "text-white" : `surface-inset ${danger ? "text-red-700 dark:text-red-300" : V3_TEXT.body}`}`} disabled={disabled} onClick={onClick} style={primary ? { backgroundImage: "linear-gradient(90deg, var(--accent), var(--accent-2))" } : undefined} type="button">{children}</button>;
}
