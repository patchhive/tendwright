/** One setting of a run, from a product's list of fields. */
export function RunField({ field, form, inputRef, setForm }) {
  const set = (value) => setForm((current) => ({ ...current, [field.key]: value }));
  const help = field.help ? <small>{field.help}</small> : null;
  if (field.type === "checkbox") {
    return (
      <label className="comb-check">
        <input checked={!field.disabled && Boolean(form[field.key])} disabled={field.disabled} onChange={(event) => set(event.target.checked)} type="checkbox" />
        <span>{field.label}{help}</span>
      </label>
    );
  }
  const common = {
    className: "comb-input",
    onChange: (event) => set(event.target.value),
    ref: field.primary ? inputRef : undefined,
    value: form[field.key] ?? "",
  };
  return (
    <label className={field.type === "textarea" ? "comb-field comb-field-wide" : "comb-field"}>
      <span>{field.label}</span>
      {field.type === "select"
        ? <select {...common}>{(field.options || []).map((option) => <option key={option.value} value={option.value}>{option.label}</option>)}</select>
        : field.type === "textarea"
          ? <textarea {...common} placeholder={field.placeholder || ""} rows={field.rows || 10} />
          : <input {...common} max={field.max} min={field.min} autoComplete={field.type === "password" ? "new-password" : undefined} disabled={field.disabled} placeholder={field.placeholder || ""} step={field.step} type={field.type || "text"} />}
      {help}
    </label>
  );
}
