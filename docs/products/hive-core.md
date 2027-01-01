# HiveCore

<p align="center">
  <img src="../assets/patchhive3.png" width="120" alt="Tendwright by PatchHive" />
</p>

HiveCore is the Tendwright control plane. It brings standalone Tendwright products into one operational interface for health, launch links, shared defaults, run history, capability visibility, action dispatch, and product handoffs.

`products/hive-core/frontend/` holds HiveCore's two pages: Tendwright's front page, and every
other section at `/control/`.

---

## Product Role

HiveCore is not a replacement for standalone products. Its first job is to make the suite legible: what is running, what is healthy, what capabilities exist, what work has happened, and where product contracts have drifted.

`patchhive-backend` is the browser-facing suite runtime: it mounts product engines,
owns the manifest registry, and exposes namespaced APIs behind one operator auth
flow. HiveCore is the cockpit and orchestration domain within that runtime. It owns
structured repository trust/exclusion policy and atomic outbound PR capacity while
the products remain distinct. See [Suite backend direction](../suite-backend-direction.md).

```
RepoReaper  SignalHive  TrustGate  RepoMemory  ReviewBee  MergeKeeper
FlakeSting  DepTriage   VulnTriage RefactorScout  ReleaseSentry
       │         │           │          │              │
       └─────────┴───────────┴──────────┴──────────────┘
                            │
                            ▼
                     ┌────────────┐
                     │  HiveCore  │
                     └─────┬──────┘
                           │
              ┌────────────┼────────────┐
              │            │            │
           Health      Settings     Overview
           Polling     (defaults,   (runtime
                       overrides,   products,
                       service      summary,
                       tokens)      contract
                                    drift)
```

---

### Front page

Tendwright opens on HiveCore's front page, a honeycomb with one cell for each product that
is switched on. Before there is a key it shows first-run setup, and before someone has
signed in it shows the sign-in. See [One sign-in](../decisions/0002-one-sign-in.md). The
page also lists what needs attention, recent activity and every product, and it pauses or
resumes new work. The badge, the "Needs attention" number and the list count the same
things: approvals, messages, products that are down, and products with failed runs in the
last 24 hours. Repeated failures of one product are one entry that opens to each run. A cell moves only while its product has a job running in this server. The
repository selector narrows the numbers and lists to one repository. HiveCore keeps the
newest six runs of each product, so such a number has a plus sign when there may be more.

### The other sections

HiveCore's other sections are one page at `/control/`, in the same frame as every product.
Each has its own address, and links from before the rebuild still open the right place.

| Section | Address | What it shows |
|---|---|---|
| Approvals | `#approvals` | Each action that awaits approval, with its target, effect, expiry and exact input. An approval works once |
| Runs | `#runs`, `#heatmap` | The newest runs of every product, and at what hours runs start |
| Suite runs | `#suite-runs` | A composer for several steps, a TOML field, and past suite runs |
| Mandates | `#mandates` | Standing orders, their limits, AI spending today against the budget, and what the conductor decided in each run |
| Work ledger | `#ledger` | The lifecycle state of each work item. `?find=` starts a search, `?work=` opens one item |
| Engagements | `#engagements` | What people wrote back, and the possible answers |
| Incidents | `#incidents`, `#runbook-history` | Products whose newest run failed, and past checks |
| Fleet | `#registry`, `#wiring`, `#capabilities`, `#drift`, `#tokens` | Availability and latency, the dependency map, actions, contract drift and service tokens |
| Controls | `#controls` | The emergency stop and its live state, pauses, shared limits, repository rules, pull request limits and health |
| Setup | `#setup` | Five steps from nothing to a tested suite |
| Change log | `#audit` | Recorded suite events, every dispatched action, and your own actions in this tab |

`?run=<id>` opens one run and `?filter=` narrows the list. An address that the page does not
understand is named on the page and is otherwise left out.

### Emergency stop

"Pause new work" lets running work finish. The emergency stop, next to it in the bar of every
HiveCore page, cancels what it can and blocks publication for the whole suite. It asks first,
and only its own step in Controls ends it. New work then stays paused until someone resumes it.

| What | While the stop is on |
|---|---|
| RepoReaper's hunts, dry runs and follow-ups | Cancelled before their next step. New ones are refused, also on RepoReaper's own page and from webhooks and schedules. They do not restart by themselves |
| Jobs in TrustGate, MergeKeeper and ReviewBee | Cannot be cancelled. They finish, and write nothing to GitHub. What they could not report is not sent later |
| Products that only read | Left alone, and listed as running where HiveCore can see them |
| A publication that started before the stop | May still complete. It is listed as published, not published or not confirmed, and never as stopped |
| AI calls on their way | Already paid for. Their answers are discarded where the work is cancelled |
| Corrections | RepoReaper may edit its own comments to say that a run was cancelled, and may delete a branch whose publication the stop cut off |

HiveCore saves the order, the suite pause and the list of publications in one transaction. The
same database decides whether a publication may start, so each one either began before the stop
and is listed, or never begins. HiveCore then asks every product that can write to GitHub to
confirm, again every 5 seconds while the stop is on. A product that did not confirm is shown as
unknown, and may still be running and publishing. Products save the order too, so a restart
does not end it. "Ask the Hive" still works, because it changes nothing.

Ctrl+K or `/` searches the pages, products and actions, and `?` lists the keyboard shortcuts.
Saving the controls writes only the parts that changed. Inside Tendwright the setup marks the
launcher, credentials, tokens and start as not needed, because every product is in the same
program. HiveCore's own build, without Tendwright, asks for the suite key and keeps it in the
page's memory until a reload.

## Core Workflow

```
Operator / Frontend
    │
    │   Background loop, every 30 seconds ─────► Poll each enabled product
    │                                              │
    │                                              ├── /health (3s timeout), /startup/checks
    │                                              ├── /capabilities, /runs, /auth/status
    │                                              └── Save snapshot + contract drift
    │
    ├── GET /overview ─────────────────────────► Read the saved snapshot
    │
    ├── GET /settings ───────────────────────────► Suite defaults + per-product overrides
    │
    ├── PUT /settings ───────────────────────────► Save suite settings + product overrides
    │
    ├── POST /products/:slug/provision-service-token ──► Provision O(1) product service token
    │                                              │
    │                                              ├── Fetch product /auth/status
    │                                              ├── POST /auth/generate-service-token or /rotate
    │                                              └── Persist returned token (encrypted if key set)
    │
    ├── POST /products/:slug/actions/:action_id ──► Dispatch advertised product action
    │                                              │
    │                                              ├── Fetch product /capabilities
    │                                              ├── Verify action exists + not destructive
    │                                              ├── Check service-token scopes match requirements
    │                                              ├── Queue exact approval when required
    │                                              └── Proxy HTTP request only when authorized
    │
    ├── GET /approvals ──────────────────────────► Durable approval inbox + audit history
    │
    └── GET /setup/first-stack ───────────────────► First-stack readiness
                                                   │
                                                   ├── Detect patchhive-launcher availability
                                                   ├── Check Docker + docker-compose
                                                   ├── Probe product ports and compose state
                                                   └── Report credential requirements
```

---

## Inputs

| Input | Source | Description |
|-------|--------|-------------|
| Suite settings | `PUT /settings` body | Operator label, mission, default topics/languages, repo allow/denylist, opt-out notes, preferred launch product |
| Product overrides | `PUT /settings` body | Per-product frontend URL, API URL, service token, legacy API key, enabled flag |
| Operator API key | `POST /auth/login` body | Bootstrap or verify operator identity |
| Service token | `POST /products/:slug/provision-service-token` body | One-time operator key or suite bootstrap secret for token provisioning |
| Launcher status | `patchhive-launcher` API (`PATCHHIVE_LAUNCHER_URL`) | Docker availability, compose state, port status for first-stack products |
| Product health data | Each product's `/health`, `/startup/checks`, `/capabilities`, `/runs`, `/runs/:id` | Polled by HiveCore on behalf of the operator |

---

## Outputs

| Output | Shape | Description |
|--------|-------|-------------|
| Overview response | `OverviewResponse` | All runtime products with health, capabilities, contract checks, recent runs, and aggregated summary |
| Settings response | `SettingsResponse` | Suite settings + all products with default/override URLs, auth mode, enabled state |
| Product runs snapshot | `ProductRunsSnapshotResponse` | A product's run list captured by the background poller and served from durable materialized state |
| Product run detail | `ProductRunDetailResponse` | A single run's detail fetched through the product's `/runs/:id` contract |
| Action event | `ProductActionEvent` | Record of a dispatched product action with request/response payloads |
| Approval record | `ApprovalRecord` | Exact dispatch subject, normalized input, tagged lifecycle, and audit history |
| Work item | `WorkItem` | Deduplicated proposal identity, intended dispatch, origin, and explicit durable lifecycle |
| First-stack setup status | `FirstStackSetupResponse` | Launcher status, typed bootstrap authority (`ready`, `not_configured`, `invalid`, `unknown`), per-product credentials, pairing readiness, smoke run history, fleet launch jobs |
| Contract drift report | `Vec<ProductContractCheck>` | Per-endpoint pass/fail/lock with error messages across health, startup, capabilities, runs, and run detail |

---

## Safety Boundary

- HiveCore is a **control plane**, not a replacement runtime for products. It does not read private product databases, bypass product auth, or dispatch destructive actions.
- **Action dispatch is capability-driven:** only actions advertised by the product's `/capabilities` endpoint can be dispatched. Destructive actions are blocked server-side.
- **Approvals are exact and single-use:** approval-gated or PR-opening actions create a pending record instead of dispatching. Product, action, input, origin, target/run context, effect, and scopes are fingerprinted; grants are atomically claimed before one remote attempt.
- **Suite-run evidence stays truthful:** a pending approval makes the run `awaiting_approval`; consuming it reconciles that exact step to the action event without silently resuming later steps that were skipped when the run halted.
- **The work ledger is executable and leased:** normalized kind, repository, and subject identity produce one stable fingerprint across discovering products. A background worker claims admitted work transactionally and advances it through dispatch, exact approval, shipment, completion, blocking, and failure; unsupported stored states are `unknown`.
- **Finding ingestion is exact and retry-safe:** product/run/finding source IDs create durable receipts. Exact retries are idempotent, changed evidence under an existing source conflicts, and independent rediscoveries converge on one work item without losing source evidence.
- **A job shows what became of it, not that the product answered:** an action event is `dispatched` when the product did it or found nothing to do, `refused` when it decided not to, `failed` when it tried and did not manage, and `uncertain` when the answer was cut off or makes no sense. A work item follows: refused work is blocked, and goes back in the queue if the product says that later may be better. Work on an issue that has been closed is abandoned. A product that was busy costs nothing. Uncertain work keeps its estimated cost and is never sent again by itself.
- **A restart or a lost answer hides nothing:** every action is saved before it is sent, and carries its id to the product in `X-PatchHive-Operation-Id`. After a restart, an action that was on its way is `uncertain`. HiveCore then asks RepoReaper every 10 seconds how it ended, at `GET /runs/by-operation/{id}`, and settles the action, its approval, its work and its suite run. Until then the work is `dispatched` without a run. A run that RepoReaper never started is refused after 10 minutes, and goes back in the queue. After 8 days without an answer, the work fails.
- **One pull request, one slot, one outcome:** only HiveCore frees the slot of a closed or merged pull request, and it saves the outcome, the work and the lesson for FailGuard in the same transaction. A lesson that FailGuard could not take is sent again, up to 20 times.
- **An approval is for one issue:** work on `issue:7` tells RepoReaper to work on issue 7 and no other.
- **A run has a hard limit on AI spending:** a mandate's `run_cost_limit_cents` (default 100) is reserved in the daily budgets of the mandate and the suite before a run starts, and RepoReaper gets it as `cost_budget_usd`. The limit of a run is never more than the budget of the day, and a run that does not fit in what is left of the day waits. Work that goes on at the same time has its own reservation. A run whose cost is not known, because it was interrupted or its reservation expired, counts as its whole limit. An approval carries the limit it was given. Zero sets no hard limit: an estimate of 100 cents is reserved, and the run can exceed it. Work that an operator sends to a product without a work item reserves nothing.
- **Mandates are standing intent, not runs:** canonical SQLite records preserve requested autonomy, bounded discovery scope, budgets, politeness, lifecycle, and revision. Durable smoke tiers automatically demote requested autonomy to the highest earned level.
- **Conductor ticks are durable, single-writer, and capacity-aware:** operator and background ticks claim a SQLite lease, consider a bounded active-mandate set, dispatch admitted SignalHive discovery, ingest concrete receipts, and feed RepoReaper work to the leased executor. PR headroom, GitHub rate, spend, sandbox, owner-politeness, pause, and reputation evidence defer or fail closed when unavailable or exhausted.
- **Release handoff is enforced:** RepoReaper requires an explicit `safe` review, from TrustGate or from its built-in copy of the same engine, in its sole PR-publication path. Missing, failed, malformed, warning, or blocking evidence prevents publication.
- **Pausing new work is durable, and is not an emergency stop:** suite, product, mandate, and repository targets block new dispatches and new pull request slots immediately, while in-flight work reports a drain state. A pause does not cancel a running job, does not stop a run that someone starts on a specialist's own page, and does not undo anything already published. The [emergency stop](#emergency-stop) is separate, and the suite cannot be resumed while it is on.
- **A work item shows its history:** its page lists approvals, dispatches, the pull request, maintainer messages and the outcome in order, and each attempt with its policy and TrustGate decision, matched lessons and AI cost. The attempts are read live from the receiving product, for the newest 10 runs. A product that does not answer is named. AI cost that was never reported stays unknown. Nothing checks later whether a merged change was reverted, and the page says so.
- **One search finds records:** Ctrl K also searches work items, repositories, runs, pull requests and open incidents, and opens the exact page of each. It reads the ledger and asks each enabled specialist for its runs. A specialist lists only its newest runs, so an older run is found by its full id. The window names every specialist whose runs could not be searched. A specialist that runs alone searches only its own records, on its own page.
- **The dependency map is declared, and handoffs are observed:** the map in `frontend/src/lib/hive-extra.ts` says what each product needs, and what happens when the other does not answer or is not connected. Change it together with the code it describes. Observed handoffs come from the work ledger alone: delivered, failed and active work, with the last delivery.
- **Service-token scoping:** dispatch checks that the saved service token's scopes cover the action's `required_scopes`. Legacy tokens limited to `runs:read` are rejected for action dispatch.
- **Self-actions blocked:** HiveCore refuses to dispatch actions to itself — native HiveCore routes handle HiveCore operations.
- **Disabled products are skipped:** HiveCore does not poll, fetch runs, or dispatch actions for disabled products.
- **Run detail path sanitized:** run IDs containing `/`, `?`, `#`, `{`, `}` are rejected before being placed into product path templates.
- **Partial failures are non-fatal and explicit:** If a product is offline or an
  endpoint cannot be read, HiveCore continues polling the fleet and tags the affected
  observation as `failed`, `not_observed`, or `not_applicable`. It does not synthesize
  zero counts or empty collections for unavailable evidence.

Controls (`/control/#controls`) manages operator exclusions, trusted repositories,
per-product PR limits, the suite-wide PR ceiling, and active reservation
recovery. RepoReaper enforces these decisions at its sole publication path. The
Registry-backed verified public owner opt-out feed is synchronized into the same
canonical policy store; see
[HiveCore repository safety and PR budgets](../hivecore-repository-safety-and-pr-budgets.md).

---

## API Endpoints

| Method | Path | Auth | Description |
|--------|------|------|-------------|
| `GET` | `/capabilities` | Public | Advertises HiveCore's capabilities to other PatchHive products |
| `GET` | `/health` | Public | Service health, DB status, auth state, config errors, product override count |
| `GET` | `/startup/checks` | Public | Logged startup validation results |
| `GET` | `/auth/status` | Public | Whether auth is configured and enabled |
| `POST` | `/auth/login` | Public | Verify an API key |
| `POST` | `/auth/generate-key` | Localhost only | Generate first API key (one-shot) |
| `POST` | `/auth/generate-service-token` | Operator API key or suite bootstrap secret; same machine while no key exists | Generate first service token for machine callers |
| `POST` | `/auth/rotate-service-token` | Operator API key or suite bootstrap secret; same machine while no key exists | Rotate existing service token |
| `GET` | `/overview` | Operator API key | Full suite overview with all runtime products, health, summary |
| `GET` | `/products` | Operator API key | All runtime products as a flat list |
| `GET` | `/settings` | Operator API key | Suite settings and product overrides |
| `PUT` | `/settings` | Operator API key | Save suite settings and product overrides |
| `GET` / `PUT` | `/repository-policies` | Operator API key | List or replace operator trust and exclusion policy |
| `POST` | `/repository-policy/check` | API key / Service token | Return a typed allow/block decision for a repository operation |
| `GET` / `PUT` | `/pr-budgets` | Operator API key | Read usage or configure product and suite PR ceilings |
| `POST` | `/pr-budgets/reservations` | API key / Service token | Atomically enforce owner politeness and reserve product/suite PR capacity |
| `POST` | `/pr-budgets/reservations/:id/publishing` | API key / Service token | Mark a reservation as being published |
| `POST` | `/pr-budgets/reservations/:id/commit` | API key / Service token | Attach a created GitHub PR to a reservation |
| `POST` | `/pr-budgets/reservations/:id/release` | API key / Service token | Manually release active capacity |
| `GET` | `/products/:slug/runs` | Operator API key | Read a product's newest runs from the last snapshot |
| `GET` | `/products/:slug/runs/:id` | Operator API key | Fetch a single run detail through the product's `/runs/:id` contract |
| `POST` | `/products/:slug/provision-service-token` | Operator API key | Provision or rotate a product's service token server-side |
| `POST` | `/products/:slug/actions/:action_id` | Operator API key | Dispatch an advertised product action |
| `GET` | `/approvals` | Operator API key | List durable exact-dispatch approvals and audit history |
| `POST` | `/approvals/:id/grant` | Operator API key | Grant one exact dispatch until its recorded expiry |
| `POST` | `/approvals/:id/deny` | Operator API key | Deny a pending dispatch with a reason |
| `POST` | `/approvals/:id/revoke` | Operator API key | Revoke a pending or granted dispatch with a reason |
| `POST` | `/approvals/:id/dispatch` | Operator API key | Atomically claim and dispatch the stored exact input once |
| `GET` / `POST` | `/mandates` | Operator API key | List durable standing intent with its AI spending today (UTC), or create it |
| `GET` / `PUT` | `/mandates/:id` | Operator API key | Read or revision-check an exact mandate update |
| `POST` | `/mandates/:id/activate` | Operator API key | Reactivate a paused mandate |
| `POST` | `/mandates/:id/pause` | Operator API key | Pause an active mandate with a reason |
| `POST` | `/mandates/:id/archive` | Operator API key | Archive a mandate terminally with a reason |
| `GET` / `POST` | `/conductor/ticks` | Operator API key | Read tick history or run one resource-gated discovery and handoff tick |
| `GET` | `/search?q=` | Operator API key | Find work items, repositories, runs, pull requests and open incidents that hold every word |
| `GET` | `/work-items` | Operator API key | List concrete deduplicated repository work |
| `POST` | `/work-items/proposals` | Operator API key | Record one concrete proposal without dispatching it |
| `GET` | `/work-items/findings` | Operator API key | Read the durable product-finding receipts of the listed work items |
| `POST` | `/work-items/findings` | Operator API key / Service token | Atomically ingest up to 100 concrete product findings |
| `GET` | `/work-items/:id` | Operator API key | Read one work item with its finding receipts |
| `GET` | `/work-items/:id/history` | Operator API key | Read the saved steps of one work item, its AI cost and what the receiving product did in each run |
| `GET` | `/engagements` | Operator API key | Read signed maintainer-message receipts and decisions |
| `POST` | `/engagements/artifacts` | API key / Service token | Register exact product ownership of a GitHub artifact |
| `GET` | `/engagements/:id` | Operator API key | Read one engagement and its audit events |
| `POST` | `/engagements/:id/decision` | Operator API key | Record no-response/pause/resolution or propose an exact reply/follow-up |
| `POST` | `/webhooks/github/engagements` | Public, signed | Ingest supported GitHub maintainer-message deliveries |
| `GET` | `/home` | Operator API key | One small answer for the front page and the sidebar: product status, counts, the jobs that run at that moment, waiting approvals, recent runs, the suite pause and the emergency stop. A dispatch whose run is known is left out, so that work is counted once. A part that could not be read is null |
| `GET` | `/events` | Operator API key | Read the unified durable work, dispatch, and outcome ledger |
| `GET` | `/blast-radius/:slug` | Operator API key | Read the handoffs of one product from the work ledger. `by_state` counts each work item in exactly one state, so it adds up to `work_items` |
| `GET` | `/governance` | Operator API key | Read topology, pause, smoke, resource, rate, and reputation evidence, and the most that automatic work may do right now (`earned_autonomy`) |
| `PUT` | `/governance/resources` | Operator API key | Save suite resource admission limits |
| `POST` | `/governance/pause` | Operator API key | Create or update durable suite/product/mandate/repository pause authority |
| `POST` | `/governance/resume` | Operator API key | Resume one exact paused target. The suite answers 409 `emergency_stop_on` while the emergency stop is on |
| `GET` | `/governance/emergency-stop` | Operator API key | The newest emergency stop: what each product confirmed, its operations, and the publications that were under way |
| `POST` | `/governance/emergency-stop` | Operator API key | Start the emergency stop, with an optional `reason`. While one is on, this asks the products again |
| `POST` | `/governance/emergency-stop/end` | Operator API key | End the stop with this `id`. New work stays paused |
| `GET` | `/actions/recent` | Operator API key | Recent 30 action events |
| `GET` | `/runs` | API key / Service token | HiveCore's own action events as contract-compatible run summaries |
| `GET` | `/runs/:id` | API key / Service token | Single action event detail |
| `GET` | `/setup/first-stack` | Operator API key | First-stack setup status from patchhive-launcher |
| `POST` | `/setup/first-stack/start` | Operator API key | Start the first stack through launcher |
| `POST` | `/setup/first-stack/pair` | Operator API key | Auto-detect and pair with already-running products |
| `POST` | `/setup/first-stack/smoke` | Operator API key | Run all first-stack smoke tiers |
| `POST` | `/setup/smoke/:tier` | Operator API key | Run a specific smoke tier by name |
| `POST` | `/setup/first-stack/stop` | Operator API key | Stop and remove first-stack containers |
| `POST` | `/setup/fleet/start-ready` | Operator API key | Start products that are ready to launch |
| `POST` | `/setup/fleet/start-all` | Operator API key | Start every enabled product; the ones that are not ready are recorded as blocked |
| `POST` | `/setup/products/:slug/start` | Operator API key | Start a specific product |
| `POST` | `/setup/products/:slug/stop` | Operator API key | Stop a specific product |
| `POST` | `/setup/products/:slug/restart` | Operator API key | Restart a specific product |
| `GET` | `/setup/products/:slug/logs` | Operator API key | Fetch logs for a setup product |
| `POST` | `/setup/products/:slug/env` | Operator API key | Save environment variables for a setup product |
| `POST` | `/setup/credentials/github/validate` | Operator API key | Validate a GitHub token against the GitHub API |
| `GET` / `POST` | `/suite-runs` | Operator API key | Read or execute guarded ordered suite runs |
| `GET` | `/suite-runs/:id` | Operator API key | Read one suite run |
| `POST` | `/pipelines/execute` | Operator API key | Parse and execute a declarative TOML pipeline with result gates |
| `GET` | `/products/:slug/probes` | Operator API key | Health-probe history of one product |
| `POST` | `/products/:slug/runbook` | Operator API key | Run the read-only diagnosis of one product |
| `GET` | `/runbooks` | Operator API key | Recorded diagnoses |
| `POST` | `/ask` | Operator API key | Answer a question about the suite, as plain text |
| `POST` | `/incidents/summarize` | Operator API key | Draft an incident summary |
| `POST` | `/runs/explain` | Operator API key | Draft an explanation of a failed run |

The start, stop, restart and logs routes under `/setup` control products that run in
containers of their own. When HiveCore runs inside patchhive-backend, `start`, `start-ready`
and `start-all` change nothing, and stop, restart, per-product start and logs answer 409
`per_product_launcher_retired`. There, `PATCHHIVE_PRODUCTS` decides what runs after a restart.

### Auth

- **API key authentication** is required. Set `HIVE_CORE_API_KEY_HASH` or, inside Tendwright, `PATCHHIVE_SUITE_API_KEY_HASH`. While neither exists, protected routes refuse the operator: with 503 when HiveCore runs alone, and with 401 inside patchhive-backend.
- **Service token auth** for HiveCore machine-to-machine calls. Enabled by setting `HIVE_CORE_SERVICE_TOKEN_HASH`.
- Public paths (no auth required): `/health`, `/auth/*`, `/capabilities`, `/startup/checks`, and `/webhooks/github/engagements`, which checks GitHub's signature.
- A service token reads only `GET /runs` and `GET /runs/:id`, and writes only to the paths that products need: policy checks, pull request budgets, findings and engagement records. Settings, suite runs and everything else need the operator key.
- Key generation limited to localhost bootstrap by default. Set `PATCHHIVE_ALLOW_REMOTE_BOOTSTRAP=true` to allow remote key generation.
- Requests authenticate with the `X-API-Key` or `X-PatchHive-Service-Token` header. Inside Tendwright, a signed-in browser uses its session cookie instead.

### Error Responses

Errors from HiveCore's own routes use the `ApiEnvelope` format below. Authentication and
rate-limit errors are plain JSON with an `error` string, a failed login has no body, and
`/ask` answers in plain text.

```json
{
  "status": "error",
  "data": null,
  "error": {
    "code": "unknown_product",
    "message": "Unknown product.",
    "retryable": false,
    "details": {}
  },
  "meta": {
    "product": "hive-core",
    "version": "0.1.0",
    "request_id": "req_…",
    "timestamp": "2026-06-28T12:00:00Z"
  }
}
```

The codes in this table are the common ones, not all of them.

| Status | Error Codes | Meaning |
|--------|-------------|---------|
| 400 | `unsupported_action`, `product_unconfigured`, `product_service_token_missing`, `invalid_action_path`, `invalid_action_url`, `invalid_action_method`, `invalid_run_id`, `invalid_run_detail_url`, `operator_api_key_required`, `invalid_request`, `unsupported_product`, `service_token_provision_rejected` | Invalid request body, missing configuration, malformed parameters, or a product that refused to make a token |
| 401 | — | Missing or invalid API key / service token |
| 403 | `destructive_action_blocked`, `service_token_expired`, `service_token_rotation_required`, `service_token_scope_missing`, `legacy_api_key_unscoped` | Action blocked by policy or insufficient service-token scopes |
| 404 | `unknown_product`, `run_not_found`, `unknown_action` | Resource not found |
| 409 | `product_disabled`, `run_detail_unsupported`, `service_auth_unsupported`, `safety_contract_mismatch`, `per_product_launcher_retired`, `approval_not_granted`, `approval_already_claimed`, `emergency_stop_on` | Product disabled or missing a capability, or the state does not allow it |
| 423 | `dispatch_paused`, `suite_run_paused` | A pause covers this work |
| 429 | `work_resource_admission_denied`, `rate_limited` | A GitHub, AI or sandbox limit is reached, or the client sent too many requests |
| 500 | `internal_error` | Unexpected server error during persistence |
| 502 | `capabilities_unavailable`, `auth_status_unavailable`, `service_token_provision_failed`, `service_token_provision_rejected`, `service_token_missing` | Upstream product API unreachable or returned an error |
| 503 | `pause_authority_unavailable`, `product_settings_unavailable`, `product_safety_unavailable`, `action_save_failed`, or none | HiveCore runs alone and has no key or service token yet, someone tried to log in before there was a key, or HiveCore could not read or save what it needs before a dispatch |

---

## Configuration

| Variable | Default | Description |
|----------|---------|-------------|
| `HIVE_CORE_PORT` | `8100` | Backend HTTP port when HiveCore runs alone |
| `HIVE_CORE_DB_PATH` | `hive-core.db` | SQLite database file path when HiveCore runs alone. `PATCHHIVE_DB_PATH` wins over it |
| `PATCHHIVE_DB_PATH` | — | Shared suite database |
| `HIVE_CORE_DB_POOL_SIZE` | `4`, or `PATCHHIVE_DB_POOL_SIZE` | SQLite connection pool size |
| `HIVE_CORE_API_KEY_HASH` | — | SHA-256 hash, in hex, of HiveCore's own operator key. Inside Tendwright use `PATCHHIVE_SUITE_API_KEY_HASH` |
| `PATCHHIVE_SUITE_API_KEY_HASH` | — | SHA-256 hash, in hex, of Tendwright's one operator key, which opens every product. Read by patchhive-backend |
| `HIVE_CORE_GITHUB_WEBHOOK_SECRET` | — | HMAC secret for maintainer-engagement GitHub deliveries; `PATCHHIVE_GITHUB_WEBHOOK_SECRET` is the suite compatibility name |
| `PATCHHIVE_GITHUB_BOT_LOGIN` | `BOT_GITHUB_USER` | GitHub identity whose own messages must not re-enter the engagement loop |
| `HIVE_CORE_SERVICE_TOKEN_HASH` | — | SHA-256 hash, in hex, of the HiveCore service token (optional) |
| `HIVECORE_ENCRYPTION_KEY` | — | Encrypts saved downstream product service tokens and generated suite bootstrap authority at rest. Auto-migrates existing plaintext token rows on boot; keep this key stable |
| `PATCHHIVE_LAUNCHER_URL` | `http://localhost:8210` | Base URL for the local `patchhive-launcher` service that controls Docker start/stop |
| `PATCHHIVE_LAUNCHER_API_KEY` | — | Key that HiveCore sends to `patchhive-launcher` |
| `PATCHHIVE_SUITE_BOOTSTRAP_SECRET` | — | Optional externally managed bootstrap authority for automatic service-token provisioning/rotation. When absent, HiveCore generates and encrypts durable authority only if `HIVECORE_ENCRYPTION_KEY` is valid |
| `PATCHHIVE_ALLOW_REMOTE_BOOTSTRAP` | — | Set to `true` to allow API key generation from non-localhost clients. Anyone who can reach the port can then make the first key. The Tendwright image uses a setup code from its log instead |
| `PATCHHIVE_GITHUB_TOKEN_RO` | — | Suite-wide classic PAT for GitHub reads: pull request outcomes, which free their slots, and the rate limit that gates new work. Use `public_repo` for public repositories or `repo` for private repositories |
| `PATCHHIVE_AI_URL` | — | OpenAI-compatible gateway for incident and run-failure drafts and for `/ask`. Suite-wide; prefer this over a raw provider endpoint |
| `PATCHHIVE_AI_API_KEY` | — | Bearer for a `PATCHHIVE_AI_URL` on another machine. Used only when `PATCHHIVE_AI_GATEWAY_API_KEY` is unset |
| `PATCHHIVE_AI_GATEWAY_API_KEY` | — | Bearer for PatchHive's own gateway. Required when `PATCHHIVE_AI_URL` is a loopback address. `npm run configure:ai-local` writes the URL and this key |
| `OPENAI_BASE_URL` / `OPENAI_API_KEY` | — | Used when `PATCHHIVE_AI_URL` is unset. The URL needs the key |
| `HIVE_CORE_AI_MODEL` | `gpt-4o-mini` | Model name sent to the gateway for narrative drafts and `/ask` |
| `HIVE_CORE_DISPATCH_TIMEOUT_SECS` | `600` | How long HiveCore waits for a dispatched product action. Clamped to 5–3600. Separate from the short polling timeout used for health and status |
| `HIVE_CORE_SNAPSHOT_INTERVAL_SECONDS` | `30` | Background suite snapshot interval, clamped to 5–300 seconds. Ordinary reads use durable snapshots instead of probing products inline |
| `HIVE_CORE_PR_RECONCILE_INTERVAL_SECONDS` | `300` | GitHub lifecycle reconciliation interval for committed PR reservations, clamped to 30–3600 seconds |
| `HIVE_CORE_FLEET_JOB_LEASE_SECONDS` | `300` | Durable fleet-launch lease renewed before each host-control phase, clamped to 60–3600 seconds |
| `PATCHHIVE_OPT_OUT_LIST` | — | Set to `off` to stop reading the public opt-out list. Opt-outs already read still count. RepoReaper then writes only to repositories that its GitHub account administers. Shown as a warning in the startup checks |
| `PATCHHIVE_OPT_OUT_FEED_URL` | the PatchHive registry | Read the list from this address instead |
| `PATCHHIVE_OPT_OUT_SYNC_KEY` | — | Sent only to `PATCHHIVE_OPT_OUT_FEED_URL`, for a registry's keyed feed |
| `HIVE_CORE_OPT_OUT_SYNC_INTERVAL_SECONDS` | `300` | How often any product reads the list, clamped to 30–3600 seconds |
| `HIVECORE_APPROVAL_TTL_HOURS` | `24` | Pending/granted exact-dispatch approval lifetime. Clamped to 1–168 hours |
| `HIVE_CORE_CONDUCTOR_INTERVAL_SECS` | `300` | Time between background conductor ticks, clamped to 30–86400 |
| `HIVE_CORE_CONDUCTOR_LEASE_SECS` | `60` | How long one tick holds the single-writer lease, clamped to 30–600 |
| `HIVE_CORE_CONDUCTOR_MAX_MANDATES_PER_TICK` | `10` | Active mandates considered per tick, clamped to 1–25 |
| `HIVECORE_COMMITTED_PR_LEASE_DAYS` | `30` | After this long without news from GitHub, a pull request's slot is freed. Clamped to 1–365 |
| `PATCHHIVE_BIND_ADDR` | `0.0.0.0` alone, `127.0.0.1:8100` in patchhive-backend | Address to listen on |
| `PATCHHIVE_CORS_ORIGINS` | — | Browser origins to allow besides the local development pages, comma-separated |
| `PATCHHIVE_RATE_LIMIT_MAX` / `PATCHHIVE_RATE_LIMIT_SENSITIVE_MAX` | `300` / `30` | Requests per client in each window |
| `PATCHHIVE_RATE_LIMIT_WINDOW_SECS` | `60` | Length of that window |
| `PATCHHIVE_ENV_FILE` | The repository root's `.env` | Settings file to read and to save to |
| `RUST_LOG` | `info` | Logging level |

HiveCore times every `/health` probe and retains a bounded ring of samples per product
(`GET /products/:slug/probes`, 240 samples, pruned on write). Latency history, the
latency figure on a product card, and uptime are all computed from those same rows, so
the sparkline and the percentage beside it cannot disagree.

Failed probes are recorded with `healthy = false`. Uptime is the share of retained
probes that succeeded, so dropping failures would make every product look perfect;
latency percentiles use successful probes only, because a timeout is not a round trip
and mixing them reports a product as slow when it was actually down. Every figure is
absent rather than zero when nothing has been observed — "no data" and "zero" are
different claims.

Probe-history reads fail as API errors when SQLite cannot be queried. A successful
empty response means the history was observed and contains no samples; the cockpit
renders that separately from a failed read and uses `null`/“—” for unavailable latency
and uptime.

Product runbooks (`POST /products/:slug/runbook`, `GET /runbooks`) are a recorded
read-only diagnostic pass over one product: reachability, startup checks, contract
conformance, service-token posture, and recent run outcomes. Every step reports what
HiveCore actually observed, with the evidence attached.

There is deliberately no step for restarting a worker, rotating a token, or failing
over a feed. Those are host operations belonging to `patchhive-launcher`, and a control
plane that claims to have performed them has corrupted the record an operator would
consult to find out what was actually done. If a step could change a product it belongs
in dispatch or a suite run, where approval, scope and credential guards already live —
a diagnostic panel must not become a side door around them. Unreachability halts the
pass rather than cascading into four more failures that all mean "it is not running".

`POST /ask` answers a natural-language question about suite state, streamed as plain
text. The grounding is assembled server-side from product runtime status, measured probe
latency and uptime, contract drift, and recent run outcomes — the browser sends a question
and nothing else, because a model reasoning carefully over invented inputs produces
confident, well-argued, wrong answers. Context is bounded (recent runs capped per product)
because an unbounded one is both a cost and an accuracy problem. The answer describes
state and authorises nothing.

HiveCore uses two HTTP clients. Polling (health, startup checks, capabilities, auth
status) keeps a 4-second ceiling — a product that cannot answer "are you alive" quickly
is not alive for dashboard purposes. Dispatch uses `HIVE_CORE_DISPATCH_TIMEOUT_SECS`,
because a product run is real work: SignalHive scans GitHub, RefactorScout walks a
repository. Erring long is deliberate — waiting too long costs a slow row, waiting too
little records a completed product run as a failure, and that is worse because the work
happened and the evidence says it did not. A timeout is reported as a timeout, naming
the variable, rather than as a bare transport error that reads like an unreachable
product.

The narrative endpoints (`POST /incidents/summarize`, `POST /runs/explain`) draft text
for an operator to edit and accept. They dispatch nothing, write to no product, and
reach no repository. With no gateway configured they return `ai_unavailable` naming the
missing variable rather than degrading to a canned answer. Grounding comes only from the
caller's payload, so a draft cannot assert anything the page did not already show.

Generate `HIVECORE_ENCRYPTION_KEY` with `openssl rand -hex 32` and keep it stable. Startup checks
reject short values and obvious placeholders; retain the same key across
restarts so existing encrypted service tokens remain readable.

To reuse the same password across SignalHive, TrustGate, RepoReaper, and HiveCore, run `./scripts/set-suite-api-key.sh --stack first` from the monorepo root before starting the stack. For every PatchHive product, run `./scripts/set-suite-api-key.sh`.

---

## Technical Architecture

### Service Layout

```
products/hive-core/
├── backend/
│   └── src/
│       ├── main.rs                  ── Starts the standalone program
│       ├── lib.rs                   ── Router, auth rules, background loops
│       ├── bootstrap_authority.rs   ── Suite bootstrap secret, from the environment or encrypted in SQLite
│       ├── conductor.rs             ── Mandates, work proposals, conductor ticks
│       ├── engagements.rs           ── Maintainer messages from GitHub, and decisions on them
│       ├── pr_reconciliation.rs     ── Asks GitHub about committed pull requests
│       ├── verdict.rs               ── What an action's answer means
│       ├── work_engine.rs           ── Leased worker for admitted work
│       ├── models.rs                ── Request/response types (ApiEnvelope, SuiteSettings,
│                                      ProductOverride, OverviewResponse, SettingsResponse,
│                                      ProductRunsSnapshotResponse, ProductRunDetailResponse,
│                                      FirstStackSetupResponse, ProductActionEvent, …)
│       ├── db.rs                    ── SQLite persistence (suite settings, product overrides,
│                                      action events, service token storage stats, health check)
│       ├── db/                      ── fleet_launch, operations, pr_outcomes, suite_runs
│       ├── pipeline.rs              ── Module exports
│       ├── pipeline/
│       │   ├── routes.rs            ── All route handler wrappers delegating to sub-modules
│       │   ├── types.rs             ── Shared helpers: api_error, ProductStoredAuth,
│       │                              ProductAuthStatusBody, ProductProbeSnapshot,
│       │                              contract_check helpers, URL resolution
│       │   ├── overview.rs          ── Overview, products, product_runs, product_run_detail:
│       │                              builds runtime products by polling each product's contract
│       │                              endpoints, summarizes contract drift
│       │   ├── settings.rs          ── GET/PUT /settings: suite settings + product overrides
│       │   ├── dispatch.rs          ── Action dispatch: recent_actions, dispatch_product_action,
│       │                              service-token scope verification, path template filling
│       │   ├── provision.rs         ── Service token provisioning: contacts product auth endpoints,
│       │                              persists returned token, encrypts if key configured
│       │   ├── setup.rs             ── First-stack setup: launcher status, start/stop/restart
│       │                              products, fleet launch jobs, product env management,
│       │                              GitHub token validation
│       │   ├── smoke.rs             ── Smoke test tiers for first-stack verification
│       │   └── (also)               ── ai, approvals, ask, governance, home, mandates, operations,
│       │                              policy, runbook, suite_runs, work_ledger
│       ├── startup.rs               ── Config validation checks, check caching, level summarization
│       └── state.rs                 ── AppState (short-poll and long-dispatch HTTP clients),
│                                      Canonical registry manifest snapshot (12 products)
├── frontend/                        ── Front page and the other sections (React/Vite)
├── docker-compose.yml               ── HiveCore's API alone
├── .env.example                     ── Configuration template
└── README.md                        ── Product README
```

### Dependencies

- **Axum** — HTTP server and routing
- **patchhive-product-core** — Auth macros, SQLite pool, startup checks, rate limiting, CORS, contract types
- **reqwest** — HTTP client for polling product APIs and dispatching actions
- **patchhive-github-data** — GitHub reads
- **rusqlite** — SQLite driver
- **toml** — Product manifests and pipelines
- **futures-util** — Parallel polling and streamed answers
- **serde / serde_json** — Serialization
- **chrono** — Timestamp handling
- **uuid** — Event IDs
- **tokio** — Async runtime
- **tracing** — Structured logging

### Data Flow

```
                       ┌──────────────┐
                       │   SQLite DB  │
                       │  hive-core   │
                       │  .db         │
                       └──┬───────────┘
                          │
                     ┌────▼─────┐
                     │  db.rs   │
                     │ (CRUD)   │
                     └────┬─────┘
                          │
            ┌─────────────┼──────────────┐
            │             │              │
       ┌────▼───┐   ┌────▼───┐     ┌────▼───┐
       │overview│   │settings│     │dispatch│
       │.rs     │   │.rs     │     │.rs     │
       └───┬────┘   └────────┘     └───┬────┘
           │                           │
           │ HTTP reqwest              │ HTTP reqwest
           ▼                           ▼
    ┌──────────────┐           ┌──────────────┐
    │ Product APIs │           │ Product APIs │
    │ /health      │           │ /capabilities│
    │ /startup     │           │ action paths │
    │ /capabilities│           └──────────────┘
    │ /runs        │
    └──────────────┘
```

HiveCore stores:
- **Suite settings** — operator label, mission, default topics/languages, repo allow/denylist, notes
- **Product overrides** — per-product frontend URL, API URL, service token, legacy API key, enabled state, notes
- **Action events** — history of dispatched product actions with request/response payloads, timestamps, remote status codes

It also stores health probes and the newest runs of each product, repository policy, pull request budgets and slots, approvals, work items and findings, mandates and conductor ticks, suite runs, runbook results, maintainer messages, pauses, and resource limits. The detail of a single run is fetched live from the product.

### Product Catalog

HiveCore ships with 12 built-in product definitions with localhost defaults:

| Product | Frontend | API |
|---------|----------|-----|
| RepoReaper | `http://localhost:5173` | `http://localhost:8000` |
| SignalHive | `http://localhost:5174` | `http://localhost:8010` |
| TrustGate | `http://localhost:5175` | `http://localhost:8020` |
| RepoMemory | `http://localhost:5176` | `http://localhost:8030` |
| ReviewBee | `http://localhost:5177` | `http://localhost:8040` |
| MergeKeeper | `http://localhost:5178` | `http://localhost:8050` |
| FlakeSting | `http://localhost:5179` | `http://localhost:8060` |
| DepTriage | `http://localhost:5180` | `http://localhost:8070` |
| VulnTriage | `http://localhost:5181` | `http://localhost:8110` |
| RefactorScout | `http://localhost:5182` | `http://localhost:8090` |
| HiveCore | `http://localhost:5183` | `http://localhost:8100` |
| ReleaseSentry | `http://localhost:5184` | `http://localhost:8120` |

Inside patchhive-backend these API addresses are not used: each product is at `/api/products/<slug>` of that server. In the Tendwright image, its page is at `/apps/<slug>/`.

Change a product's addresses in the **Products** list under Controls (`/control/#controls`). Overrides persist in SQLite.

---

## Monitoring

### Health Endpoint (`GET /health`)

```json
{
  "status": "ok",
  "version": "0.1.0",
  "product": "HiveCore by PatchHive",
  "auth_enabled": true,
  "config_errors": 0,
  "db_ok": true,
  "db_path": "hive-core.db",
  "product_override_count": 12,
  "repository_policy_count": 0,
  "suite_pr_limit": 10,
  "mode": "control-plane"
}
```

| Field | Meaning |
|-------|---------|
| `status` | `ok` if no config errors and DB is healthy; `degraded` otherwise |
| `config_errors` | Count of error-level startup checks |
| `db_ok` | Whether SQLite health check passed |
| `product_override_count` | Number of persisted product overrides in the database |
| `repository_policy_count` | Number of repository policies, or null when they cannot be read |
| `suite_pr_limit` | Suite-wide pull request ceiling, or null when it cannot be read |
| `auth_enabled` | Whether HiveCore's own key or Tendwright's is configured |
| `mode` | Always `"control-plane"` |

### Key Metrics

| Metric | Source | What it tells you |
|--------|--------|-------------------|
| `config_errors` | Startup checks | Count of startup errors, for example saved tokens that `HIVECORE_ENCRYPTION_KEY` cannot decrypt, or a webhook secret without a bot login |
| `db_ok` | SQLite | Whether the database is reachable |
| `product_override_count` | DB | Number of persisted product overrides (0 = using built-in defaults only) |
| Token storage | `/startup/checks` text | Whether saved service tokens are encrypted, and how many |
| `auth_enabled` | Config | Whether operator API key auth is active |
| `contract_drift_count` | Per product | Number of contract checks that failed per product |

---

## Local Development

HiveCore's page needs Tendwright's backend, which runs HiveCore and the other products together:

```bash
# Terminal 1, from the repository root
PATCHHIVE_PRODUCTS=all cargo run --manifest-path services/patchhive-backend/Cargo.toml

# Terminal 2, from the repository root
npm --prefix products/hive-core/frontend install
npm --prefix products/hive-core/frontend run dev
```

- Frontend: `http://localhost:5183`
- Backend: `http://localhost:8100`, with HiveCore under `/api/products/hive-core`
- Settings: the `.env` in the repository's root
- Database: `patchhive-backend.db`, unless `PATCHHIVE_DB_PATH` names another

After `cd products/hive-core`, `docker compose up` starts HiveCore's API alone, without the
addresses that the page calls. So does `cargo run` in its `backend/` folder.

Generate the first local API key from `http://localhost:5183` or with `POST /api/auth/generate-key`.

`patchhive-launcher`, on port 8210, starts and stops products that run in containers of their own. A HiveCore that runs alone uses it through the `/setup` routes, and pairs with the products it starts. Setup (`/control/#setup`) shows whether the launcher answers.

---

## Deployment

Run HiveCore as part of Tendwright: one container with every product and one sign-in. See
[Image distribution](../image-distribution.md).

- Keep the `/var/lib/patchhive` volume. It holds the database and the settings file, `patchhive.env`.
- Set `HIVECORE_ENCRYPTION_KEY` before HiveCore saves a service token for a product that runs elsewhere.
- To change the operator key, replace `PATCHHIVE_SUITE_API_KEY_HASH` in `patchhive.env` and restart.

---

## Troubleshooting

| Symptom | Likely Cause | Check |
|---------|-------------|-------|
| Product shows `offline` in overview | Product API is unreachable or slow | Verify the product is running; check its API URL under Controls; verify port matches; ensure no firewall blocks |
| Product shows `unconfigured` | Product API URL is empty | Set the API URL under Controls |
| Product shows `disabled` | Product is disabled under Controls | Enable the product under Controls |
| Auth errors on API calls | API key or service token not set or expired | Generate via `/auth/generate-key` or `/auth/rotate-service-token` |
| `db_ok: false` | SQLite file path wrong or disk full | Check `PATCHHIVE_DB_PATH`, or `HIVE_CORE_DB_PATH` when HiveCore runs alone, and verify filesystem space |
| `config_errors > 0` | Startup validation failures | Check `/startup/checks` endpoint for details; e.g., a changed `HIVECORE_ENCRYPTION_KEY` |
| Service token provisioning fails with `502` | Product auth endpoint unreachable | Verify product is running; check product's `/auth/status` endpoint |
| Service token provisioning fails with `operator_api_key_required` | Product requires auth but no operator key or ready bootstrap authority is available | Provide a one-time operator API key, configure `PATCHHIVE_SUITE_BOOTSTRAP_SECRET`, or configure a stable `HIVECORE_ENCRYPTION_KEY` so HiveCore can create durable authority |
| `destructive_action_blocked` on dispatch | Action has `destructive: true` | HiveCore does not dispatch destructive actions yet |
| `service_token_scope_missing` on dispatch | Saved service token lacks required scopes | Rotate the service token to obtain scoped replacement |
| `service_token_expired` on dispatch | Product reports the saved service token as expired | Rotate the service token |
| Product run detail returns `BAD_REQUEST` | Product's API URL not configured or service token missing | Configure the API URL under Controls and provision a service token under Fleet (`#tokens`) |
| Setup says that the launcher does not answer | patchhive-launcher is not running, or `PATCHHIVE_LAUNCHER_URL` points elsewhere | Start patchhive-launcher on port 8210. Products inside patchhive-backend run without it |
| Encrypted tokens unreadable | `HIVECORE_ENCRYPTION_KEY` changed or not set | Restore the original encryption key — encrypted tokens cannot be recovered without it |
| First-stack pairing fails | Products are running but bootstrap authority is not ready or not synchronized | Inspect `suite_bootstrap_authority` in `/setup/first-stack`; restore the encryption key or configure an external suite secret, then restart/synchronize products through the launcher |

---

## Related Products

| Product | Relationship |
|---------|-------------|
| **All PatchHive products** | Upstream/downstream — HiveCore polls health, capabilities, runs, and run detail from each product; dispatches actions through advertised capability contracts |
| **ReleaseSentry** | Downstream — HiveCore can dispatch release readiness checks via service token |
| **RepoReaper** | Downstream — HiveCore dispatches dry runs and smoke tests, and, after an exact approval, missions, maintainer follow-ups and replies |
| **patchhive-launcher** | Sidecar — HiveCore delegates Docker start/stop control to launcher for products that run in containers of their own |

---

## Current Status

| Area | Status |
|------|--------|
| Suite overview with product health polling | ✅ Implemented — polls `/health`, `/startup/checks`, `/capabilities`, `/runs` per product |
| Product run history surfacing | ✅ Implemented — saved from each product's `/runs` contract by the background loop |
| Run detail drill-down | ✅ Implemented — fetches `/runs/:id` per product with capability gating |
| Contract drift reporting | ✅ Implemented — health, startup checks, capabilities, runs, run detail support |
| Suite settings (global defaults) | ✅ Implemented — topics, languages, repo guardrails, operator notes |
| Product overrides (URL, enabled, notes) | ✅ Implemented — per-product frontend/API URL overrides |
| Service token provisioning | ✅ Implemented — one-time operator key or suite bootstrap secret flow |
| Service token and generated bootstrap-authority encryption at rest | ✅ Implemented — via `HIVECORE_ENCRYPTION_KEY` |
| Auth (API key + service token) | ✅ Implemented — bootstrap, login, generate, rotate |
| Capabilities advertisement | ✅ Implemented |
| Action dispatch (non-destructive) | ✅ Implemented — capability-driven, scope-checked |
| Approval-gated action dispatch | ✅ Implemented — durable exact subjects, atomic single-use claims, approval inbox |
| First-stack setup (launcher integration) | ✅ Implemented — detect, pair, start, stop, restart products that run in containers of their own |
| Smoke tiers | ✅ Implemented — tiered smoke test execution via `/setup/smoke/:tier` |
| Fleet launch (start-ready, start-all) | ✅ Implemented |
| Setup product env management | ✅ Implemented |
| GitHub token validation | ✅ Implemented — validates token against GitHub API |
| Front page | ✅ Implemented |
| The other sections at `/control/` | ✅ Implemented |
| Destructive action dispatch | ❌ Blocked by policy — approvals do not override the destructive boundary |
| SignalHive → RepoReaper → TrustGate orchestration | ✅ Implemented — durable findings, leased work, exact approvals, and fail-closed release review |
| Other specialist handoffs (for example ReleaseSentry remediation) | ❌ Future — the typed work contract is available, but product-specific mappings remain |
| GitHub token for control-plane reads | ✅ Implemented — rate admission, PR reconciliation, and outcome governance use `PATCHHIVE_GITHUB_TOKEN_RO` |

---

## Standalone Repository

HiveCore should be developed in the PatchHive monorepo first. The standalone [`patchhive/hivecore`](https://github.com/patchhive/hivecore) repository should mirror this directory rather than becoming a second source of truth.
