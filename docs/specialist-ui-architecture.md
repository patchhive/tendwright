# Specialist UI Architecture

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

Two shared pages exist while the products are rebuilt one by one:

- `ProductPage` is the Honeycomb page: a hero with the wave, figures, sections in the
  sidebar, history, checks and scan settings. MergeKeeper uses it. A product gives it a
  config with its text, form and tiles, and its own `Workspace`. A product that works on one
  repository at a time gets a repository selector in the top bar. It narrows the lists and
  opens that repository's newest run. In Tendwright the choice follows from page to page.
- RepoReaper has a different workflow, so it puts its own page together from the same parts:
  `AppFrame`, `Hero`, `Panel`, `Row`, `ListControls`, `SchedulePanel` and `StartupPanel`.
- `IntegratedProductApp` is the earlier page. The other products keep it until they are
  rebuilt. Both take their data from the same `useProductApp` hook.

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
- Use saved dashboard views, shared filter/sort controls, and activity timelines
  for repeatable investigation.
- Put presets, schedules, target selection, repository controls, and suite
  service integration in a **Controls** tab when supported.
- Label target selection **Target repo** and **Autonomous discovery** and store
  them as `direct` and `discovery`; never infer discovery from an empty target.
- Mark a startup check about another product that is not connected with the code
  `optional_connection`, so that a product running alone can fold it away.
- Say "Unknown" for a figure that could not be read, never zero.
- Keep startup checks and operational summaries in independent responsive
  columns. Do not stretch compact cards to match the tallest column.
- Render GitHub as verified only after authenticated identity verification.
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
