import { useState } from "react";
import { Search } from "lucide-react";
import { repositoryList } from "./repository-choice.js";

const OTHER = "other";

export function SearchField({ label, onChange, value }) {
  return <label className="comb-search"><Search aria-hidden="true" size={16} /><input aria-label={label} onChange={(event) => onChange(event.target.value)} placeholder={label} type="search" value={value} /></label>;
}

/** Which repository the page is about. `onOther` is for one that is not on the list yet. */
export function RepositoryPicker({ chosen, names, onChoose, onOther }) {
  return (
    <select aria-label="Repository" className="comb-repository" onChange={(event) => (event.target.value === OTHER ? onOther() : onChoose(event.target.value))} value={chosen}>
      <option value="">All repositories</option>
      {repositoryList(names, chosen).map((name) => <option key={name} value={name}>{name}</option>)}
      {onOther ? <option value={OTHER}>Another repository…</option> : null}
    </select>
  );
}

function Choice({ label, onChange, options, value }) {
  return (
    <label className="comb-choice"><span>{label}</span>
      <select onChange={(event) => onChange(event.target.value)} value={value}>
        {options.map((option) => <option key={option.value} value={option.value}>{option.label}</option>)}
      </select>
    </label>
  );
}

/** Search, filters, order and saved views for one list. `views` is a useSavedDashboardViews. */
export function ListControls({ filters, onQuery, onReset, query, searchLabel, sortOptions, views }) {
  const [chosen, setChosen] = useState("");
  const [name, setName] = useState("");

  function save(event) {
    event.preventDefault();
    if (!views.saveView(name)) return;
    setChosen(name.trim());
    setName("");
  }

  return (
    <div className="comb-controls">
      <SearchField label={searchLabel} onChange={onQuery} value={query} />
      {filters.map((filter) => <Choice key={filter.key} label={filter.label} onChange={(value) => views.updateView(filter.key, value)} options={filter.options} value={filter.value} />)}
      <Choice label="Order" onChange={(value) => views.updateView("sort", value)} options={sortOptions} value={views.view.sort} />
      <button className="comb-button" data-small onClick={() => { setChosen(""); onReset(); }} type="button">Reset</button>
      <details className="comb-views">
        <summary className="comb-button" data-small>Saved views{views.savedViews.length ? ` (${views.savedViews.length})` : ""}</summary>
        <div>
          {views.savedViews.length ? <Choice label="Open" onChange={(value) => { setChosen(value); if (value) views.applyView(value); }} options={[{ value: "", label: "Choose a view" }, ...views.savedViews.map((view) => ({ value: view.name, label: view.name }))]} value={chosen} /> : <p className="comb-fine">Save the filters and order you use often.</p>}
          {chosen ? <button className="comb-button" data-small onClick={() => { views.deleteView(chosen); setChosen(""); }} type="button">Delete “{chosen}”</button> : null}
          <form onSubmit={save}>
            <input aria-label="Name for this view" className="comb-input" onChange={(event) => setName(event.target.value)} placeholder="Name for this view" value={name} />
            <button className="comb-button" data-small disabled={!name.trim()} type="submit">Save</button>
          </form>
        </div>
      </details>
    </div>
  );
}
