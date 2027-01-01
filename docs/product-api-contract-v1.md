# PatchHive Product API Contract v1

**Status: partial.** Products share the routes, capabilities, runs, run states and schedules below.
The response envelope, the ID prefixes and the shared error shape are targets that no product
fully follows yet ([#269](https://github.com/patchhive/tendwright/issues/269)).

This is the first shared contract target for PatchHive product backends.

It does not require immediate rewrites of existing products, but all new products should start here and existing products should move toward it over time.

## Response Envelope

Successful responses should follow:

```json
{
  "status": "ok",
  "data": {},
  "error": null,
  "meta": {
    "product": "repo-reaper",
    "version": "0.1.0",
    "request_id": "req_01K4Y8Z6Y7VQ8WQ4N7T4P8F6S2",
    "timestamp": "2026-04-07T21:30:00Z"
  }
}
```

Error responses should follow:

```json
{
  "status": "error",
  "data": null,
  "error": {
    "code": "authentication_required",
    "message": "GitHub token is missing.",
    "retryable": false,
    "details": {}
  },
  "meta": {
    "product": "repo-reaper",
    "version": "0.1.0",
    "request_id": "req_01K4Y8Z6Y7VQ8WQ4N7T4P8F6S2",
    "timestamp": "2026-04-07T21:30:00Z"
  }
}
```

## ID Formats

Use stable prefixes so HiveCore and logs can infer intent quickly:

- `request_id`: `req_<id>`
- `run_id`: `run_<id>`
- `job_id`: `job_<id>`
- `event_id`: `evt_<id>`

Guidance:

- Prefer UUIDv7 or ULID where available.
- IDs should be globally unique, not per-process counters.
- Long-running SSE or webhook flows should carry the same `run_id` throughout the lifecycle.

## Shared Error Shape

Every product should expose:

- `code`
  Stable machine-readable snake_case string.
- `message`
  Human-readable explanation.
- `retryable`
  Whether automatic retry is reasonable.
- `details`
  Optional structured payload.

Suggested common codes:

- `invalid_request`
- `authentication_required`
- `authorization_failed`
- `rate_limited`
- `provider_unavailable`
- `quality_gate_failed`
- `repo_opted_out`
- `repo_denied`
- `budget_exceeded`
- `concurrency_conflict`
- `internal_error`

Rate-limited responses should use HTTP `429`, the `rate_limited` code, and a `Retry-After` header when the backend can calculate a retry window.

## Async Run Lifecycle

All long-running product operations should converge on the same lifecycle vocabulary:

- `standby`
- `queued`
- `running`
- `completed`
- `failed`
- `cancelled`
- `held`
- `skipped`
- `unknown`

Products may add phase detail inside metadata, but the top-level lifecycle should stay stable.

Recommended phase names:

- `discover`
- `triage`
- `plan`
- `patch`
- `validate`
- `submit`
- `cleanup`

## SSE / Event Shape

SSE and other event streams should expose a consistent payload shape:

```json
{
  "event_id": "evt_01K4Y92A3B1M3A9JX9Y3R5JH0D",
  "run_id": "run_01K4Y91P8V3M0M7XJZQ8Q4V4FP",
  "job_id": "job_01K4Y91T6V0Z5R7P9XJ1C2A4BQ",
  "status": "running",
  "phase": "discover",
  "timestamp": "2026-04-07T21:30:05Z",
  "data": {}
}
```

## Durable Run Event Artifacts

Live SSE is not enough for long-running products. Products should persist the
same important phase events they stream so History and HiveCore can explain
failures without terminal logs.

Shared event fields:

```json
{
  "id": "evt_01K4Y92A3B1M3A9JX9Y3R5JH0D",
  "run_id": "run_01K4Y91P8V3M0M7XJZQ8Q4V4FP",
  "product_slug": "repo-reaper",
  "sequence": 7,
  "phase": "submit",
  "level": "success",
  "message": "Opened draft pull request",
  "source": "gatekeeper",
  "actor": "PatchHive Gatekeeper",
  "created_at": "2026-04-07T21:30:05Z",
  "artifact": {
    "kind": "pull_request",
    "label": "Draft PR",
    "url": "https://github.com/owner/repo/pull/123",
    "external_id": "123",
    "metadata": { "draft": true }
  },
  "raw": {}
}
```

Rules:

- Event `sequence` should be monotonic within a run so the UI can render a
  stable timeline even when timestamps tie.
- `level` should use `trace`, `debug`, `info`, `warn`, `error`, or `success`.
- `phase` should use product-readable values such as `discover`, `triage`,
  `plan`, `patch`, `apply`, `smith`, `validate`, `fork`, `branch`, `submit`,
  `publish`, or `cleanup`.
- `artifact` should link to durable things created or inspected by the run:
  GitHub issues, PRs, comments, check runs, logs, reports, or generated files.
- The shared Rust contract lives in
  `patchhive_product_core::contract::{ProductRunEvent, ProductRunArtifact,
  ProductRunEventsResponse}`.
- Products should expose ordered durable events at `GET /runs/:run_id/events`.
  Compatibility artifact routes may return the same `ProductRunEventsResponse`,
  but new consumers should use the events route.
- RepoReaper is the first write-capable adopter. Its event stream covers run and
  attempt lifecycle, agent selection, patch generation/application, Smith review,
  validation, and GitHub publication outcomes without depending on SSE or stdout.

## Test Execution Status

Write-capable products use
`patchhive_product_core::validation::TestExecutionStatus` with exactly four
states:

- `disabled`: the operator did not authorize test execution;
- `skipped`: no supported runner was found, configuration was invalid, or the
  runner could not be started;
- `failed`: a test command executed and returned failure or timed out;
- `passed`: a test command executed successfully.

Only `passed` permits a non-draft autonomous pull request. `disabled`, `skipped`,
and `failed` all mean the change still requires review; only `failed` is eligible
for patch-and-retest automation.

## Webhook / Async Callback Rules

- Webhooks and scheduled jobs should create the same `run_id` style as manual runs.
- Scheduled jobs should include trigger metadata such as `trigger_type: "schedule"`,
  `schedule_id`, `schedule_name`, and the schedule owner product so HiveCore can
  trace them.
- Product engines should use `patchhive_product_core::scheduling` for schedule
  persistence, due-work claims, result recording, and conversion to
  `SuiteScheduleRecord`. The common product API is `GET/POST /schedules`,
  `DELETE /schedules/:name`, and `POST /schedules/:name/run`.
- Schedule creation uses
  `SaveProductScheduleRequest<T>`, where `T` is the product action's typed
  payload. A schedule stores target selection separately from its `schedule`
  trigger; both direct and discovery payloads remain valid when the product
  supports them.
- Products own scheduled action validation, authorization, execution, and
  approval policy. Scheduling must reuse the action's existing safety boundary
  rather than grant new repository, filesystem, credential, or write access.
- Product-local endpoints remain valid during migration. HiveCore should
  eventually index and dispatch the common suite records through its own API,
  not read product databases directly.
- See [Shared product scheduling](shared-scheduling-architecture.md) for the
  safety boundary and suite rollout.
- Async callbacks should be idempotent when possible.
- State changes should be inspectable later through a normal history or runs endpoint.
- HiveCore should be able to poll or subscribe without product-specific translation glue.

## Standalone / HiveCore Boundary

Every product must remain independently runnable from its standalone repository. HiveCore is not a required runtime dependency.

The specialist suite now uses one browser-facing backend. Canonical product
frontends call namespaced routes in `patchhive-backend`, which mounts each
specialist engine in-process. Standalone contracts remain important because the
same product router also powers exported product launches and keeps ownership
visible. See [Suite backend direction](suite-backend-direction.md).

When HiveCore is enabled, products should expose enough lifecycle metadata for HiveCore to become the suite front door and operator:

- discover what the product can do
- launch or deep-link into the product UI
- start product work through product-owned APIs
- list and inspect product-owned run history
- apply optional suite-level settings when the product supports it

HiveCore should consume these APIs. It should not reach into product databases or private implementation details.

## HiveCore Action Dispatch

HiveCore launches product work through advertised `/capabilities` actions instead of hard-coded product routes.

HiveCore accepts:

```http
POST /products/:slug/actions/:action_id
```

Request body options:

```json
{
  "payload": { "repo": "owner/repo" },
  "path_params": { "name": "daily" },
  "query": { "dry": "true" }
}
```

If the body does not include `payload`, `path_params`, or `query`, HiveCore treats the entire JSON object as the product payload.

Rules:

- HiveCore must fetch the target product's `/capabilities` and only dispatch actions the product advertises.
- HiveCore should use product-owned service tokens stored in HiveCore settings; it should not expose those tokens back to the frontend. Legacy operator API keys are a temporary fallback only.
- HiveCore should treat `required_scopes` as the minimum scope set for a service-token dispatch and block requests when the configured machine credential does not cover them.
- HiveCore should record every dispatch attempt with target URL, action ID, remote status, response body, and error text.
- HiveCore should block advertised destructive actions until an explicit approval flow exists.
- Products own request validation, side effects, and run history after dispatch.

## Emergency Stop

A product whose manifest says `writes_external_state = true` takes the suite's emergency stop at
`POST /emergency-stop`, with HiveCore's service token. Products that only read do not need it.

```json
{
  "id": "stop_01",
  "state": "on",
  "reason": "A token may have leaked",
  "engaged_at": "2027-01-01T06:00:00Z",
  "revision": 1798783200000
}
```

- `state` is `on` or `off`. The order with the highest `revision` holds, and an older one is ignored.
- The product saves the order, so a restart does not end it. `on` holds at once, even if it could
  not be saved.
- While it holds, the product writes nothing to GitHub. It asks right before each write, with
  `emergency_stop::check` from `patchhive-product-core`.
- The answer has the `order` that holds now, and the `operations` that the stop found, each with
  `run_id`, `kind`, `repository`, `started_at` and a `state`: `stopping`, `cancelled`, `ended`
  (by itself), or `cannot_cancel`. A product never reports work as cancelled when it only hopes so.
- HiveCore sends the same order again and again, and reads the newest states from the answers.
- A product that nobody sends an order behaves as if this did not exist.

## Scan And Fix Capabilities

Products should model scan and fix work as different actions.

- Scan actions discover or analyze. Use `read_only` only when they persist nothing;
  use `writes_local_state` when they retain findings or run evidence inside PatchHive.
- Fix actions mutate code, repository state, CI settings, release state, or GitHub objects and must advertise that through capability metadata.
- Any product that naturally owns a fix type should eventually expose an explicit fix action for it.
- Products that do not naturally own fixes should still participate in suite runs as signal, memory, policy, or validation providers.
- `effect` and `approval` are required. They are sum types, not independent
  booleans, so an action cannot omit its safety declaration or claim contradictory
  states. Valid effect kinds are `read_only`, `writes_local_state`,
  `writes_external_state`, and `mutates_repository`. The repository variant carries
  an explicit `opens_pull_request` value.
- `read_only`, `mutating`, `requires_approval`, and `opens_pr` remain emitted as
  derived compatibility fields during the v1 rolling migration. Readers may accept
  legacy payloads only when exactly one of `read_only` or `mutating` is true; they
  must reject missing, both-false, both-true, or contradictory declarations.
- `scheduleable` remains an independent boolean because both values are complete,
  meaningful states rather than an attempt to encode a larger state machine.
- `credential_requirements` describes the operator credentials an action needs,
  while `required_scopes` describes the product service-token scopes HiveCore
  must hold to dispatch the action.

Recommended fix action fields:

```json
{
  "id": "create_refactor_pr",
  "label": "Create refactor PR",
  "method": "POST",
  "path": "/fix/refactor-pr",
  "description": "Create a small refactor PR for a selected lead.",
  "starts_run": true,
  "destructive": true,
  "effect": {
    "kind": "mutates_repository",
    "opens_pull_request": true
  },
  "approval": "operator_required",
  "credential_requirements": [
    "github:contents:write",
    "github:pull_requests:write"
  ],
  "required_scopes": [
    "actions:dispatch"
  ]
}
```

A list of the action's quality gates, such as tests and TrustGate, isn't part of the contract yet.

HiveCore may use these actions during suite runs, but the product still owns validation, side effects, detailed evidence, and run history. See [Suite runs and fix capabilities](suite-runs-and-fix-capabilities.md).

## Required Integration Endpoints

Every product should expose these endpoints in addition to any product-specific routes:

- `GET /health`
  Runtime health, version, auth state, database state, and product-specific summary fields.
- `GET /startup/checks`
  Startup/configuration checks using `StartupCheck` levels from `patchhive-product-core`.
- `GET /capabilities`
  Product metadata, HiveCore lifecycle support, exposed product actions, and useful links.
- `GET /runs`
  Normalized recent product work, backed by the product's own history store.
- `GET /runs/:id`
  Product-owned detail for one run. This may return the same payload as an existing `/history/:id` route.

Optional:

- `POST|PUT /settings/apply`
  Apply HiveCore-provided suite defaults when a product intentionally supports remote settings.

GitHub-enabled products must not equate token presence with readiness. Their
health response should expose `github.token_configured` separately from
`github.token_verified`; `github_ready` is true only after GitHub accepts the
token through an authenticated identity request. The shared GitHub startup
check uses `code: "github_token"` and a `status` of `verified`, `failed`, or
`missing` so HiveCore and specialist UIs do not have to infer state from copy.

Identity verification does not prove access to every repository or API family.
Products verify target-specific read permissions while loading the target and
record those failures in the run. GitHub write permissions are only considered
verified after the requested comment, check, status, branch, or pull-request
write succeeds; token presence and identity verification alone never make a
publish path ready.

`/capabilities` should follow:

```json
{
  "schema_version": "patchhive.product.contract.v1",
  "product_slug": "signal-hive",
  "display_name": "SignalHive",
  "version": "0.1.0",
  "standalone": true,
  "hivecore": {
    "can_launch": true,
    "can_start_runs": true,
    "can_list_runs": true,
    "can_read_run_detail": true,
    "can_apply_settings": false
  },
  "routes": {
    "health": "/health",
    "startup_checks": "/startup/checks",
    "capabilities": "/capabilities",
    "runs": "/runs",
    "run_detail_template": "/runs/{id}"
  },
  "operating_modes": {
    "triggers": ["operator", "schedule", "orchestration"],
    "target_selection": ["direct", "discovery"]
  },
  "actions": [
    {
      "id": "scan",
      "label": "Run signal scan",
      "method": "POST",
      "path": "/scan",
      "description": "Discover maintenance signals.",
      "starts_run": true,
      "destructive": false,
      "effect": { "kind": "writes_local_state" },
      "approval": "automatic",
      "scheduleable": true,
      "operating_modes": {
        "triggers": ["operator", "schedule", "orchestration"],
        "target_selection": ["direct", "discovery"]
      },
      "credential_requirements": ["github:repo:read", "github:issues:read", "github:code:read"],
      "required_scopes": ["actions:dispatch"]
    }
  ],
  "links": [
    { "id": "history", "label": "History", "path": "/history" }
  ]
}
```

`operating_modes.triggers` and `operating_modes.target_selection` are separate
axes. `operator` means a person starts the action; `schedule`, `webhook`, and
`orchestration` are self-run triggers. `direct` means a concrete target was
provided, while `discovery` means the product selects targets from a bounded
scope. A run may therefore be operator-triggered discovery or a scheduled
direct reassessment. Products must not collapse both facts into one
`autonomous` flag.

`/runs` should follow:

```json
{
  "schema_version": "patchhive.product.contract.v1",
  "product_slug": "signal-hive",
  "runs": [
    {
      "id": "scan_123",
      "lifecycle_status": "completed",
      "status": "completed",
      "title": "patchhive/example",
      "summary": "5 signals found",
      "created_at": "2026-04-21T10:00:00Z",
      "updated_at": "",
      "detail_path": "/runs/scan_123",
      "raw": {}
    }
  ]
}
```

The normalized fields are for HiveCore. `lifecycle_status` is the required typed
execution state: `standby`, `queued`, `running`, `completed`, `failed`,
`cancelled`, `held`, `skipped`, or `unknown`. It must never be omitted or inferred
as `completed` merely because a product record exists. `status` remains the
product-owned outcome or recommendation and may use product vocabulary such as
`safe`, `blocked`, or `partial`; consumers must not substitute it for lifecycle.
The `raw` object preserves product-specific detail so standalone UIs and deeper
integrations do not lose context.

### When history cannot be read

An empty list or a zero means that there is nothing saved, and nothing else.
`patchhive_product_core::history` holds these rules for every product:

- `/runs`, `/history`, `/history/{id}` and `/overview` answer 503 with
  `{"error": "...", "code": "history_unavailable"}` when the query cannot run.
- A row that cannot be read is left out and counted. `/runs` counts such rows in
  `unreadable_runs`, and the other answers in the header
  `X-PatchHive-Unreadable-Rows`.
- `/health` still answers 200. Its `db_ok` is false and its counts are `null`.

HiveCore shows such a product's runs as failed. `runs_observed_at` keeps the time
at which it last read them.

### Finding retention and pagination

Every product owns the complete evidence generated inside a run's configured
input scope. Presentation limits must not become storage limits: products
persist every first-class finding before returning a subset or page.

An optional paged evidence response should follow the shared
`RetainedEvidencePage<T>` shape:

```json
{
  "items": [],
  "total": 342,
  "offset": 60,
  "limit": 60,
  "has_more": true
}
```

`total` describes the durable collection for that run. Filters, sorts, exports,
and saved dashboard views must operate over that complete collection. Concise
summary fields and excerpts remain allowed, but they must not be the only saved
copy of detected evidence.

## Initial Adoption Order

1. New products should start with this envelope and ID style.
2. All products should expose `/capabilities` and `/runs` without requiring HiveCore.
3. HiveCore should use those endpoints first, then push lagging products toward richer action/start-run contracts over time.
4. RepoReaper should adopt shared IDs and error envelopes when it next touches its public API.
