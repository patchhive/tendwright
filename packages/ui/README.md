# @patchhivehq/ui

`@patchhivehq/ui` is the canonical shared React interface for PatchHive.

It contains the specialist product shell, theme, diagnostics, controls,
history, scheduling, and workspace primitives used by all eleven specialist
products. A small set of earlier primitives remains exported for the published
`@patchhivehq/product-shell` and `@patchhivehq/ai-models` APIs; those exports are
compatibility support, not a second visual system.

Import the package and its shared stylesheet:

```jsx
import { ProductHeader, ProductShell, Surface } from "@patchhivehq/ui";
import "@patchhivehq/ui/styles.css";
```

## Parts of the Honeycomb design

| Part | What it is |
|---|---|
| `ProductPage` | A whole product page, from a config and a `Workspace` component |
| `AppFrame`, `Sidebar` | The sidebar in its four forms, with the page beside it |
| `Hero`, `Wave` | The box at the top, with the wave in the product's accent |
| `StatTiles`, `Panel`, `PanelHead`, `PanelTabs`, `Row`, `State`, `Dialog` | The pieces of a page |
| `Facts`, `CopyButton` | A list of figures with their names, and a button that copies text |
| `RelatedWork` | Links to what other products saved about the same pull request or repository. Takes `about` (`{ repo, number }` or a list) and `product`, the page's own slug. Draws nothing outside Tendwright |
| `SchedulePanel` | Schedules for one kind of run: list, add, change, pause, run now and delete |
| `StartupPanel` | The startup checks, with unused optional connections folded away |
| `PresetPanel`, `RepositoryListPanel`, `ServiceTokenPanel` | Saved forms, allow and deny lists, and the token for HiveCore |
| `GitHubPanel`, `TokenHelp`, `SavedDataPanel`, `NotesPanel`, `WarningsPanel`, `ReportPanel` | The side panels that most products have |
| `FindingsPanel`, `MoreList`, `OutsideLink` | A filtered list of findings, a list that grows on request, and a checked link |
| `useSavedRuns` | Reads several whole saved runs, for a view that compares them |
| `RepositoryPicker` | The repository selector for the top bar |
| `ListControls`, `SearchField`, `RunField` | Search, filters and form fields |
| `ProductIcon` | A product's own drawing |

`node --test` in this folder checks the accents, the theme script, the sign-in addresses,
the repository choice and what the sidebar remembers.

The package is published from the monorepo to the public npm registry so
standalone PatchHive product repositories can install it without private
registry authentication.
