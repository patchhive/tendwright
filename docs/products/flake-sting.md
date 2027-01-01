# FlakeSting

<p align="center">
  <img src="../assets/patchhive3.png" width="120" alt="PatchHive logo" />
</p>

FlakeSting detects flaky CI behavior before teams normalize unreliable checks.
It reads GitHub Actions history, looks for tests that both fail and pass on the
same code, and ranks likely flaky jobs or steps with evidence.

- **Product slug:** `flake-sting`
- **Version:** `0.1.0`
- **Mode:** `github-actions-flake-detection`

---

## Product Role

FlakeSting is CI-trust-first. It helps teams understand when a failing signal is
really a flaky system problem rather than a straightforward product regression.
It does **not** suppress failures, quarantine tests, or rerun workflows — it
surfaces evidence so humans and downstream PatchHive products can treat that
signal with the right level of trust.

---

## Core Workflow

1. **Read** recent GitHub Actions workflow runs and jobs for a target repository.
2. **Detect** test-like jobs and steps that both failed and passed on the same
   code. A test that one commit breaks and a later one fixes is not a flake.
3. **Score** unstable jobs and steps into a practical flaky queue.
4. **Surface** runner hints, rerun pressure, and direct evidence links.
5. **Compare** each scan to the previous comparable run so teams can see whether
   flake pressure is rising or improving.

---

## Inputs

- **GitHub repository reference** — `owner/name` format, validated server-side.
- **GitHub Actions workflow runs and job history** — fetched via the GitHub
  REST API using `patchhive-github-data`.
- **Optional scan parameters:**
  - Scan branch filter (default: all branches).
  - Workflow name filter (substring match, case-insensitive).
  - Lookback runs (default: 25, clamped 5–40).

---

## Outputs

| Output | Description |
|--------|-------------|
| **Ranked flaky queue** | Signals sorted by score descending, then failure count descending, then workflow/job/step name, Z to A. The page puts quarantine candidates first. |
| **Signal status** | `"quarantine"` (≥2 fails + ≥2 passes on unchanged code, and it passed again after a failure) or `"suspect"` (it failed and passed on unchanged code, with less evidence). |
| **Evidence links** | Up to six representative per-signal workflow/job URLs, labeled by run and outcome in the UI. Failure/pass totals count every attempt on the code where the test did both, and leave out all other runs. |
| **Runner/env hints** | Text hints when failures cluster on specific runners while passes appear elsewhere. |
| **Rerun pressure** | Count of those results that came from re-running a run. |
| **Flake trend** | Delta comparison against the previous scan for the same repo+branch+workflow — status is `"rising"`, `"improving"`, `"steady"`, or `"shifted"`. Scans saved before flakes were matched by code are not compared with newer ones. |
| **Warnings** | Runs whose jobs could not be read. The scan goes on without them, its summary says that it is incomplete, and it gets no trend. If no run could be read, the scan fails. |
| **Scan history** | Persisted scan results with full payload for trend analysis. |

---

## Safety Boundary

FlakeSting is **read-only**. It does not rerun workflows, edit CI configuration,
mark checks, suppress failures, or open issues. It explains where CI signal
looks unstable so humans and downstream PatchHive products can treat that
signal with the right level of trust.

It scans no repository that is on the public opt-out list or excluded by the
suite's shared repository lists. Alone, it has only the public list, which it
reads when it starts and every five minutes. `PATCHHIVE_OPT_OUT_LIST=off` stops
that.

---

## Unified Backend Mode

FlakeSting is mounted in-process inside `services/patchhive-backend`. In suite
mode, the page talks to the unified backend route instead of a separate
FlakeSting backend service:

```bash
# Terminal 1
PATCHHIVE_PRODUCTS=flake-sting \
PATCHHIVE_BIND_ADDR=127.0.0.1:8100 \
cargo run --manifest-path services/patchhive-backend/Cargo.toml

# Terminal 2
npm --prefix products/flake-sting/frontend install
npm --prefix products/flake-sting/frontend run dev
```

The page's default API base is:

```text
http://127.0.0.1:8100/api/products/flake-sting
```

The standalone backend at `products/flake-sting/backend` is a thin launcher
around the same product module mounted by the unified backend.

## Web page

The page has four sections: Instability, History, Checks and Scan settings. It has:

- a heatmap: one row per test, one column per saved scan of the same repository,
  branch and workflow (10 at first, up to 30);
- for the chosen test, example runs that failed and that passed on the same code;
- validated repository intake, optional branch/workflow filters, and the
  server's 5–40 workflow-run lookback boundary;
- quarantine/suspect signal decisions with progressive disclosure, search,
  status/kind/workflow filters, risk/failure/rerun/workflow sorting, and saved
  dashboard views;
- complete signal facts, runner/environment hints, exact evidence text, and all
  returned workflow links in dedicated detail views;
- complete workflow metrics and copyable Markdown summaries with PatchHive
  attribution;
- comparable-scan trend status, signed signal/quarantine/rerun deltas, new and
  cleared signal lists, and direct loading of the prior comparable scan;
- searchable, filterable, sortable, saved-view history with trend and pressure
  context plus full scan restoration;
- verified GitHub Actions-read posture, database/auth/product state, startup
  evidence, and explicit read-only guidance in Scan settings; and
- the suite-wide persisted theme and specialist footer identity.

---

## Local Development

### Docker

```bash
cd products/flake-sting
[ -e .env ] || cp .env.example .env
../../scripts/set-suite-api-key.sh --products flake-sting --no-suite   # asks for the key you sign in with
mkdir -p data && sudo chown 10001:10001 data   # the container runs as this user
docker compose up --build
```

[Running one product alone](README.md#running-one-product-alone) explains the extra steps.

| Service | URL |
|---------|-----|
| Frontend | `http://localhost:5179` |
| Backend | `http://localhost:8060` |

Backend: `http://localhost:8060`
Frontend: `http://localhost:5179`

### Split Backend and Frontend

```bash
# Terminal 1
cd products/flake-sting/backend
[ -e .env ] || cp ../.env.example .env
cargo run

# Terminal 2
cd products/flake-sting/frontend
npm install
VITE_API_URL=http://127.0.0.1:8060 npm run dev
```

---

## Configuration

| Variable | Default | Purpose |
|----------|---------|---------|
| `PATCHHIVE_GITHUB_TOKEN_RO` | — | Suite-wide classic PAT for GitHub reads. Use `public_repo` for public repositories or `repo` for private repositories. |
| `FLAKE_STING_API_KEY_HASH` | — | SHA-256 hash, in hex, of the API key. Otherwise generate the first local key from the UI. API keys use the `flake-sting-` prefix. |
| `FLAKE_STING_SERVICE_TOKEN_HASH` | — | Service-token record for HiveCore or other PatchHive product callers, written by `POST /auth/generate-service-token` (prefix `flake-sting-svc-`). A SHA-256 hash set by hand also works, but its token can only read runs. |
| `FLAKE_STING_DB_PATH` | `flake-sting.db` | SQLite path for flaky scan history. Ignored when `PATCHHIVE_DB_PATH` is set, as in the unified backend. |
| `FLAKE_STING_PORT` | `8060` | Backend listen port. |
| `FLAKE_STING_DB_POOL_SIZE` | `PATCHHIVE_DB_POOL_SIZE`, or `4` | SQLite connection pool size. |
| `PATCHHIVE_ALLOW_REMOTE_BOOTSTRAP` | — | `true` lets anyone who can reach the port create the first key. |
| `RUST_LOG` | `info` | Rust logging level. |

FlakeSting also reads the shared settings in
[CONFIGURATION_STANDARDS.md](../CONFIGURATION_STANDARDS.md#shared--suite-level-variables):
listen address, CORS, proxy trust, rate limits, database, settings file and the
public opt-out list.

FlakeSting works best with a classic GitHub token. Without one,
public-repo scans may still work, but GitHub rate limits will be tighter.

---

## Technical Architecture

### Module Tree

```
flake-sting/backend/src/
├── main.rs          — Loads settings, starts the server
├── lib.rs           — Router, auth settings, startup
├── models.rs        — compute_trend and data types: ScanRequest, FlakeScanResult, FlakeSignal,
│                       FlakeMetrics, FlakeTrend, HistoryItem, OverviewPayload
├── db.rs            — SQLite persistence (init, save, history, overview, trend queries)
├── github.rs        — Thin wrapper over patchhive-github-data for workflow run/job fetches
├── pipeline.rs      — Re-exports its modules
├── pipeline/
│   ├── routes.rs    — Route handlers
│   └── analysis.rs  — Flake detection and scoring
├── startup.rs       — Config validation checks (auth, GitHub token, DB path)
├── state.rs         — AppState (reqwest HTTP client)
└── auth (macro)     — API-key + service-token middleware (from patchhive-product-core)
```

### Key Dependencies

| Crate | Purpose |
|-------|---------|
| `axum 0.8` | HTTP framework |
| `patchhive-product-core` | Auth, rate limiting, CORS, product contract, SQLite pool |
| `patchhive-github-data` | GitHub Actions workflow runs + jobs API client |
| `rusqlite 0.31` | SQLite (bundled) |
| `reqwest 0.12` | HTTP client for GitHub API |
| `serde / serde_json` | Serialization |
| `chrono` | Timestamps |
| `uuid` | Scan ID generation |
| `tokio` | Async runtime |

### Data Flow

```
                    ┌─────────────┐
                    │  /scan/     │
                    │  github/    │
                    │  actions    │
                    │  POST       │
                    └──────┬──────┘
                           │ ScanRequest
                           ▼
┌────────────────────────────────────────────────────┐
│               pipeline::scan_github_actions         │
│  ┌──────────────────────────────────────────────┐  │
│  │  1. Validate repo (owner/name format)        │  │
│  │  2. Fetch workflow runs (patchhive-github-   │  │
│  │     data, clamped lookback 5–40)             │  │
│  │  3. Filter runs by workflow name (substring) │  │
│  │  4. For each run that was not cancelled,      │  │
│  │     fetch jobs & steps of every attempt       │  │
│  │  5. Classify jobs/steps as test-like         │  │
│  │  6. Record each attempt under its code        │  │
│  │  7. Build FlakeSignals (≥1 fail + ≥1 pass    │  │
│  │     on the same code)                        │  │
│  │  8. Score signals, sort descending            │  │
│  │  9. Compute trend vs previous comparable scan │  │
│  │ 10. Save to SQLite                            │  │
│  └──────────────────────────────────────────────┘  │
└──────────────────────┬─────────────────────────────┘
                       │ FlakeScanResult
                       ▼
┌──────────────────────────────────────────────┐
│  SQLite (flake_scans table)                   │
│  • Indexed by created_at DESC                 │
│  • Indexed by (repo, created_at DESC)         │
│  • Full payload stored as JSON                │
└──────────────────────────────────────────────┘
```

### Flake Detection Algorithm

1. **Test-like classification** (`is_testish`): The keywords are `test`, `spec`,
   `integration`, `unit`, `e2e`, `pytest`, `cargo test`, `jest`, `vitest`,
   `cypress`, `playwright`, `go test`, `rspec`, `mvn test`, `gradle test`,
   anywhere in the name, in any case. If the workflow's or job's name has one,
   every step of that job counts. Otherwise only steps whose own name has one
   count. A job counts as a whole only when none of its steps could be used.

2. **Bucket recording** (`record_bucket`): For each test-like job/step that has
   a conclusion of `success`, `failure`, `timed_out`, or `startup_failure`,
   record whether it passed or failed, by code, run, and attempt. Cancelled runs
   are skipped, and any other conclusion counts as neither. Jobs that share a
   name count as one, which passes only if they all do. A job that GitHub only
   copied into a new attempt counts once.

   Runs are of the same code (`code_key`) when they share a workflow and a
   commit, for `push`, `schedule`, `workflow_dispatch`, and `merge_group`. A
   pull request run tests a merge with a base that moves, so there, and for
   every other event, only re-runs of the same run count.

3. **Signal generation** (`build_signal`): A signal is emitted only when a
   job/step has **both** failures and successes on the same code. Only results
   for that code are counted (`count_flips`). The `status` field is:
   - `"quarantine"` — ≥2 failures AND ≥2 successes, with a success after a failure
   - `"suspect"` — anything less. Nightly runs of one commit that pass, then only
     fail, stay here: something outside the code may have broken the test.

4. **Scoring** (`signal_score`): Score = `overlap × 22 + failures × 16 +
   rerun_hits × 10 + (12 if runner-clustering hint)`, capped at 100.

5. **Trend computation** (`compute_trend`): Compares signal keys against the
   previous scan for the same repo+branch+workflow. Results in status:
   `"rising"`, `"improving"`, `"steady"`, or `"shifted"`.

---

## API Endpoints

FlakeSting exposes a RESTful API. The API key (`X-API-Key: flake-sting-...`)
works on every endpoint. A service token
(`X-PatchHive-Service-Token: flake-sting-svc-...`) works only on `GET /runs`,
`GET /runs/:id` and `POST /scan/github/actions`. Until there is a key or a
service token, every protected endpoint answers 503.

### Public Endpoints (No Auth Required)

#### `GET /health`

Health check endpoint. Returns the current service status.

**Response (200):**
```json
{
  "status": "ok",
  "version": "0.1.0",
  "product": "FlakeSting by PatchHive",
  "auth_enabled": true,
  "config_errors": 0,
  "db_ok": true,
  "db_path": "flake-sting.db",
  "github_ready": true,
  "github": { "token_configured": true, "token_verified": true },
  "scan_count": 42,
  "repo_count": 5,
  "flaky_signal_count": 128,
  "quarantine_candidate_count": 17,
  "mode": "github-actions-flake-detection"
}
```

**Status codes:**
- `200 OK` — `status` is `"ok"` or `"degraded"`
- The `status` field is `"degraded"` when config errors > 0 or `db_ok` is false

#### `GET /startup/checks`

Returns startup validation check results.

**Response (200):**
```json
{
  "checks": [
    { "level": "info", "msg": "FlakeSting SQLite database: flake-sting.db. Back up this file with any matching -wal and -shm files before manual migrations or cleanup." },
    { "level": "info", "msg": "API-key auth is enabled for FlakeSting." },
    { "level": "ok", "msg": "GitHub accepted the shared read credential. ...", "code": "github_token", "status": "verified" },
    { "level": "info", "msg": "FlakeSting reads recent GitHub Actions history, ..." },
    { "level": "ok", "msg": "The public opt-out list is from ...", "code": "public_opt_out_list", "status": "current" }
  ]
}
```

#### `GET /capabilities`

Advertises the product's HiveCore contract, available actions, and links.

**Response (200):**
```json
{
  "schema_version": "patchhive.product.contract.v1",
  "product_slug": "flake-sting",
  "display_name": "FlakeSting",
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
  "operating_modes": { "triggers": ["operator", "orchestration"], "target_selection": ["direct"] },
  "actions": [
    {
      "id": "scan_github_actions",
      "label": "Scan GitHub Actions",
      "method": "POST",
      "path": "/scan/github/actions",
      "description": "Detect flaky workflow and test behavior from GitHub Actions history.",
      "starts_run": true,
      "destructive": false,
      "effect": { "kind": "writes_local_state" },
      "approval": "automatic",
      "read_only": false,
      "mutating": true,
      "requires_approval": false,
      "opens_pr": false,
      "required_scopes": ["actions:dispatch"],
      "credential_requirements": ["github:actions:read"],
      "operating_modes": { "triggers": ["operator", "orchestration"], "target_selection": ["direct"] }
    }
  ],
  "links": [
    { "id": "overview", "label": "Overview", "path": "/overview" },
    { "id": "history", "label": "History", "path": "/history" }
  ]
}
```

#### `GET /auth/status`

Returns current authentication configuration state.

**Response (200):**
```json
{
  "auth_enabled": true,
  "auth_configured": true,
  "bootstrap_required": false,
  "setup_code_required": false,
  "service_auth_supported": true,
  "service_auth_enabled": true,
  "service_auth_scoped": true,
  "service_auth_legacy": false,
  "service_auth_scopes": ["runs:read", "actions:dispatch"]
}
```

This is an excerpt. The answer also has the service token's name, dates and
fingerprint, never the token.

#### `POST /auth/login`

Validates an API key and returns auth status.

**Request body:**
```json
{
  "api_key": "flake-sting-..."
}
```

**Response (200):**
```json
{
  "ok": true,
  "auth_enabled": true,
  "auth_configured": true
}
```

**Status codes:**
- `200 OK` — Valid key
- `401 Unauthorized` — Invalid key
- `503 Service Unavailable` — Auth not enabled

#### `POST /auth/generate-key`

Generates a new API key. Only available when auth is not yet configured,
and only from localhost (bootstrap mode).

**Response (200):**
```json
{
  "api_key": "flake-sting-...",
  "message": "Store this — it won't be shown again"
}
```

**Status codes:**
- `200 OK` — Key generated
- `403 Forbidden` — Not a localhost request, or a key already exists

#### `POST /auth/generate-service-token`

Generates a new service token for machine-to-machine calls (HiveCore etc.).
Available while no service token exists. Needs the API key (`X-API-Key`).
Before an API key exists, it works from localhost.

**Response (200):**
```json
{
  "service_token": "flake-sting-svc-...",
  "message": "Store this for HiveCore or other PatchHive service callers — it won't be shown again"
}
```

**Status codes:**
- `200 OK` — Token generated
- `403 Forbidden` — No valid API key, not localhost before one exists, or a
  service token already exists

#### `POST /auth/rotate-service-token`

Replaces the service token. Needs the API key, or localhost before one exists.

**Response (200):**
```json
{
  "service_token": "flake-sting-svc-...",
  "message": "Store this replacement service token for HiveCore or other PatchHive service callers — it won't be shown again"
}
```

**Status codes:**
- `200 OK` — Token rotated
- `403 Forbidden` — No valid API key, or not localhost before one exists
- `409 Conflict` — Service auth not yet configured

### Protected Endpoints (Auth Required)

#### `GET /overview`

Returns product overview with aggregate counts and recent scans.

**Response (200):**
```json
{
  "product": "FlakeSting by PatchHive",
  "tagline": "Detect, isolate, and explain flaky CI patterns before unreliable checks erode team trust.",
  "counts": {
    "scans": 42,
    "repos": 5,
    "flaky_signals": 128,
    "quarantine_candidates": 17
  },
  "recent_scans": [
    {
      "id": "uuid-...",
      "repo": "owner/repo",
      "branch": "main",
      "workflow_name": "CI",
      "summary": "FlakeSting found 3 flaky signals...",
      "flaky_signals": 3,
      "quarantine_candidates": 1,
      "created_at": "2026-06-28T10:00:00+00:00",
      "trend": {
        "status": "rising",
        "compared_to_scan_id": "uuid-...",
        "compared_to_created_at": "2026-06-27T10:00:00+00:00",
        "flaky_signal_delta": 1,
        "quarantine_delta": 0,
        "rerun_delta": 2,
        "new_signal_count": 2,
        "cleared_signal_count": 1,
        "new_signals": ["CI · test-linux / Run tests"],
        "cleared_signals": ["CI · test-macos / lint"]
      }
    }
  ]
}
```

#### `GET /history`

Returns scan history (most recent 30 scans).

**Response (200):** `Vec<HistoryItem>` — identical shape to `recent_scans` above.

#### `GET /history/:id`

Returns a single scan's full detail by ID.

**Response (200):** FlakeScanResult (see scan response below).

**Status codes:**
- `200 OK` — Scan found
- `404 Not Found` — Scan not found

#### `GET /runs`

Returns scan history formatted as HiveCore contract `ProductRunsResponse`
(most recent 30 scans).

**Response (200):**
```json
{
  "schema_version": "patchhive.product.contract.v1",
  "product_slug": "flake-sting",
  "runs": [
    {
      "id": "uuid-...",
      "lifecycle_status": "completed",
      "status": "unknown",
      "title": "owner/repo",
      "summary": "FlakeSting found 2 flaky signals across the last 25 matching workflow runs. ...",
      "created_at": "2026-06-28T10:00:00+00:00",
      "updated_at": "",
      "detail_path": "/runs/uuid-...",
      "raw": { ... }
    }
  ],
  "unreadable_runs": 0
}
```

`status` is always `"unknown"` here, because a FlakeSting scan has no status of its
own. `lifecycle_status` says whether it finished.

#### `GET /runs/:id`

Alias for `/history/:id`. Returns a single scan's full detail.

**Response (200):** FlakeScanResult (see scan response below).

**Status codes:**
- `200 OK` — Scan found
- `404 Not Found` — Scan not found

#### `POST /scan/github/actions`

Initiates a new flake scan against a GitHub repository's Actions history.
This is the main product action.

**Request body:**
```json
{
  "repo": "owner/repo-name",
  "branch": "main",
  "workflow_name": "CI",
  "lookback_runs": 25
}
```

| Field | Type | Default | Description |
|-------|------|---------|-------------|
| `repo` | `string` | `""` (required) | Repository in `owner/name` format. |
| `branch` | `string` | `""` | Branch filter. Empty = all branches. The result then shows the branch of the newest run, and trends compare by that. |
| `workflow_name` | `string` | `""` | Workflow name filter (case-insensitive substring). Empty = all workflows. |
| `lookback_runs` | `number` | `25` | Number of recent workflow runs to fetch (clamped 5–40). The workflow filter and the check for finished runs come after that. |

**Response (200):** FlakeScanResult

```json
{
  "id": "uuid-...",
  "created_at": "2026-06-28T10:00:00+00:00",
  "repo": "owner/repo-name",
  "branch": "main",
  "workflow_name": "CI",
  "summary": "FlakeSting found 2 flaky signals across the last 25 matching workflow runs. Strongest suspect: step `Run tests` inside `test-linux` in workflow `CI` failed 3 times and passed 8 times on unchanged code.",
  "metrics": {
    "workflow_runs": 25,
    "completed_runs": 25,
    "successful_runs": 21,
    "failed_runs": 4,
    "rerun_like_runs": 3,
    "flaky_signals": 2,
    "quarantine_candidates": 1
  },
  "signals": [
    {
      "key": "step:CI:test-linux:Run tests",
      "kind": "step",
      "status": "quarantine",
      "score": 100,
      "workflow_name": "CI",
      "job_name": "test-linux",
      "step_name": "Run tests",
      "summary": "step `Run tests` inside `test-linux` in workflow `CI` failed 3 times and passed 8 times on unchanged code.",
      "failure_count": 3,
      "success_count": 8,
      "rerun_hits": 2,
      "environment_hints": [
        "Failures are clustering on `ubuntu-latest` while passes are showing up elsewhere.",
        "2 signal hits came from rerun attempts, which is a classic flake smell."
      ],
      "evidence": [
        "run #142 attempt 1 → failure on ubuntu-latest · https://github.com/owner/repo/actions/runs/142/job/1",
        "run #142 attempt 2 → success on ubuntu-22.04 · https://github.com/owner/repo/actions/runs/142/job/2"
      ]
    }
  ],
  "warnings": [],
  "same_code": true,
  "trend": {
    "status": "rising",
    "compared_to_scan_id": "uuid-previous-...",
    "compared_to_created_at": "2026-06-27T10:00:00+00:00",
    "flaky_signal_delta": 1,
    "quarantine_delta": 0,
    "rerun_delta": 1,
    "new_signal_count": 1,
    "cleared_signal_count": 0,
    "new_signals": ["CI · test-linux / Run tests"],
    "cleared_signals": []
  }
}
```

**Status codes:**
- `200 OK` — Scan completed successfully
- `400 Bad Request` — Invalid repo format (not `owner/name`)
- `403 Forbidden` — The repository is opted out, denied, or not on the allowlist
- `502 Bad Gateway` — GitHub API fetch failure
- `500 Internal Server Error` — Persistence failure

---

## Monitoring

FlakeSting's only monitoring endpoint is `GET /health`, which provides:

| Field | Type | Description |
|-------|------|-------------|
| `status` | `string` | `"ok"` or `"degraded"` |
| `version` | `string` | Product version (`0.1.0`) |
| `product` | `string` | Product display name |
| `auth_enabled` | `bool` | Whether API-key auth is configured |
| `config_errors` | `number` | Count of startup config check errors |
| `db_ok` | `bool` | Whether the SQLite schema can be read |
| `db_path` | `string` | Resolved database path |
| `github_ready` | `bool` | Whether GitHub accepted the token |
| `github` | `object` | `token_configured` and `token_verified` |
| `scan_count` | `number` | Total scans in database |
| `repo_count` | `number` | Distinct repositories scanned |
| `flaky_signal_count` | `number` | Cumulative flaky signals across all scans |
| `quarantine_candidate_count` | `number` | Cumulative quarantine candidates |
| `mode` | `string` | Always `"github-actions-flake-detection"` |

Logging is configured via `RUST_LOG`. There is no Prometheus endpoint,
no Kubernetes liveness/readiness probes, and no metrics export.

---

## Deployment

### Docker Compose

The `docker-compose.yml` runs the backend and the web page:

```yaml
services:
  backend:
    image: ghcr.io/patchhive/flakesting-backend:main
    build:
      context: ../..
      dockerfile: docker/backend-product.Dockerfile
      args: { PRODUCT_SLUG: flake-sting, BINARY_NAME: flake-sting }
    ports: ["8060:8000"]        # Container port 8000
    volumes: ["./data:/data"]
    environment:
      - FLAKE_STING_DB_PATH=/data/flake-sting.db
      - FLAKE_STING_PORT=8000
      - RUST_LOG=info
    env_file: [.env]
    restart: unless-stopped

  frontend:
    image: ghcr.io/patchhive/flakesting-frontend:main
    build:
      context: ../..
      dockerfile: products/flake-sting/frontend/Dockerfile
    ports: ["5179:8080"]
    depends_on: [backend]
    restart: unless-stopped
```

Images are pulled from `ghcr.io/patchhive/`. Pull policy, image name, and
tags are configurable via environment variables:
- `PATCHHIVE_FLAKE_STING_BACKEND_IMAGE`
- `PATCHHIVE_FLAKE_STING_FRONTEND_IMAGE`
- `PATCHHIVE_IMAGE_TAG` (default: `main`)
- `PATCHHIVE_IMAGE_PULL_POLICY` (default: `missing`)
- `PATCHHIVE_BACKEND_UID` / `PATCHHIVE_BACKEND_GID` (default: `10001`;
  `./data` must belong to that user)

**Note:** There is no Kubernetes/Helm deployment configuration. Besides Compose,
FlakeSting can run as part of Tendwright or as one image that you build yourself:
see [Image Distribution](../image-distribution.md).

### Resource Requirements

- **Backend:** Minimal — single binary with bundled SQLite. Tested with 256 MB
  RAM.
- **Frontend:** Static web app served via container. Minimal overhead.
- **Database:** SQLite file storage. Size depends on scan history retention.

---

## Troubleshooting

| Issue | Diagnosis | Resolution |
|-------|-----------|------------|
| **Auth failures on API calls** | `503` on protected routes means that no key exists yet. `401` means that the key is wrong. | For `503`, set `FLAKE_STING_API_KEY_HASH` or generate a key via `POST /auth/generate-key` from localhost. |
| **GitHub API errors** | `502 Bad Gateway` on `/scan/github/actions`. | Check that GitHub accepts `PATCHHIVE_GITHUB_TOKEN_RO` (startup checks) and that it has `public_repo`, or `repo` for a private repository. |
| **Rate limiting** | Slow scans or GitHub errors for public repos. | Configure a GitHub token to get higher rate limits. |
| **No signals found** | Summary says "did not find a test that both failed and passed on the same code". | Often good news: a test that is simply broken is not a flake. Otherwise increase `lookback_runs` (max 40). Verify job/step names match test-like keywords. Try without `workflow_name` and `branch` filters. With a workflow filter, fewer runs are read. |
| **Empty scan results** | `workflow_runs` is 0. | Repository may have no completed workflow runs. Check repo name format (`owner/name`). |
| **Database issues** | Health endpoint shows `db_ok: false`. | Verify `FLAKE_STING_DB_PATH` is writable. Check disk space. |
| **Auth bootstrap** | `POST /auth/generate-key` returns 403. | Call it on the same machine: `curl -X POST http://localhost:8060/auth/generate-key`. It also answers 403 when a key exists, and in Docker ([#103](https://github.com/patchhive/tendwright/issues/103)), where you set the key before the first start with `./scripts/set-suite-api-key.sh --products flake-sting --no-suite`. |

### Debugging

- Enable verbose logging: `RUST_LOG=debug`
- Check startup checks: `GET /startup/checks`
- Verify service state: `GET /health`
- Examine a specific scan: `GET /history/:id`
- Direct database inspection: `sqlite3 flake-sting.db "SELECT * FROM flake_scans;"`

---

## Related Products

- **HiveCore** — Can surface FlakeSting health, capabilities, run history, and
  CI-trust pressure. Service dispatch paths (`/scan/github/actions`) allow
  HiveCore to trigger scans remotely via the `X-PatchHive-Service-Token` auth
  mechanism.
- **MergeKeeper** (future) — Can use FlakeSting output to avoid over-trusting
  flaky checks during merge validation.

---

## Standalone Repository

The PatchHive monorepo is the source of truth for FlakeSting development. The
standalone [`patchhive/flakesting`](https://github.com/patchhive/flakesting)
repository is an exported mirror of this directory.

---

## Current Status

- **Version:** `0.1.0`
- **Mode:** `github-actions-flake-detection` (single CI provider)
- **Auth:** API key (required; the first one is created from localhost) + optional
  service token
- **Storage:** SQLite (single file, no external database)
- **CI platforms:** GitHub Actions only
- **Deployment:** Docker Compose, Tendwright, or a self-built image (no Kubernetes/Helm)
- **Observability:** Single `/health` endpoint with status + counters.
  No Prometheus, no metrics export, no structured log correlation IDs.
