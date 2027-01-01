# RepoReaper by PatchHive

> **Autonomous bug-fixing agent.** RepoReaper hunts open GitHub issues, generates patches, validates them, and opens pull requests — entirely by machine.

| Attribute | Value |
|-----------|-------|
| **Product Role** | Outbound autonomous contribution — find, fix, validate, and open PRs |
| **Status** | Active development. Runs inside Tendwright's unified backend or alone |
| **Standalone Repository** | [`patchhive/reporeaper`](https://github.com/patchhive/reporeaper) (mirror of this directory) |
| **Local Port** | `8000` |

---

## Product Role

RepoReaper is Tendwright's outbound contribution product. It is a **multi-agent system** that:

1. **Discovers** open issues across GitHub repos, or hunts inside a supplied target repo (filtered by language, stars, labels, and custom allow/deny/opt-out lists)
2. **Scores** issues for fixability using an AI Scout agent
3. **Fork + clone** each target repo
4. **Selects** relevant code via a Judge agent
5. **Generates** a patch via a Reaper agent
6. **Reviews** the patch via a Smith agent
7. **Runs** tests in a sandboxed Docker environment
8. **Publishes** a PR back to the original repo via a Gatekeeper agent

RepoReaper is the **only current PatchHive product that writes code and opens pull requests**. It should be the last step in the early suite loop, after SignalHive and TrustGate have made candidate work visible.

### Unified backend boundary

RepoReaper is mounted in-process at `/api/products/repo-reaper` by the shared
PatchHive backend. The standalone binary is a thin launcher over the same
library and router, so standalone and suite deployments execute one engine.

Suite mode uses `PATCHHIVE_DB_PATH` and namespaced `repo_reaper_*` tables.
Standalone mode retains `REAPER_DB_PATH` and the historical
`repo-reaper.db` fallback. The database consolidation tool can import only the
preserved RepoReaper database with `--only repo-reaper`; the import is
idempotent and records its source tables in the consolidation manifest.

Integration does not broaden authority. For GitHub writes, RepoReaper uses only
`REPO_REAPER_GITHUB_TOKEN_RW`, or the bot token saved on its Reaper agent. It requires the existing
repository policy and approval checks, consumes suite PR budgets, and permits a
non-draft autonomous PR only after validation reports `passed`. Startup owns
one restored agent team, worker semaphore, PR monitor, and schedule loop for the
entire shared process.

RepoReaper's agent team is also the seed implementation of the shared PatchHive
Squad pattern. Future AI-capable products should reuse the shared Squad
substrate for provider/model setup, encrypted per-agent secrets, presets,
readiness, and HiveCore visibility instead of copying RepoReaper's team builder.
See [Shared Squad architecture](../shared-squad-architecture.md).

---

## Core Workflow

```
┌──────────────┐     ┌──────────┐     ┌───────────┐     ┌──────────┐     ┌────────────┐
│   Scout      │ ──► │  Judge   │ ──► │  Reaper   │ ──► │  Smith   │ ──► │ Gatekeeper │
│ (discover +  │     │ (select  │     │ (generate │     │ (review  │     │ (test + PR │
│  score)      │     │  files)  │     │  patch)   │     │ + refine)│     │  publish)  │
└──────────────┘     └──────────┘     └───────────┘     └──────────┘     └────────────┘
```

### Phase 1 — Scan (Scout)
- If `target_repo` is supplied, reads that exact `owner/repo` and collects matching open issues there
- If autonomous discovery is selected, queries GitHub search API (`GET /search/repositories`) with language, star minimum, and an optional explicit search query; a blank override does not inject a hidden topic
- Applies allowlist / denylist / opt-out filters from the shared `patchhive_repo_policy` table
- Treats `max_repos` as an output cap, not a search-effort cap: it may inspect a bounded oversample of repository results to find work in at most that many repositories
- Collects matching open issues until the repository or issue cap is filled, or the bounded search is exhausted
- AI-scores each issue (0–100) for fixability
- If the bounded search finds no matching issues, records `no_candidates`, reports how many eligible repositories were inspected, and skips the Scout analysis call
- Emits SSE events: `phase: scan`, `repos`, `issues`

### Phase 2 — Triage
- Prioritises issues by score, up to `max_issues` per run
- Emits `phase: triage`

### Phase 3 — Fix (Reaper / Judge / Smith / Gatekeeper)
- For each issue, concurrently (limited by a semaphore of `concurrency`):
  1. **Comment** on the issue announcing the hunt, or update the comment from an earlier one
  2. **Fork** the upstream repo via GitHub API, and bring an existing fork up to date. The attempt stops if that fails, or if the fork's default branch has commits of its own
  3. **Clone** (depth=10) with the bot token from an inline Git credential helper. Git uses no other helper of the machine
  4. **Branch** (`reaper/issue-{N}`)
  5. **Judge** selects relevant files by analysing the repo structure
  6. **Reaper** generates a unified diff patch via AI
  7. **Self-heal**: if `git apply --check` fails, the Reaper retries with the error context
  8. **Smith** reviews the patch — if confidence < `MIN_REVIEW_CONFIDENCE`, the patch is rejected (and optionally queued as a FailGuard candidate in RepoMemory)
  9. **Gatekeeper** runs tests in a sandboxed Docker container (pytest, cargo, go, npm) with up to `retry_count` retries
  10. **Gatekeeper** commits + pushes the branch with the explicit bot token and opens a PR (draft if tests are not run or fail, full PR if they pass)

### Phase 4 — Finalize
- Records the run summary: total fixed, attempted, cost
- Emits `phase` with the run's status, then `done`
- Releases the active run, so that another can start

### Example Run Request

```json
POST /run
X-API-Key: rr-...

{
  "target_repo": "",
  "search_query": "",
  "language": "python",
  "min_stars": 100,
  "max_repos": 10,
  "max_issues": 5,
  "labels": ["bug"],
  "concurrency": 3,
  "retry_count": 2,
  "cost_budget_usd": 0.50
}
```

### Example Dry Run Request

```json
POST /dry-run
X-API-Key: rr-...

{
  "target_repo": "",
  "search_query": "topic:machine-learning language:python stars:>500 is:public",
  "language": "python",
  "min_stars": 500,
  "max_repos": 5,
  "max_issues": 3,
  "labels": ["bug", "help wanted"]
}
```

### Response (SSE Stream)

Run endpoints (`/run`, `/dry-run`) return `text/event-stream` with these event types:

| Event | Data | Phase |
|-------|------|-------|
| `phase` | `{"phase":"scan"}` | Start |
| `log` | `{"msg":"...","type":"info\|success\|warn\|error"}` | Any |
| `agent_status` | `{"agent_id":"...","status":"idle\|working","task":"..."}` | Any |
| `agent_log` | `{"agent_id":"...","agent":"...","role":"...","msg":"...","type":"...","ts":"...","issue":{"id":"...","repo":"...","number":1}}`. `issue` is there once an agent works on one | Any |
| `repos` | `{"repos":[{"id":...,"full_name":"...","stars":...,...}]}` | Scan |
| `issues` | `{"issues":[...]}` | Scan/Triage |
| `issue_assign` | `{"id":...,"score":...,"reaper":"...","judge":"...","smith":"...","gatekeeper":"..."}` | Fix |
| `issue_confidence` | `{"id":...,"confidence":...}` | Fix |
| `issue_result` | `{"id":...,"status":"fixed\|skipped\|rejected\|error","pr":{...}}` | Fix |
| `cost_update` | `{"run_cost":...,"lifetime_cost":...}` | Fix |
| `capacity` | `{"status":"waiting","message":"..."}`. All process-wide workers are busy, so the issue waits | Fix |
| `dry_run_report` | `{"report":{...}}`, the Scout's report | Dry run |
| `error` | `{"msg":"..."}` | Any |
| `run_started` | `{"run_id":"...","settings":{...}}`, the settings that the run keeps to its end | Start |
| `failguard_lesson` | `{"issue":{...},"candidate_id":"...","title":"...","lesson":"...","status":"...","message":"..."}` | Smith rejection, with RepoMemory connected |
| `done` | `{"status":"...","reason":"...","retry":false,"total_fixed":...,"total_attempted":...,"run_id":"...","cost":...}` | Always last |

A stream that ends without `done` was cut off. A caller that sent its own id in the header
`X-PatchHive-Operation-Id` can then ask for the end at `GET /runs/by-operation/{id}`. The answer
is `{"run_id":"...","ending":{...}}`, where `ending` is the data of `done`, or null while it is not
known. If no run ever started with that id, the answer is 404 with `{"error":"unknown_operation"}`.
A second run with the same id does not start.

| `status` in `done` | Meaning |
|--------------------|---------|
| `done`, `partial` | All or some of the attempts opened a pull request, or the dry run reported |
| `no_candidates` | No open issue matched |
| `failed` | It tried and did not manage, or GitHub could not be read |
| `skipped` | Rules stopped every attempt, for example the release review or a pull request limit |
| `cancelled` | Somebody stopped the run. Pull requests that it opened before that stay, and are counted in the answer |
| `interrupted` | RepoReaper itself went down during the run, and no pull request came of it. Only `ending` has this status |
| `uncertain` | GitHub did not say if it opened a pull request. RepoReaper keeps asking for 7 days, and then changes `ending` |
| `held` | Issues matched, and none qualified. `reason` says why |
| `stale` | The issue in `target_issue` is closed or gone |
| `refused` | The run never started because something is missing. It has no `run_id` |
| `busy` | Another run is going on. It has no `run_id` |

`retry` is `true` when the same request may work later. `done` leaves it out after a run that tried
to fix issues.

`POST /runs/{run_id}/stop` stops the run that is going on. It answers 202 at once. The run then
ends after the step it is in: no new issue starts, no further AI call is made, and nothing more is
published. A pull request that is being opened at that moment still opens and is recorded. If that
run is not going on, the answer is 409.

`GET /runs/{run_id}/live` follows the run that is going on. It sends every event from the run's
start and then the rest as it happens, so a page that was reloaded or opened late shows the same as
one that was there. If that run is not going on, the answer is 404. Events are kept in memory only
while the run lasts. `active_run` in `/health` has the id, and says if it is a dry run and if it is
being stopped. A caller that goes away does not stop a run.

### Lost pull requests

RepoReaper saves which branch it is about to publish before it pushes. If GitHub's reply is lost, or
RepoReaper is stopped, it looks for a pull request from that branch. If there is one, RepoReaper
tracks it as if nothing had happened. If GitHub says twice that there is none, RepoReaper deletes the
branch from its fork and frees the slot. Until GitHub answers, the slot stays taken.

---

## Inputs

### RunRequest Schema

| Field | Type | Default | Description |
|-------|------|---------|-------------|
| `target_repo` | string | `""` | Optional directed repo target in `owner/repo` format. When present, RepoReaper hunts issues only inside that repo. When blank, RepoReaper uses autonomous repo discovery. |
| `target_issue` | number | none | Work on this issue of `target_repo` and no other, whatever its labels. HiveCore sets it for approved work. |
| `search_query` | string | `""` | Optional GitHub repository-search override. Blank uses `stars:>{min_stars} is:public archived:false language:{language}`. |
| `language` | string | `"python"` | Programming language filter |
| `min_stars` | u32 | `50` | Minimum repo stars |
| `max_repos` | usize | `10` | Maximum repositories represented in the run (1-100). Discovery may inspect more search results, within a hard bound, to fill this scope. |
| `max_issues` | usize | `10` | Max issues to process (1-100) |
| `min_fixability_score` | i64 | `60` | Lowest Scout score (0-100) that a mission may work on. Issues below it are `held` |
| `labels` | string[] | `["bug"]` | GitHub issue labels to filter by |
| `concurrency` | usize | `3` | Max concurrent fix jobs (1-32) |
| `retry_count` | usize | `3` | Patch/test retry attempts per issue (0-10) |
| `cost_budget_usd` | f64 | `0.0` | Run cost cap. `0` uses `COST_BUDGET_USD`, and a larger value than that is lowered to it. HiveCore sets it to what a mandate reserved for the run |
| `target_selection_mode` | string | none | `direct` or `discovery`. Without it, `target_repo` decides |
| `hivecore_mandate_id` | string | none | The mandate that this run belongs to. HiveCore sets it |

### Repo Filters (via API)

Three list types, stored in the shared `patchhive_repo_policy` SQLite table:

- **allowlist** — only scan these repos (overrides search)
- **denylist** / **blocklist** — exclude specific repos
- **opt_out** / **opt-out** / **optout** — respect upstream non-consent

### Directed and Autonomous Modes

RepoReaper supports both operating modes described in [Product operating modes](../product-operating-modes.md):

- **Directed mode:** set `target_repo` to `owner/repo`. RepoReaper reads that repository, collects matching open issues, scores them, and then proceeds through Dry Stalk or the guarded write path.
- **Autonomous mode:** leave `target_repo` blank. RepoReaper discovers repositories from `search_query`, `language`, `min_stars`, `labels`, and `max_repos`.

Both modes honor allowlist, denylist, and opt-out controls. A malformed `target_repo` stops discovery for that run instead of falling back to broad autonomous search.

Run history keeps these modes visible:

- Dry Stalk creates a saved `dry_run=true` run with candidate and Scout-report evidence.
- The Dry Stalk section shows the newest one, or the one opened from History.
- History lists missions and Dry Stalks. Its Kind filter separates them.
- Saved runs expose `run_style` as `targeted` or `autonomous`.
- Targeted runs expose `target_repo`.

---

## Outputs

- **Pull requests** opened on target repos with full attribution:
  - Commit message: `fix: {title} (closes #{N})`
  - PR body includes: Reaper confidence, fixability score, files changed, test results, agent attribution, and `Closes #{N}`
  - Full PR only if tests pass. Draft PR if they fail, are disabled (the default), or could not run
- **Run history** persisted in SQLite
- **Rejected patches** stored with Smith feedback for later review
- **SSE stream** for real-time UI updates

---

## Safety Boundary

- **Auth-gated**: API key (`rr-...`) required for all endpoints except `/health`, `/auth/*`, `/startup/checks`, `/capabilities`, and `/webhook/github`
- **Bootstrap**: the first key can be made only from the same machine. In Docker every caller looks remote, so set `REAPER_API_KEY_HASH` before the first start, as [Local Development](#local-development) shows. `PATCHHIVE_ALLOW_REMOTE_BOOTSTRAP=true` lifts the limit for everyone who can reach the port
- **Tests opt-in**: untrusted test execution is disabled by default (`REAPER_ENABLE_UNTRUSTED_TESTS` must be `true`); a repository trusted by configured HiveCore policy may enter the Docker sandbox without that global opt-in
- **Sandboxed execution**: Docker sandbox with `--network none`, `--cap-drop ALL`, `--pids-limit 256`, `--memory 2g`, `--cpus 2`
- **Host execution**: requires `REAPER_TEST_SANDBOX=host` and `REAPER_ALLOW_HOST_TESTS=true`, and for a repository that HiveCore does not trust also `REAPER_ENABLE_UNTRUSTED_TESTS=true`
- **Test timeout**: configurable via `REAPER_TEST_TIMEOUT_SECONDS` (default: 600s)
- **Cost budget**: `COST_BUDGET_USD` is the hard AI-spend ceiling per run (0 = uncapped, with a warning). A request may choose a smaller `cost_budget_usd`, but cannot raise the configured ceiling. Model calls reserve estimated capacity atomically before dispatch, including concurrent and failed work. A call that fails keeps its reservation. A Dry Stalk and a follow-up on a pull request keep to the same budget, and their cost is saved. `$5` means 5. Any other text that is no amount is refused when it is saved, and a run refuses to start with it. The amounts are estimates, except where the provider reports the charge.
- **Concurrency limiting**: Semaphore-based; configurable per run
- **Only one run at a time**: missions, Dry Stalks, schedules and webhook fixes share one claim (`active_run` in `/health`)
- **Suite policy and PR capacity**: when `PATCHHIVE_HIVECORE_URL` is configured, RepoReaper fails closed on unavailable repository policy, atomically rechecks per-owner open-PR/cooldown limits, reserves both its product slot and suite-wide slot immediately before PR creation, and releases capacity on failed creation or observed PR closure/merge. Mandate runs use their canonical limits; direct and scheduled runs use conservative defaults.
- **Release review**: every generated diff needs an explicit `safe` recommendation immediately before publication. A configured TrustGate gives it, and if TrustGate is unreachable or answers anything else, the attempt is held. Without a TrustGate, RepoReaper runs the same engine itself, with rules saved through `/review-rules`. It keeps each review, and passes RepoMemory's lessons in when RepoMemory is configured.
- **Readiness before spending**: a run, a scheduled run, a new-issue webhook and a follow-up first prove that a patch could be published: the review works, GitHub accepts the write token, `BOT_GITHUB_EMAIL` is set and a Judge, a Reaper and a Smith exist. If not, no AI is asked and no comment or fork appears. The review is proven again before each patch is paid for, so a TrustGate or RepoMemory that stops during a run leaves the remaining issues held (`review_unavailable`).
- **Pull request limit**: without HiveCore, one owner gets at most `REAPER_MAX_OPEN_PRS_PER_OWNER` open pull requests (default 3). It is counted before any AI call and again before publication. Before refusing, RepoReaper asks GitHub whether one was closed or merged, and no answer frees no place.
- **Existing PR guard**: before starting patch generation, RepoReaper checks the
  GitHub issue timeline for open pull requests already linked to the issue. If
  one exists, RepoReaper records a held attempt and does not open a competing PR.
  If the linked-PR check cannot be verified, RepoReaper holds instead of risking
  duplicate maintainer noise.
- **Public opt-out list**: RepoReaper writes nothing to GitHub without a list from the last 24 hours, and nothing to a repository on it. It checks before a run, before each fix, and before each GitHub write.
- **File system confinement**: `collect_files_selective` validates that all paths stay within the repo root; any path that canonicalizes outside is silently skipped
- **No secrets in output**: API keys are masked in config responses
- **Temporary work directories**: cleaned up after each attempt

---

## Local Development

### Docker (full stack)

```bash
cd products/repo-reaper
[ -e .env ] || cp .env.example .env
../../scripts/set-suite-api-key.sh --products repo-reaper --no-suite   # asks for the key you sign in with
mkdir -p data && sudo chown 10001:10001 data   # the container runs as this user
docker compose up --build
```

[Running one product alone](README.md#running-one-product-alone) explains the extra steps.

| Service | URL |
|---------|-----|
| Backend | `http://localhost:8000` |
| Frontend | `http://localhost:5173` |

Backend: `http://localhost:8000`
Frontend: `http://localhost:5173`

Tests do not run in this setup. The backend's container has no Docker client, so validation reports
`skipped` and every pull request opens as a draft. Run the backend from source to use the Docker
sandbox.

### The page

The page lives at `products/repo-reaper/frontend/`. Its workflows:

- Squad can recruit a starter team and edit the agent team through `/agents`.
- Squad includes provider defaults for the active team, so custom
  OpenAI-compatible base URLs, provider keys, and optional bot overrides can be
  entered once and applied to every agent instead of pasted into each role.
- Provider defaults can pull the current model list through RepoReaper's
  `/models/:provider` endpoint while keeping manual model entry available for
  custom providers with incomplete model-list support. The shared picker filters
  obvious non-text models such as embeddings, rerankers, STT/TTS/audio,
  image/video, moderation, and provider utility entries from noisy catalogs.
  Free provider models remain visible by default, and RepoReaper can narrow
  the picker to free-marked model IDs when the operator enables **Only free
  models**.
- **Codex (ChatGPT subscription)** is a distinct Squad provider. Its discovery
  path requires positively authenticated Codex evidence from
  `@patchhive/ai-local`, returns only Codex-owned gateway models, and pins model
  tests and agent calls to the Codex adapter. It does not accept or persist a
  per-agent provider API key or custom base URL; Codex remains the sole owner of
  OAuth login, refresh, and logout.
- Provider defaults can also test the selected model through
  `/models/:provider/test`, which sends a tiny prompt through RepoReaper's real
  provider runtime and reports auth, rate limit, timeout, or provider errors.
- Mission control is blocked until the squad has all five roles, and Dry Stalk
  until it has a Scout, so a run does not fail with a bare `No agents configured`
  backend error.
- RepoReaper persists the active team and saved team presets in SQLite. The
  preset lifecycle is save, activate/load, and delete.
  Per-agent API keys and bot token overrides are encrypted at rest when
  `REAPER_ENCRYPTION_KEY` or `PATCHHIVE_ENCRYPTION_KEY` is set. Without one of
  those keys, secret fields stay memory-only and are not written to SQLite.
  When an encryption key is added later, RepoReaper migrates existing plaintext
  active-team and preset secret fields on boot.
- Dry Stalk remains no-write, but it still needs at least a Scout agent because
  issue scoring and dry-run analysis use the AI agent pipeline.

The Squad surface covers role editing, provider defaults, live model
discovery and testing, the two model filters, encrypted credential
posture, cooldown clearing, and the complete preset lifecycle.

### Specialist workflow and safety matrix

RepoReaper's page is built from the shared Honeycomb parts and keeps every operator workflow
below. The sections are in the sidebar.

| Section | What it holds |
|---------|---------------|
| **Mission control** | The five roles with who is working, and on which issue, the candidate queue with scores, the live log, GitHub calls left, and **Stop mission**. Picking a candidate filters the log to its journey, from its score to its result. The settings and the spending of the run that goes on are apart from the settings of the next one. A run ends with a summary: what was fixed, the pull requests, the cost and the FailGuard lessons, which link to RepoMemory inside Tendwright. There it also links to what the other products saved about each pull request it opened, and their pages link back to the mission. A launch is reviewed in a dialog first, which names what may be written |
| **Dry Stalk** | The same page for a run that never writes, with the Scout report. It has a neutral color, dashed borders and no launch dialog, so that nobody takes it for a mission |
| **History** | Runs with search, filters, order and saved views, each run's attempts, steps, patch and totals, rejected patches, and outcomes per agent |
| **Pull requests** | Open, merged, closed and tracked pull requests, their review state, and a new look at one or all of them |
| **Squad** | Agents, a starter team, saved squads, provider and model search and test, and resting providers |
| **Controls** | Mission and Dry Stalk schedules, kept apart, repository lists, watch mode, the service token and server settings |
| **Checks** | Startup checks, GitHub write access, workers, lifetime cost, and the state of the server |

`?tab=` opens a section and `?run=` opens a run, so both can be linked. The sections are
`mission`, `dry`, `history`, `prs`, `squad`, `controls` and `checks`. A page that opens while
any run is going on, whoever started it, shows that run from its first event. The repository
selector in the top bar narrows History and Pull requests. Intake is part of Mission control and
Dry Stalk, so there is no Sources section.

RepoReaper's Squad picker enables **Only models that suit agents** by default. It uses
provider capability metadata when available and remains independent from the
optional **Only free models** price filter. Manual model entry always remains usable
as an explicit operator override.

An issue has one score, which the Scout gives it before anything else and which
alone decides whether a mission may work on it. The Scout report only names
issues by repository and number. The server adds their titles and scores, leaves
out issues that the run did not find, and turns advice to attempt an issue that
is not eligible into `held`. The page shows reports from earlier versions, where
the AI wrote a second score, with the scores of the queue.

Dry Stalk validates Scout summaries against a typed report contract. A malformed
or truncated response gets one bounded repair request; if that also fails, the
run retains its scored candidate evidence but finishes `partial` instead of
claiming a complete analysis. The page renders a valid report as a human
assessment with recommendation, success band, risk, top candidate, and shortlist;
raw JSON remains collapsed troubleshooting evidence, while copied Markdown uses
the human-readable structure. Dry Stalk history uses candidate and score-threshold
language instead of fix/attempt language, and its saved timeline records discovery,
scoring availability, and Scout assessment completion. Stored agents that used `custom` with the exact
OpenRouter base URL migrate to the first-class `openrouter` provider identity.

Scout ranking is evidence, not write authorization. Patch missions default to a
60/100 minimum fixability score, and candidates below the configured per-run
threshold remain visible as `held` without receiving an issue comment, clone,
patch attempt, or other repository write. If Scout scoring is unavailable, the
write pipeline fails closed regardless of the configured threshold. Dry Stalk
continues to retain and analyze the complete bounded candidate set.

RepoReaper keeps one status comment per issue, and every later attempt updates it.
The comment moves from `attempting fix` to the held, error, or pull-request outcome.
It is recognized by its hidden marker and by its author, which must be the bot's own
account. If GitHub cannot say whether the comment exists, nothing is posted. Older
versions left one comment per attempt; the newest of those is updated and the others
stay as they are.

A hunt skips an issue that RepoReaper could not fix in the last 7 days, before Scout
scoring, unless somebody has edited the issue or commented since. The candidate shows
as `held` with the reason, and the run history records it. An outage, a spent budget
or a policy refusal is not such a failure. The rule holds for every schedule and for
discovery. A run that an operator or HiveCore aims at one repository tries again.

OpenRouter patch and review calls request low-effort, excluded reasoning, while
small deterministic Scout-scoring and connectivity contracts disable optional
reasoning entirely. An empty length-limited completion receives one retry with
a larger bounded completion allowance. When Scout scoring still fails,
candidates are stored as `unscored` rather than receiving a fabricated neutral
score, and the write gate continues to fail closed.

OpenRouter run cost uses the provider's returned `usage.cost` rather than the
generic fallback estimator. Free routes therefore record zero cost, while paid
OpenRouter routes retain the provider-reported charge.

Scheduling is a safety contract, not only a UI feature:

- schedules persist `direct` or `discovery`; an empty target never silently
  changes a direct schedule into broad discovery;
- `dry_run` schedules remain no-write and may run automatically within the
  configured evidence and cost bounds. Their UI omits
  patch-worker concurrency because Dry Stalk never starts a fix wave;
- `run` schedules are a distinct write-capable action. Enabling one is an
  explicit recurring operator authorization, but every execution still passes
  repository policy, trusted-test policy, validation, PR-budget, existing-PR,
  and GitHub-write gates;
- due-work claiming, last-run status, and run-now use the shared
  `patchhive_product_core::scheduling` lifecycle;
- one mission, Dry Stalk or webhook fix runs at a time, whether the operator, a
  schedule, a webhook or HiveCore started it. An approved maintainer follow-up
  is separate and may run beside it.

RepoReaper backlog:

- Add links from attempts to the GitHub issue status comments and PR comments
  RepoReaper posted. The current UI links to the issue and PR, but does not
  persist individual comment URLs.
- Complete the operator visual acceptance pass for the maintainer-feedback
  follow-up workflow on a RepoReaper-owned pull request. The guarded backend
  path is implemented and covered by tests; exercising it performs a real
  write and therefore remains an explicit operator action.
- Standardize the suite-wide write/test policy. RepoReaper already treats
  disabled untrusted tests as "not proven" rather than a failure worth retrying,
  but future write-capable products need the same distinction between
  untrusted-disabled, sandboxed-passed, sandboxed-failed, and host-approved test
  execution.

### Split Backend + Frontend

```bash
# Terminal 1
cd products/repo-reaper/backend
[ -e .env ] || cp ../.env.example .env
cargo run

# Terminal 2
cd products/repo-reaper/frontend
npm install
VITE_API_URL=http://127.0.0.1:8000 npm run dev
```

### Environment

```bash
# Required
REPO_REAPER_GITHUB_TOKEN_RW=ghp_...           # Classic PAT: public_repo, or repo for private repositories. Add workflow if workflow files may change
BOT_GITHUB_USER=patchhive-bot

# Email address on the bot's commits, also required
BOT_GITHUB_EMAIL=bot@patchhive.dev

# AI — choose one of:
PROVIDER_API_KEY=sk-...             # Direct provider key (global fallback)
PATCHHIVE_AI_URL=http://...         # OpenAI-compatible local gateway (e.g. @patchhive/ai-local)
PATCHHIVE_AI_GATEWAY_API_KEY=...   # Required with PATCHHIVE_AI_URL. `npm run configure:ai-local` writes both into the root .env
OLLAMA_BASE_URL=http://localhost:11434

# Optional
COST_BUDGET_USD=0.50                # Run cost cap
MIN_REVIEW_CONFIDENCE=40            # Minimum Smith confidence (0–100)
RETRY_COUNT=3                       # Retries for a fix that a webhook starts
WEBHOOK_SECRET=whsec_...            # GitHub webhook secret for watch-mode
REAPER_API_KEY_HASH=...             # Pre-seeded auth hash
REAPER_SERVICE_TOKEN_HASH=...       # Service-token hash for HiveCore
REAPER_ENCRYPTION_KEY=...           # Encrypts saved active-team secrets
REAPER_DB_PATH=/tmp/repo-reaper.db
REAPER_WORK_DIR=/tmp/repo-reaper
REAPER_PORT=8000
REAPER_ENABLE_UNTRUSTED_TESTS=false
REAPER_TEST_SANDBOX=docker          # docker | host
REAPER_ALLOW_HOST_TESTS=false
REAPER_TEST_TIMEOUT_SECONDS=600

# RepoMemory integration (optional)
PATCHHIVE_REPO_MEMORY_URL=http://...
PATCHHIVE_REPO_MEMORY_API_KEY=...

# TrustGate as the release authority. Without it, RepoReaper reviews by itself.
PATCHHIVE_TRUST_GATE_URL=http://localhost:8100/api/products/trust-gate
PATCHHIVE_TRUST_GATE_SERVICE_TOKEN=...
# PATCHHIVE_TRUST_GATE_API_KEY=...  # compatibility alternative
```

---

## Configuration (Environment Variables)

| Variable | Required | Default | Purpose |
|----------|----------|---------|---------|
| `REPO_REAPER_GITHUB_TOKEN_RW` | ✅ | — | PAT for repo discovery, clone, push, PR creation |
| `BOT_GITHUB_USER` | ✅ | — | Git commit author |
| `BOT_GITHUB_EMAIL` | ✅ | — | Email address on the bot's commits |
| `PROVIDER_API_KEY` | ❌ | — | Fallback AI provider API key |
| `PATCHHIVE_AI_URL` | ❌ | — | OpenAI-compatible local AI gateway |
| `PATCHHIVE_AI_GATEWAY_API_KEY` | With `PATCHHIVE_AI_URL` | — | Shared bearer for authenticated calls to the local AI gateway; not a provider credential |
| `OLLAMA_BASE_URL` | ❌ | `http://localhost:11434` | Ollama endpoint |
| `ANTHROPIC_API_KEY` | ❌ | — | Provider-specific API key |
| `OPENAI_API_KEY` | ❌ | — | Provider-specific API key |
| `OPENAI_BASE_URL` / `GROQ_BASE_URL` | ❌ | The provider's own address | Another address for that provider. `PATCHHIVE_AI_URL` wins over `OPENAI_BASE_URL` |
| `GEMINI_API_KEY` | ❌ | — | Provider-specific API key. Falls back to `GOOGLE_API_KEY` |
| `GROQ_API_KEY` | ❌ | — | Provider-specific API key |
| `OPENROUTER_API_KEY` | ❌ | — | OpenRouter API key |
| `OPENROUTER_BASE_URL` | ❌ | `https://openrouter.ai/api/v1` | Optional OpenRouter-compatible endpoint override |
| `CUSTOM_AI_API_KEY` | ❌ | — | Key for the `custom` provider. Falls back to `OPENAI_API_KEY`, then `PROVIDER_API_KEY` |
| `CUSTOM_AI_BASE_URL` | ❌ | — | Provider-specific base URL. A saved key is sent only to its provider's configured or default address, so set this to use `CUSTOM_AI_API_KEY`; otherwise enter a key on the agent |
| `COST_BUDGET_USD` | ❌ | `0` (uncapped) | Per-run AI cost cap |
| `MIN_REVIEW_CONFIDENCE` | ❌ | `40` | Min Smith confidence to proceed |
| `RETRY_COUNT` | ❌ | `3` | Patch/test retries for a fix that a webhook starts. Other runs use the `retry_count` of their request |
| `REAPER_MAX_ACTIVE_WORKERS` | ❌ | `3` | Process-wide cap shared by manual, scheduled, webhook, patch, and test workers (1-128). Maintainer follow-ups do not count |
| `REAPER_MAX_PUBLISH_FILES` | ❌ | `100` | A patch that touches more files is not published |
| `REAPER_MAX_PUBLISH_DIFF_BYTES` | ❌ | `1000000` | A larger diff is not published |
| `REAPER_MAX_OPEN_PRS_PER_OWNER` | ❌ | `3` | Open pull requests per repository owner when HiveCore is not set up |
| `WEBHOOK_SECRET` | ❌ | — | GitHub webhook secret |
| `PATCHHIVE_OPT_OUT_LIST` | ❌ | — | Set to `off` to stop reading the public opt-out list. Opt-outs already read still count. RepoReaper then writes only to repositories that its GitHub account administers. Shown as a warning in the startup checks |
| `PATCHHIVE_OPT_OUT_FEED_URL` / `PATCHHIVE_OPT_OUT_SYNC_KEY` | ❌ | The PatchHive registry | Read the opt-out list from this address instead, and the key for it |
| `HIVE_CORE_OPT_OUT_SYNC_INTERVAL_SECONDS` | ❌ | `300` | How often the list is read (30-3600) |
| `REAPER_API_KEY_HASH` | In Docker | — | Pre-seeded auth hash. From source, the page can make the first key instead |
| `REAPER_SERVICE_TOKEN_HASH` | ❌ | — | Service-token hash for HiveCore |
| `REAPER_ENCRYPTION_KEY` | ❌ | — | Encrypt active-team API keys and bot token overrides in SQLite |
| `PATCHHIVE_ENCRYPTION_KEY` | ❌ | — | Suite-wide fallback encryption key used when `REAPER_ENCRYPTION_KEY` is unset |
| `REAPER_DB_POOL_SIZE` | ❌ | Worker cap + 4, or `PATCHHIVE_DB_POOL_SIZE` if that is larger | SQLite connection pool size. A smaller pool makes saves wait, up to 10 seconds. After that the log says what was lost |
| `REAPER_DB_PATH` | ❌ | `repo-reaper.db` in the working folder | SQLite database path. `PATCHHIVE_DB_PATH` wins over it |
| `REAPER_WORK_DIR` | ❌ | `/tmp/repo-reaper` | Clone workspace |
| `REAPER_PORT` | ❌ | `8000` | HTTP listen port |
| `REAPER_ENABLE_UNTRUSTED_TESTS` | ❌ | `false` | Run the tests of every repository, not only of those trusted in HiveCore |
| `REAPER_TEST_SANDBOX` | ❌ | `docker` | Test sandbox mode, `docker` or `host` |
| `REAPER_ALLOW_HOST_TESTS` | ❌ | `false` | Allow host test execution when `REAPER_TEST_SANDBOX=host` |
| `REAPER_TEST_TIMEOUT_SECONDS` | ❌ | `600` | Test timeout |
| `PATCHHIVE_HIVECORE_URL` | ❌ | — | HiveCore's address, `http://localhost:8100/api/products/hive-core` in the unified backend. Turns on its repository policy and pull request budgets. While it does not answer, RepoReaper starts no fix |
| `PATCHHIVE_HIVECORE_SERVICE_TOKEN` | ❌ | — | Preferred HiveCore machine credential |
| `PATCHHIVE_HIVECORE_API_KEY` | ❌ | — | Compatibility operator-key alternative |
| `PATCHHIVE_SUITE_BOOTSTRAP_SECRET` | ❌ | — | Lets HiveCore make or rotate the service token |
| `PATCHHIVE_REPO_MEMORY_URL` | ❌ | — | RepoMemory API endpoint |
| `PATCHHIVE_REPO_MEMORY_SERVICE_TOKEN` | ❌ | — | Preferred scoped RepoMemory machine credential in standalone-network mode |
| `PATCHHIVE_REPO_MEMORY_API_KEY` | ❌ | — | Compatibility RepoMemory operator API key |
| `PATCHHIVE_TRUST_GATE_URL` | ❌ | — | TrustGate address for a RepoReaper that runs alone. Without it, RepoReaper reviews patches itself. The unified backend connects its own TrustGate |
| `PATCHHIVE_TRUST_GATE_SERVICE_TOKEN` | If TrustGate auth is enabled | — | Scoped TrustGate machine credential |
| `PATCHHIVE_TRUST_GATE_API_KEY` | ❌ | — | Compatibility operator-key alternative to the service token |

Settings that every backend reads, such as `PATCHHIVE_ENV_FILE`, `PATCHHIVE_CORS_ORIGINS`,
`PATCHHIVE_TRUST_PROXY`, the rate limits and `RUST_LOG`, are in the
[configuration standards](../CONFIGURATION_STANDARDS.md#shared--suite-level-variables). A RepoReaper
that runs alone listens on `0.0.0.0` unless `PATCHHIVE_BIND_ADDR` names another address.

Generate `REAPER_ENCRYPTION_KEY` or `PATCHHIVE_ENCRYPTION_KEY` with
`openssl rand -hex 32`. Startup checks reject short values and obvious
placeholders; retain the same key across restarts so persisted agent credentials
remain readable.

---

## Technical Architecture

### Module Tree

```
backend/src/
├── main.rs                  # Starts the standalone program
├── lib.rs                   # Router, auth endpoints, health, capabilities, background loops
├── pipeline.rs              # Run orchestration: discover, execute_run, run_fix_wave, dry_run
├── db.rs                    # SQLite persistence (runs, issue_attempts, pr_tracking, etc.)
├── github.rs                # GitHub API client (search, issues, forks, PRs, webhooks)
├── git_ops.rs               # Git operations (clone, branch, commit, push, apply_patch, run_tests)
├── agents.rs                # AI agent coordination (score, select_files, generate_patch, smith, retry)
├── ai_local.rs              # PatchHive AI local gateway client
├── active_run.rs            # The one run that is going on: claim, stop, and follow
├── ending.rs                # How a run ended, for `done` and for callers that ask later
├── failed_issues.rs         # Issues that failed in the last 7 days
├── pr_limit.rs              # Open pull requests per owner, without HiveCore
├── provider_keys.rs         # Saved AI keys, and the address each may be sent to
├── readiness.rs             # Can a patch be published? Asked before any AI call
├── recovery.rs              # Lost pull requests and interrupted runs
├── review.rs                # Release review, by TrustGate or built in
├── startup.rs               # Config validation and health checks
├── state.rs                 # AppState, AgentConfig, AgentStats types
├── fix_worker.rs            # Fix worker module (re-exports)
├── fix_worker/
│   ├── orchestrate.rs       # fix_one — per-issue orchestrator
│   ├── context.rs           # Clone, code selection, enriched context loading
│   ├── follow_up.rs         # Follow-ups on RepoReaper's own pull requests
│   ├── memory.rs            # RepoMemory context building, FailGuard candidate submission
│   ├── patch.rs             # Patch self-heal, PR publishing
│   ├── sse.rs               # SSE event helpers (alog, astatus, sse_ev)
│   └── types.rs             # Shared types, agent selection, scope builders
└── routes/
    ├── mod.rs               # Route re-exports
    ├── config.rs            # /config, /agents, /presets, /repo-lists, /cooldowns, /watch-mode
    ├── engagement.rs        # /maintainer-engagements/*
    ├── history.rs           # /history, /runs, /diff, /leaderboard, /rejected, /pr-tracking
    ├── review_rules.rs      # /review-rules, /release-reviews
    └── webhook.rs           # /webhook/github, /schedules, /automation/*
```

### Dependencies

| Package | Purpose |
|---------|---------|
| `axum` | HTTP server & router |
| `tokio` | Async runtime, mpsc channels, semaphore |
| `tokio-stream` / `futures` | Event streams |
| `rusqlite` | SQLite database |
| `reqwest` | HTTP client for GitHub API & AI providers |
| `serde` / `serde_json` | Serialization |
| `patchhive_product_core` | Shared PatchHive primitives (auth, settings files, startup, rate-limit, RepoMemory client) |
| `patchhive_github_pr` | Pull request client, webhook signature verification |
| `patchhive_trust_gate_engine` | The built-in release review |
| `chrono` / `uuid` | Timestamps, IDs |
| `tracing` / `tracing-subscriber` | Structured logging |
| `once_cell` | Shared state, such as the database pool |
| `anyhow` | Error handling |

### Agent Model

| Role | Icon | Color | Responsibility |
|------|------|-------|----------------|
| Scout | ◎ | `#4a9af0` | Search repos, collect issues, score fixability |
| Judge | ⚖ | `#e0a030` | Analyse repo structure, select relevant files for the patch |
| Reaper | ⚔ | `#c41e3a` | Generate the initial unified-diff patch |
| Smith | ⬢ | `#7b2d8b` | Review the patch, provide feedback, optionally refine |
| Gatekeeper | 🔒 | `#2a8a4a` | Run tests, commit & push, open PR |

Agents are configured via the `/agents` API endpoint. Each agent has:
- `id` (auto-generated UUID8 if empty)
- `name` (human-readable)
- `role` (one of the five above)
- `provider` (anthropic, openai, codex, gemini, groq, openrouter, custom, ollama)
- `model` (specific model name)
- `base_url`, `api_key`, `bot_token`, `bot_user` (per-agent overrides)
- `status` (idle/working)
- `stats` (fixed, skipped, errors, cost counters)

### Supported AI Providers & Models

| Provider | Models (static list) | Dynamic Discovery |
|----------|---------------------|-------------------|
| **Anthropic** | `claude-opus-4-6`, `claude-sonnet-4-6`, `claude-haiku-4-5`, `claude-sonnet-4-20250514` | `GET https://api.anthropic.com/v1/models` |
| **OpenAI** | `gpt-5.4`, `gpt-5.4-mini`, `gpt-5.4-nano`, `gpt-5.3-codex`, `gpt-5.2-codex`, `gpt-5.1`, `gpt-5-mini`, `gpt-5-nano`, `gpt-5.1-codex`, `gpt-5.1-codex-mini`, `gpt-5.1-codex-max`, `gpt-5-codex`, `gpt-5`, `gpt-4.1`, `gpt-4.1-mini`, `gpt-4.1-nano`, `o3`, `o4-mini`, `o3-mini` | `GET {base}/models` |
| **Codex** (ChatGPT subscription) | `gpt-5.4` | `GET {gateway}/v1/models`, Codex models only |
| **Gemini** | `gemini-2.0-flash`, `gemini-2.0-flash-lite`, `gemini-1.5-pro`, `gemini-2.5-pro` | `GET https://generativelanguage.googleapis.com/v1beta/models` |
| **Groq** | `llama-3.3-70b-versatile`, `llama-3.1-8b-instant`, `mixtral-8x7b-32768` | `GET {base}/models` |
| **OpenRouter** | `openrouter/free`, `openai/gpt-oss-20b:free` | `GET https://openrouter.ai/api/v1/models` |
| **Custom** | `gpt-4.1-mini`, `qwen2.5-coder`, `llama3.2` | `GET {base}/models` |
| **Ollama** | `llama3.2`, `codellama`, `deepseek-coder`, `qwen2.5-coder` | `GET {base}/api/tags` |
| **PatchHive AI** (local gateway) | — | `GET {gateway}/v1/models` |

**Key fallback chain**: the agent's own key → provider-specific API key → global `PROVIDER_API_KEY` → error. `{gateway}` is `PATCHHIVE_AI_URL` without a `/v1` at its end.

When `PATCHHIVE_AI_URL` is set, every `openai` agent uses that gateway, even if the agent has its own key or address. Only model search asks the provider directly, when you enter a key or address.

### SSE Streaming

All long-running operations (run, dry-run) use **Server-Sent Events**:

```
POST /run                   → text/event-stream
POST /dry-run               → text/event-stream
GET  /runs/{run_id}/live    → text/event-stream
```

The `axum::response::sse::Sse` response wraps a `tokio::sync::mpsc::Receiver` with a `KeepAlive` every 15s. The client receives real-time `agent_log`, `agent_status`, `repos`, `issues`, `issue_result`, `failguard_lesson`, `cost_update`, and `done` events.

### Database (SQLite)

| Table | Purpose |
|-------|---------|
| `repo_reaper_runs` | Run metadata (id, started_at, finished_at, total_fixed, total_attempted, total_cost_usd, status, config_json) |
| `repo_reaper_issue_attempts` | Per-issue attempt tracking (run_id, issue_number, status, skip_reason, pr_url, pr_number, agent assignments, cost_usd, confidence, patch_diff) |
| `repo_reaper_rejected_patches` | Patches that Smith rejected, with the feedback |
| `repo_reaper_run_artifacts` | Events of each run, read through `/runs/{run_id}/events` |
| `repo_reaper_dry_stalk_runs` | Candidates and Scout reports of Dry Stalks |
| `repo_reaper_publications` | Branches about to be published, to find a lost pull request |
| `repo_reaper_pr_reservation_commits` | How far each HiveCore pull request slot got |
| `repo_reaper_pr_tracking` | PR lifecycle (pr_number, repo, state, merged, review_state, last_checked) |
| `patchhive_product_schedules` | Run schedules, shared with every product in the same database |
| `repo_reaper_team_presets` | Saved agent team configurations |
| `patchhive_repo_policy` | Allowlist/denylist/opt-out entries, shared with every product in the same database |
| `patchhive_opt_out_list` | The public opt-out list, shared in the same way |
| `repo_reaper_agent_performance` | Totals per agent (agent_name, provider, model, role, total_fixed, total_skipped, total_errors, total_cost_usd) |
| `repo_reaper_settings` | Key-value settings, such as watch mode and the active team |
| `rule_sets`, `reviews` | Rules and results of the built-in release review |

### Startup Checks

On boot, RepoReaper checks its settings (`startup::validate_config`) and the public opt-out list. With an error, `/health` says `degraded`. Errors:

1. `BOT_GITHUB_USER` or `BOT_GITHUB_EMAIL` is empty
2. `REPO_REAPER_GITHUB_TOKEN_RW` is missing, or GitHub does not accept it
3. `REAPER_MAX_ACTIVE_WORKERS` is not 1-128, or, without HiveCore, `REAPER_MAX_OPEN_PRS_PER_OWNER` is not 1-100
4. The encryption key is too weak
5. The built-in review does not work, and no TrustGate is set up
6. The state of the public opt-out list cannot be read

Warnings: no `PROVIDER_API_KEY`, an AI gateway (`GET {gateway}/health`) that is not ready, no HiveCore, no encryption key, no `WEBHOOK_SECRET`, no recent opt-out list.

A run that was going on when RepoReaper stopped gets the status `crashed` at the next start.

---

## API Endpoints

### Authentication

| Method | Path | Description |
|--------|------|-------------|
| `GET` | `/auth/status` | Whether a key and a service token are set up, and the token's scopes and expiry |
| `POST` | `/auth/login` | `{"api_key": "rr-..."}` → `{"ok": true}`. 401 for a wrong key, 503 when no key exists |
| `POST` | `/auth/generate-key` | Generate first API key (localhost-only) |
| `POST` | `/auth/generate-service-token` | Generate HiveCore service token (operator key or suite bootstrap secret; localhost-only while no key exists) |
| `POST` | `/auth/rotate-service-token` | Rotate existing service token (same rule) |

### System

| Method | Path | Description |
|--------|------|-------------|
| `GET` | `/health` | Health check (returns version, agent count, the run that is going on, DB status, config errors) |
| `GET` | `/startup/checks` | Startup check results |
| `GET` | `/capabilities` | Product capabilities contract (for HiveCore) |

### Runs (authenticated)

| Method | Path | Description |
|--------|------|-------------|
| `POST` | `/run` | Start a full autonomous hunt (SSE stream) |
| `POST` | `/dry-run` | Dry run — discover & score only, no patches (SSE stream) |
| `POST` | `/runs/{run_id}/stop` | Stop the run that is going on |
| `GET` | `/runs/{run_id}/live` | Follow the run that is going on, from its first event (SSE stream) |
| `POST` | `/maintainer-engagements/follow-up` | Apply one exact approval-gated change request to an owned draft PR |
| `POST` | `/maintainer-engagements/reply` | Post one exact approval-gated attributed reply on an owned PR |

### Configuration (authenticated)

| Method | Path | Description |
|--------|------|-------------|
| `GET` | `/config` | Read config + provider models + roles + AI gateway status |
| `POST` | `/config` | Save server settings to the `.env` file: GitHub token, bot name and email, AI key, gateway and Ollama address, webhook secret, budget, confidence. They count after a restart |
| `GET` | `/agents` | List configured agents + cooldowns |
| `POST` | `/agents` | Replace entire agent team |
| `DELETE` | `/agents/:id` | Remove an agent |
| `GET` | `/models/:provider` | List available models (static + dynamic) |
| `POST` | `/models/:provider` | Force model refresh with optional API key / base URL |
| `POST` | `/models/:provider/test` | Send a tiny prompt to one model |
| `GET` | `/ai-local/status` | PatchHive AI gateway status |
| `GET` | `/presets` | List team presets |
| `POST` | `/presets` | Save a team preset |
| `POST` | `/presets/:name/load` | Make a preset the active team |
| `DELETE` | `/presets/:name` | Delete a preset |
| `GET` | `/repo-lists` | List allowlist/denylist/opt-out entries |
| `POST` | `/repo-lists` | Add a repo to a list |
| `DELETE` | `/repo-lists/*repo` | Remove a repo from all lists |
| `GET` | `/cooldowns` | List provider cooldowns |
| `DELETE` | `/cooldowns/:provider` | Clear a provider's cooldown |
| `GET` | `/watch-mode` | Get watch mode state |
| `POST` | `/watch-mode` | Set watch mode (auto-trigger on webhook) |
| `GET` | `/stats/lifetime-cost` | Lifetime AI cost |
| `GET` | `/review-rules` | Rules, defaults and rule packs of the built-in review |
| `POST` | `/review-rules` | Save a repository's rules, in TrustGate's format |
| `DELETE` | `/review-rules/{owner}/{repo}` | Delete a repository's rules |
| `GET` | `/release-reviews/{id}` | One saved review of a patch |

### History (authenticated)

| Method | Path | Description |
|--------|------|-------------|
| `GET` | `/history` | Run history |
| `GET` | `/runs` | Detailed run list |
| `GET` | `/runs/{run_id}` | One run in full. `/history/{run_id}` is the same |
| `GET` | `/runs/{run_id}/events` | Saved events of a run. `/runs/{run_id}/artifacts` is an older name |
| `GET` | `/runs/by-operation/{operation_id}` | How the run ended that a caller started with this id |
| `GET` | `/diff/:run_id/:issue_number` | Patch diff for a specific attempt |
| `GET` | `/leaderboard` | Agent performance leaderboard |
| `GET` | `/rejected` | List rejected patches |
| `GET` | `/pr-tracking` | PR lifecycle status |
| `POST` | `/pr-tracking/refresh` | Ask GitHub again about one pull request, named in the body |
| `POST` | `/pr-tracking/{repo}/{pr_number}/refresh` | The same, named in the path |
| `GET` | `/github/rate-limit` | GitHub API rate limit status |

### Webhook & Scheduling (authenticated except webhook)

| Method | Path | Description |
|--------|------|-------------|
| `POST` | `/webhook/github` | **Public** — GitHub webhook receiver (signature-verified) |
| `GET` / `POST` | `/automation/{action_id}/schedules` | List the schedules of `run` or `dry_run`, or save one by name with `cadence_hours` |
| `DELETE` | `/automation/{action_id}/schedules/{name}` | Delete a schedule |
| `POST` | `/automation/{action_id}/schedules/{name}/run` | Run a schedule now. Answers when the run ends |
| `GET` | `/schedules` | Older form, missions only: list schedules |
| `POST` | `/schedules` | Older form: add a schedule. Always makes a new one |
| `DELETE` | `/schedules/:id` | Older form: delete a schedule |
| `PATCH` | `/schedules/:id/toggle` | Older form: switch a schedule on or off |
| `POST` | `/emergency-stop` | The suite's emergency stop, sent by HiveCore. While it is on, no run starts, the running one is cancelled, and nothing is published |

---

## Webhook Integration

RepoReaper accepts GitHub webhooks for **watch mode**:

1. Configure a webhook in your GitHub repo pointing to `POST /webhook/github`
2. Set `WEBHOOK_SECRET` to match the GitHub secret
3. Enable watch mode via `POST /watch-mode {"enabled": true}`

When a webhook arrives, RepoReaper verifies the signature using `patchhive_github_pr::verify_github_webhook_signature`. An empty or missing secret is rejected with `403` before the payload is parsed. Watch mode gates every webhook-triggered write.

New issues and three maintainer-feedback event families are handled:

**`issues` (opened, labelled `bug`)** — in watch mode, RepoReaper tries to fix that one issue, if no run is active. It uses `MIN_REVIEW_CONFIDENCE`, `RETRY_COUNT` and `COST_BUDGET_USD`, and needs a Scout score of at least 60.

**`issue_comment` (created or edited, on a pull request), `pull_request_review`
(submitted or edited), and `pull_request_review_comment` (created or edited)**
are normalized into maintainer-feedback evidence. Acknowledgements and questions
do not enter the patch path. Stop, opt-out, and security language records a local
repository exclusion before returning. A trusted explicit change request returns
`operator_approval_required`; only the guarded maintainer action can start a
follow-up. The webhook's other answers are `own_comment`,
`commenter_not_authorized` and `maintainer_message_not_a_change_request`. None of
these answers is saved as a run.

The guarded action **adds a commit to the existing pull request** and never
opens a competing one, so it consumes no HiveCore PR budget. It refuses unless
every one of these holds:

| Gate | Refusal reason |
|------|----------------|
| RepoReaper opened the pull request (present in `repo_reaper_pr_tracking`) | `not_our_pull_request` |
| The pull request is open and unmerged | `pull_request_closed` |
| The pull request is a draft | `pull_request_not_draft` |
| Fewer than three follow-ups already attempted on it | `follow_up_cap_reached` |
| Repository policy permits automated writes | `repository_blocked` |
| The public opt-out list is from the last 24 hours, or turned off | `opt_out_list_outdated` |
| A Reaper agent is configured | `no_reaper_agent` |
| A Smith agent is configured | `no_smith_agent` |
| A patch could be published now, as in readiness before spending above | `cannot_publish` |
| Smith approves the corrected patch | `smith_rejected` |
| The corrected patch reaches `MIN_REVIEW_CONFIDENCE` | `confidence_below_floor` |
| The release review, by TrustGate or built in, finds the final diff safe | `trust_gate_rejected` |

Every refusal of the action is recorded as run evidence, so a follow-up that does not happen is visible in History and to HiveCore rather than silent. The cap is consumed when the attempt starts, so a failed follow-up cannot be retried indefinitely by re-commenting.

Automated follow-up commits go to draft pull requests only. Validation runs before
the commit is pushed, but its result does not hold the commit back: when tests
fail, are disabled, or find no usable runner, RepoReaper still pushes, the pull
request stays a draft, and its comment there says the tests failed or the commit
is unverified. A ready-for-review pull request is refused, including one
RepoReaper opened that way because its tests passed. RepoReaper does not turn it
back into a draft to make room for the follow-up.

### Scheduled Runs

Schedules are stored in the shared `patchhive_product_schedules` table with a number of hours between runs and a JSON request. Every 60 seconds the scheduler looks for what is due.

The older `/schedules` endpoint takes a `cron_expr` instead. It knows these values, and anything else means 24 hours. The time of day is not kept.

| Preset | Expression | Hours between runs |
|--------|-----------|---------------------|
| `hourly` | `0 * * * *` | 1 |
| `nightly` | `0 2 * * *` | 24 |
| `weekly` | `0 3 * * 0` | 168 |

---

## Monitoring

| Endpoint | What It Provides |
|----------|-----------------|
| `GET /health` | Status, version, agent count, run active flag, watch mode, lifetime cost, auth state, config errors, DB path |
| `GET /startup/checks` | Detailed startup check results |
| `GET /github/rate-limit` | GitHub API rate limit consumption |
| `GET /stats/lifetime-cost` | Total AI cost across all runs |
| `GET /capabilities` | Product contract for HiveCore integration |

---

## Deployment

### Docker

```bash
# The backend alone, from the repository root
docker build --file docker/backend-product.Dockerfile \
  --build-arg PRODUCT_SLUG=repo-reaper --build-arg BINARY_NAME=repo-reaper \
  --tag repo-reaper .
docker run -p 127.0.0.1:8000:8000 \
  -e REPO_REAPER_GITHUB_TOKEN_RW=... \
  -e BOT_GITHUB_USER=... \
  -e BOT_GITHUB_EMAIL=... \
  -e PROVIDER_API_KEY=... \
  -e REAPER_API_KEY_HASH=... \
  -e REAPER_DB_PATH=/data/repo-reaper.db \
  -v "$PWD/data:/data" \
  repo-reaper
```

`data` must belong to user 10001. For the backend with its page, use the steps under
[Local Development](#local-development).

### Native

```bash
cd products/repo-reaper/backend
[ -e .env ] || cp ../.env.example .env
# Edit .env with your configuration
cargo run --release
```

---

## Troubleshooting

| Symptom | Likely Cause | Check |
|---------|-------------|-------|
| `No agents configured` | Agent team not set up via API | `GET /agents` |
| `A RepoReaper operation is already active` | Only one run allowed at a time | Wait, or press **Stop mission** |
| No issues found | Filters too restrictive or no matching repos | Check `GET /repo-lists` and search query |
| GitHub 403 / rate limit | Token lacks permissions or rate-limited | `GET /github/rate-limit` |
| `Apply failed` | Patch doesn't match cloned code | Run again; the fork is brought up to date for each attempt |
| `Could not bring … up to date` | GitHub refused to sync the fork | Add the `workflow` scope if GitHub mentions workflows, or delete the fork so that a new one is made |
| Smith rejection | Confidence below threshold | Review patch quality, or lower `MIN_REVIEW_CONFIDENCE` if you accept more risk |
| Test failures | Environment issues or legit test breakage | Review the test output in History. `skipped` means that no test runner was found or that the backend has no `docker` program. A Docker that does not run shows as `failed` |
| SSE connection drops | Network proxy or timeout | Ensure SSE support (no buffering proxy) |

---

## Related Products

| Product | Relationship |
|---------|-------------|
| **SignalHive** | Precedes RepoReaper — surfaces candidate issues and signals |
| **TrustGate** | Reviews RepoReaper's generated diff before guarded delivery |
| **HiveCore** | Orchestrator — can dispatch runs and display results via the capabilities contract |
| **@patchhive/ai-local** | Local AI gateway — optional drop-in for direct provider calls |
| **RepoMemory** | Optional context store — loads remembered conventions and queues FailGuard candidates from Smith rejections |
| **MergeKeeper** | Future — could gate PR merging after RepoReaper opens the PR |

---

## Current Status

- **Active development** — core workflow (scan → fix → PR) is fully implemented
- Unified-backend engine mounted in-process at `/api/products/repo-reaper`
- The page lives at `products/repo-reaper/frontend/`
- CI: GitHub Actions runs `cargo fmt`, `cargo clippy` and `cargo test`, and builds the page and the exported backend
- No Prometheus or Kubernetes integration — health checks are HTTP-based
- Configuration is via `.env` file or environment variables
- Auth: API key hashing + optional service tokens for HiveCore
- The standalone mirror repo [`patchhive/reporeaper`](https://github.com/patchhive/reporeaper) is an exported copy of this directory
