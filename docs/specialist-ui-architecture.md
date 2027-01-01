# Specialist UI Architecture

**Status: built.**

PatchHive's eleven specialist products use one canonical frontend location and
one shared visual system:

- product applications live in `products/<product>/frontend/`;
- shared specialist components live in `packages/ui/` and are published as
  `@patchhivehq/ui`;
- authentication and browser API helpers live in `packages/product-shell/`;
- product APIs are served in-process by `services/patchhive-backend` under
  `/api/products/<product>`.

There is no active specialist UI migration track. Directories named
`frontend-v2`, `frontend-v3`, or `frontend-legacy` are not valid specialist
product targets. HiveCore is a separate control-plane application and is not
covered by this document.

## Product boundary

Every specialist remains an independent frontend, container image, product
workflow, and API namespace. Share stable shell and interaction primitives;
keep product copy, evidence, forms, controls, actions, and safety decisions in
the product.

Shared parts are not a shared dashboard. Every page needs at least one view that only
this product could have, made from how it works: RepoReaper has its five roles and the
journey of an issue through them. Eight pages that differ only in their accent are wrong.

- `ProductPage` is the Honeycomb page: a hero with the wave, sections in the sidebar,
  history, checks and scan settings. Every product below uses it except RepoReaper. A
  product gives it a config with its text, form and lists, and its own `Workspace`. A product
  that works on one repository at a time gets a repository selector in the top bar. It narrows
  the lists and opens that repository's newest run. In Tendwright the choice follows from page
  to page.
- RepoReaper has a different workflow, so it puts its own page together from the same parts:
  `AppFrame`, `Hero`, `Panel`, `Row`, `ListControls`, `SchedulePanel` and `StartupPanel`.

- HiveCore is the control plane, so it also puts its own pages together from these parts. A
  page outside `AppFrame`, such as its sign-in, gets the colors of states from the class
  `comb-tones`.
- In a `Dialog`, mark the field to start in with `data-autofocus`. React's own `autoFocus` runs
  before the window is open and does nothing there.

What only this product could show, and where it lives:

| Product | Its own view | In `frontend/src/` |
|---|---|---|
| HiveCore | The honeycomb of specialists, and who needs whom | `home/`, `control/` |
| MergeKeeper | The queue and why each pull request waits | `workspace.jsx` |
| RepoReaper | Five roles and the journey of an issue | `squad.jsx`, `pipeline.jsx` |
| SignalHive | A radar, with the most urgent repository nearest the middle | `workspace.jsx` |
| ReviewBee | A desk of review threads, grouped by file, that fill up as they settle | `workspace.jsx` |
| TrustGate | The gate, the map of changed files and the marked diff | `gate.jsx` |
| RepoMemory | One lesson with its roots, and FailGuard's loop | `graph.jsx`, `failguard/` |
| FlakeSting | A heatmap of tests by scan, and the two answers of the same code | `workspace.jsx` |
| DepTriage | A plan of version steps, and upgrades that collide | `workspace.jsx` |
| VulnTriage | A map of how close each problem is to the outside world, and one fix for several alerts | `wall.jsx`, `workspace.jsx` |
| RefactorScout | The files of a repository as territories | `workspace.jsx` |
| ReleaseSentry | A launch board with Go, Wait or No go, and the road to it | `workspace.jsx` |

A config can change these parts of `ProductPage`:

- `headline(app)` returns `{ title, lead }` and answers the product's question in the hero.
  Without a run it returns nothing, and the hero shows the product's name.
- `extraTabs` adds sections, each `{ id, label, icon, Section }`. `sectionOrder` lists ids in
  the order of the sidebar.
- `FindingsPanel` takes `renderItem`, so that a product can draw a finding its own way.

Products with a genuinely different workflow may compose the same `ProductShell`,
controls, history, list, timeline, and diagnostics primitives directly.

## Showing that a product is working

A specialist calls `patchhive_product_core::activity::begin` where its main job starts, and
keeps the value it gets until the job ends. While it does, its cell on Tendwright's front page
moves, and the job is counted and listed as running. Only real work may do this. With reduced
motion the cell stays lit and still.

## A product that writes

A run that writes and a run that only looks must never look alike. RepoReaper's mission uses the
product's accent, and a dialog says what may be written before it starts. Its Dry Stalk has a
neutral color and dashed borders. A run that writes has a stop button for as long as it goes on,
and the page says what a stop cannot take back.

## Sidebar

`AppFrame` puts the sidebar beside a page. In Tendwright it lists HiveCore and every
product that is switched on. In a product that runs alone it lists only that product's own
sections, and no page names another product before someone opens the optional connections.

- On a wide screen it is expanded, compact or hidden, and the browser remembers which.
  Ctrl+B or ⌘B hides it and brings it back, except while someone is typing.
- Under 1100 pixels it is a drawer. Escape, a tap beside it or a choice closes it.
- Focus moves into the menu when it opens and to the menu button when it closes.
- Pinned products come first, in an order that dragging or the arrow keys change.
- Tendwright reopens the last product used, but only on a new visit to its own address.
- The status beside a product comes from `GET /api/products/hive-core/home`. If that fails,
  every status is unknown. An old one is never shown as current.

## Required behavior

- Persist the suite theme as `patchhive.theme` and apply it before React mounts. Every
  `index.html` holds the same inline script, `PATCHHIVE_THEME_BOOTSTRAP`. A stored choice
  wins. Without one, a browser that used PatchHive before keeps following the system, and
  a new one starts dark. `patchhive.theme.default` remembers which of the two it is.
- Load nothing from another site. Fonts ship in `packages/ui/src/fonts/`, and the content
  policy allows only the page's own origin.
- Use the product's accent for icons, lines and large text, never for small text. A filled
  button uses the `accent-button` class, which stays readable in both themes.
- Show aggregate KPIs once. Use reclaimed dashboard space for prioritized,
  clickable evidence rather than duplicate totals.
- Read-only products describe an assessment and explain what drives review
  priority; they do not imply a merge or execution decision.
- Retain every first-class finding inside the configured input scope. APIs may
  paginate retained evidence, while the UI progressively reveals it and filters
  the complete collection.
- Keep the calculations behind a view in a file without JSX and test them with `node --test`.
  A figure that is worked out on the page says so, and says from how many runs.
- Link to what other products saved about the same pull request or repository with
  `RelatedWork`. Each link opens that exact run or candidate. It draws nothing when the
  product runs alone. A new product adds its list of runs to `NEIGHBORS` in
  `packages/ui/src/related-work.js`.
- Set text that people read at 14 px or more, and labels and captions at 13 px or more. Only
  a capital-letter kicker, a badge, or a word inside a dense picture may be 12 px. Nothing is
  smaller, on a phone too.
- Show where a score comes from: its parts, the most each part can give, and what decides
  between equal scores. Say so when a number is a set weight and nobody measured it.
- Use status colors only for a state, and always with a word or a sign.
- Put wide content in its own scrolling box. Give that box `position: relative`, or hidden text
  for screen readers inside it makes the whole page scroll sideways.
- Use saved dashboard views and the shared filter/sort controls
  for repeatable investigation.
- Put presets, schedules, target selection, repository controls, and suite
  service integration in a **Controls** section when supported. A section can have a name of
  its own, such as TrustGate's **Policy**.
- Label target selection **Target repo** and **Autonomous discovery** and store
  them as `direct` and `discovery`; never infer discovery from an empty target.
- Mark a startup check about another product that is not connected with the code
  `optional_connection`, so that a product running alone can fold it away.
- Say "Unknown" for a figure that could not be read, never zero.
- Keep startup checks and operational summaries in independent responsive
  columns. Do not stretch compact cards to match the tallest column.
- Render GitHub as verified only after authenticated identity verification.
- Use established technical terms where they are clearer: "Awaiting approval", "Run now",
  "Dependencies", "Abandoned". Keep the product's personality in its pictures and headlines.
- Say what an action does, what it cannot undo and what it does not stop.
- Show times in the browser's own zone. `PageFooter` names that zone.
- A touch target is at least 44 px high on a touch screen. `page.css` does this for the
  shared controls.
- Keep the footer identity `<Product> by PatchHive`, the product subtitle, and
  `Autonomous maintenance suite`.

## Design source and verification

`packages/ui/` is the canonical implementation and design reference for tokens,
typography, spacing, radii, surfaces, backgrounds, motion, and responsive behavior.
It follows the Honeycomb design: flat pages, solid panels with thin borders, Inter for all
text and JetBrains Mono for code. The twelve product accents, light and dark, are in
`packages/ui/src/styles.css`. A page sets `data-product` on `<html>`, and a cell or menu
entry for another product sets it on itself. Product screenshots are verification evidence, not a
replacement implementation source.

For a changed specialist frontend, run its production build and the shared
frontend dependency smoke test. Exercise loading, empty, authenticated,
degraded, permission-failed, narrow viewport, history, details, checks, sources,
and controls states that the product supports.
