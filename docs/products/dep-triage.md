# DepTriage

<p align="center">
  <img src="../assets/patchhive3.png" width="120" alt="PatchHive logo" />
</p>

DepTriage turns dependency update noise into a ranked engineering queue. It reads open dependency pull requests, optionally folds in Dependabot alerts, groups activity by package, and recommends `update now`, `watch`, or `ignore for now` — without any AI for the first loop.

DepTriage is mounted in the shared PatchHive backend for suite mode, while the
standalone backend wrapper remains available. It has its own frontend, SQLite
tables, GitHub API integration, and a dedicated exported repo at
[`patchhive/deptriage`](https://github.com/patchhive/deptriage).

---

## Product Role

DepTriage is dependency-triage-first. It helps teams spend attention on updates that matter instead of treating every dependency pull request as equally urgent.

Many dependency PRs are bot-managed (Dependabot, Renovate) and monotonous. DepTriage overlays security alerts when available, groups overlapping PRs targeting the same package, and scores each group by urgency, staleness, runtime impact, and security severity. The output is a queue a human can act on without reading forty individual PRs.

---

## Core Workflow

```
Operator / HiveCore
    │
    │  POST /scan/github/dependencies { repo, pr_limit, include_alerts }
    ▼
DepTriage Backend
    │
    ├── 1. Fetch open pull requests for repo (pr_limit, sorted by updated desc)
    ├── 2. For each PR, fetch changed files
    ├── 3. Filter to dependency PRs (keyword match + manifest-only heuristics)
    ├── 4. Analyze each dependency PR (ecosystem, package name, version range, source tool)
    ├── 5. Optionally fetch every open Dependabot alert
    ├── 6. Group related PRs and alerts by package (ecosystem:package key)
    ├── 7. Score each group: severity, update kind, runtime impact, staleness, multiplicity
    ├── 8. Recommend per group: update_now / watch / ignore_for_now
    ├── 9. Sort groups by priority (recommendation → score → stale_days → name)
    ├── 10. Persist full scan result to SQLite
    └── 11. Return TriageScanResult as JSON
```

---

## Inputs

### Request Body (`POST /scan/github/dependencies`)

```json
{
  "repo": "patchhive/tendwright",
  "pr_limit": 25,
  "include_alerts": true
}
```

| Field | Type | Default | Description |
|---|---|---|---|
| `repo` | string | `""` | Repository in `owner/name` format **(required)** |
| `pr_limit` | number | `25` | Max open PRs to fetch (clamped 5–60) |
| `include_alerts` | boolean | `true` | Whether to fetch Dependabot alerts |

---

## Outputs

### Response (`TriageScanResult`)

```json
{
  "id": "550e8400-e29b-41d4-a716-446655440000",
  "created_at": "2026-06-28T10:30:00Z",
  "repo": "patchhive/tendwright",
  "summary": "DepTriage ranked 5 dependency items for `patchhive/tendwright`: 2 update now, 1 watch, 2 ignore for now. Highest urgency: lodash is currently marked `update now` because DepTriage saw high severity alert, patch version jump, runtime impact.",
  "metrics": {
    "scanned_pull_requests": 20,
    "dependency_pull_requests": 4,
    "open_alerts": 2,
    "tracked_items": 5,
    "update_now": 2,
    "watch": 1,
    "ignore_for_now": 2,
    "runtime_updates": 3,
    "major_updates": 0
  },
  "items": [
    {
      "key": "npm:lodash",
      "package_name": "lodash",
      "ecosystem": "npm",
      "recommendation": "update_now",
      "score": 82,
      "update_kind": "patch",
      "runtime_impact": "runtime",
      "source": "pull request + alert",
      "summary": "lodash is currently marked `update now` because DepTriage saw high severity alert, patch version jump, runtime impact.",
      "reasons": [
        "Open high severity alert is attached to this dependency.",
        "This looks like a bot-managed patch update touching 2 manifests.",
        "Security severity for this dependency is high.",
        "This update has been sitting open for about 14 days."
      ],
      "manifests": ["package.json", "yarn.lock"],
      "changed_paths": ["package.json", "yarn.lock"],
      "stale_days": 14,
      "pull_requests": [
        {
          "number": 142,
          "title": "Bump lodash from 4.17.20 to 4.17.21",
          "html_url": "https://github.com/patchhive/tendwright/pull/142",
          "updated_at": "2026-06-14T08:00:00Z",
          "author": "dependabot[bot]",
          "source_tool": "dependabot",
          "from_version": "4.17.20",
          "to_version": "4.17.21",
          "update_kind": "patch",
          "manifest_paths": ["package.json", "yarn.lock"],
          "changed_paths": ["package.json", "yarn.lock"]
        }
      ],
      "alerts": [
        {
          "number": 42,
          "package_name": "lodash",
          "ecosystem": "npm",
          "severity": "high",
          "summary": "Prototype Pollution in lodash",
          "html_url": "https://github.com/patchhive/tendwright/security/dependabot/42",
          "created_at": "2026-06-01T12:00:00Z",
          "vulnerable_version_range": "< 4.17.21",
          "first_patched_version": "4.17.21"
        }
      ],
      "evidence": [
        "PR #142 · Bump lodash from 4.17.20 to 4.17.21 (4.17.20 → 4.17.21)",
        "Dependabot alert #42 · Prototype Pollution in lodash"
      ]
    }
  ],
  "warnings": [
    "Could not inspect changed files for PR #150: GitHub GET /repos/patchhive/tendwright/pulls/150/files -> 403 Forbidden [forbidden]: ..."
  ]
}
```

### Recommendation Buckets

| Bucket | Score Condition | Meaning |
|---|---|---|
| `update_now` | Critical/high severity alert, OR score ≥ 55 | High urgency — update ASAP |
| `watch` | Score ≥ 36 OR (major update AND runtime/mixed impact) | Monitor — needs attention soon |
| `ignore_for_now` | Below thresholds | Can wait. The summary says "safe defer" only when the package was checked against Dependabot alerts |

### Score Calculation

```
score = severity_score
       + update_kind_score
       + runtime_impact_score
       + staleness_score
       + multiplicity_bonus
       clamped to maximum 100
```

| Factor | Values |
|---|---|
| Severity | critical=70, high=56, moderate/medium=34, low=18, none=0 |
| Update kind | major=24, minor=12, patch=5, unknown=8 |
| Runtime impact | runtime=14, mixed=10, ci=4, tooling=2, unknown=0 |
| Staleness | ≥30 days=12, ≥14 days=7, ≥7 days=3, <7 days=0 |
| Multi PR bonus | >1 PRs = +8, >1 alerts = +6, >3 manifests = +4 |

### Summary Strings

When no items are found, the summary explains the reason:
- Dependabot permissions blocked: explains the permission gap
- Dependabot token missing: explains alerts were skipped
- Token rejected: asks you to check the token
- Dependabot alerts disabled: says alert pressure is unavailable
- Other warnings: explains sources were unreadable
- Clean: explains no dependency PRs or alerts were found

---

## Safety Boundary

DepTriage is read-only in the MVP. It does **not**:
- Merge dependency pull requests
- Change dependency files or lockfiles
- Dismiss or close alerts
- Open follow-up issues
- Rewrite update configuration

Its job is to turn dependency update noise into an explainable queue a human can act on. Future execution should flow through RepoReaper and TrustGate.

It scans no repository that is on the public opt-out list or excluded by the suite's shared
repository lists. Alone, it has only the public list, which it reads when it starts and every
five minutes. `PATCHHIVE_OPT_OUT_LIST=off` stops that.

---

## Unified Backend Mode

DepTriage runs inside `services/patchhive-backend`, like every other product. In suite
mode, the page talks to the unified backend route instead of a separate DepTriage
backend service:

```bash
# Terminal 1
PATCHHIVE_PRODUCTS=dep-triage \
PATCHHIVE_BIND_ADDR=127.0.0.1:8100 \
cargo run --manifest-path services/patchhive-backend/Cargo.toml

# Terminal 2
npm --prefix products/dep-triage/frontend install
npm --prefix products/dep-triage/frontend run dev
```

The page's default API base is:

```text
http://127.0.0.1:8100/api/products/dep-triage
```

The standalone backend at `products/dep-triage/backend` is a thin launcher
around the same product module mounted by the unified backend.

Local launch caveat: `DEP_TRIAGE_SERVICE_TOKEN_HASH` can contain a scoped
service-token JSON record. If the unified backend is started by shell-sourcing
`products/dep-triage/.env`, unquoted JSON can be flattened by the shell and
treated as a legacy token string. API-key login still works for browser testing,
but HiveCore service-token pairing should use a properly quoted/exported value,
the program's own `.env` loading, or a regenerated scoped service
token before depending on service dispatch.

---

## Web page

The page has four sections: Triage, History, Checks and Scan settings. It has:

- repository and pull-request-limit validation, plus best-effort Dependabot
  enrichment that is disabled with guidance until GitHub is verified;
- an upgrade plan in three lanes (today, keep an eye on it, leave it), with the
  size of each version step;
- a table of the files that two or more open upgrades change;
- every upgrade in one list, with search, recommendation/ecosystem/impact
  filters, four sort orders and saved views;
- complete per-package evidence including reasons, manifests, changed paths,
  every dependency PR, every Dependabot alert, update metadata, runtime impact,
  staleness, and source links;
- copyable Markdown scan summaries carrying PatchHive attribution, normalized
  scan warnings, and explicit GitHub security-permission guidance;
- filterable, sortable, saved-view history with full scan restoration;
- complete metrics, startup checks, database/auth/GitHub state, and the
  read-only safety boundary in Checks and Scan settings; and
- the suite-wide persisted light/dark theme and specialist footer identity.

---

## API Endpoints

| Method | Path | Auth | Description |
|---|---|---|---|
| `GET` | `/capabilities` | Public | Advertises DepTriage's capabilities to HiveCore |
| `GET` | `/health` | Public | Service health, DB status, GitHub token readiness, scan counts |
| `GET` | `/startup/checks` | Public | Logged startup validation results |
| `GET` | `/auth/status` | Public | Whether auth is configured and enabled |
| `POST` | `/auth/login` | Public | Verify an API key |
| `POST` | `/auth/generate-key` | Localhost only | Generate first API key (one-shot) |
| `POST` | `/auth/generate-service-token` | API key (localhost before a key exists) | Generate first service token for HiveCore |
| `POST` | `/auth/rotate-service-token` | API key (localhost before a key exists) | Rotate service token |
| `GET` | `/overview` | API key | Product overview with aggregated counts and recent scans |
| `GET` | `/history` | API key | Recent 30 scan summaries |
| `GET` | `/history/:id` | API key | Full scan result by ID |
| `GET` | `/runs` | API key / Service token | The same 30 scans as `/history`, in the HiveCore run format |
| `GET` | `/runs/:id` | API key / Service token | Same as `/history/:id` (for HiveCore compatibility) |
| `POST` | `/scan/github/dependencies` | API key / Service token | Run a dependency triage scan |

### Auth

- **An API key is required.** Generate the first one, or set `DEP_TRIAGE_API_KEY_HASH`. Until there is a key or a service token, every endpoint that is not public answers 503.
- **Service token auth** for HiveCore dispatch. Enabled by generating a token with `POST /auth/generate-service-token`. It may call only `/scan/github/dependencies`, and `GET /runs` and `/runs/{id}`.
- **Service-token env format:** quote JSON service-token records when exporting
  them through a shell. Unquoted JSON may be parsed as a legacy string during
  local unified-backend tests.
- Public paths: `/health`, `/auth/*`, `/capabilities`, `/startup/checks`.
- The first API key can be created only from localhost, or with `PATCHHIVE_ALLOW_REMOTE_BOOTSTRAP=true`.
- Unauthorized message: `"Unauthorized — provide X-API-Key or X-PatchHive-Service-Token."`

### Endpoint Details

#### `GET /capabilities`

```json
{
  "schema_version": "patchhive.product.contract.v1",
  "product_slug": "dep-triage",
  "display_name": "DepTriage",
  "version": "0.1.0",
  "standalone": true,
  "hivecore": { "can_launch": true, "can_start_runs": true, "can_list_runs": true, "can_read_run_detail": true, "can_apply_settings": false },
  "routes": { "health": "/health", "startup_checks": "/startup/checks", "capabilities": "/capabilities", "runs": "/runs", "run_detail_template": "/runs/{id}" },
  "operating_modes": { "triggers": ["operator", "orchestration"], "target_selection": ["direct"] },
  "actions": [
    {
      "id": "scan_github_dependencies",
      "label": "Scan GitHub dependencies",
      "method": "POST",
      "path": "/scan/github/dependencies",
      "description": "Rank dependency PRs and alerts into update, watch, and ignore decisions.",
      "starts_run": true,
      "destructive": false,
      "effect": { "kind": "writes_local_state" },
      "approval": "automatic",
      "read_only": false,
      "mutating": true,
      "requires_approval": false,
      "opens_pr": false,
      "required_scopes": ["actions:dispatch"],
      "credential_requirements": ["github:pull_requests:read", "github:dependabot:read"],
      "operating_modes": { "triggers": ["operator", "orchestration"], "target_selection": ["direct"] }
    }
  ],
  "links": [
    { "id": "overview", "label": "Overview", "path": "/overview" },
    { "id": "history", "label": "History", "path": "/history" }
  ]
}
```

#### `GET /health`

```json
{
  "status": "ok",
  "version": "0.1.0",
  "product": "DepTriage by PatchHive",
  "auth_enabled": true,
  "config_errors": 0,
  "db_ok": true,
  "db_path": "dep-triage.db",
  "github_ready": true,
  "github": { "token_configured": true, "token_verified": true },
  "scan_count": 23,
  "repo_count": 5,
  "tracked_item_count": 142,
  "update_now_count": 12,
  "watch_count": 48,
  "ignore_count": 82,
  "mode": "dependency-triage"
}
```

Status is `"degraded"` when `config_errors > 0` or `db_ok` is `false`, otherwise `"ok"`.

#### `GET /overview`

```json
{
  "product": "DepTriage by PatchHive",
  "tagline": "Turn dependency noise into a queue teams can actually act on.",
  "counts": {
    "scans": 23,
    "repos": 5,
    "tracked_items": 142,
    "update_now": 12,
    "watch": 48,
    "ignore_for_now": 82
  },
  "recent_scans": [
    { "id": "...", "repo": "patchhive/tendwright", "summary": "...", "tracked_items": 5, "update_now": 2, "watch": 1, "ignore_for_now": 2, "created_at": "2026-06-28T10:30:00Z" }
  ]
}
```

#### `GET /history`

Returns up to 30 `HistoryItem` records (most recent first):

```json
[
  {
    "id": "550e8400-e29b-41d4-a716-446655440000",
    "repo": "patchhive/tendwright",
    "summary": "DepTriage ranked 5 dependency items...",
    "tracked_items": 5,
    "update_now": 2,
    "watch": 1,
    "ignore_for_now": 2,
    "created_at": "2026-06-28T10:30:00Z"
  }
]
```

#### `GET /history/:id`

Returns the full `TriageScanResult` for the given ID. Returns `404` with `{"error": "DepTriage scan not found"}` when the ID doesn't exist.

#### `GET /startup/checks`

```json
{
  "checks": [
    { "level": "info", "msg": "DepTriage SQLite database: dep-triage.db. Back up this file with any matching -wal and -shm files before manual migrations or cleanup." },
    { "level": "info", "msg": "API-key auth is enabled for DepTriage." },
    { "level": "ok", "msg": "GitHub accepted the configured token. ...", "code": "github_token", "status": "verified" },
    { "level": "info", "msg": "DepTriage is read-only in the MVP. ..." },
    { "level": "info", "msg": "DepTriage turns dependency update noise into update-now, watch, and ignore-for-now queues without requiring AI for the first loop." },
    { "level": "ok", "msg": "The public opt-out list is from ...", "code": "public_opt_out_list", "status": "current" }
  ]
}
```

#### `POST /scan/github/dependencies`

Accepts `ScanRequest` JSON body (see Inputs section). Returns `TriageScanResult` (see Outputs section).

| Status | Meaning |
|---|---|
| 200 | Scan completed successfully |
| 400 | Invalid repo format (must be `owner/name`) |
| 403 | The repository is opted out, denied, or not on the allowlist |
| 502 | Upstream GitHub API failure |
| 500 | Database persistence failure |

#### Auth Endpoints

All auth endpoints return JSON responses with appropriate messages:

- **`POST /auth/login`**: `{"ok": true, "auth_enabled": true, "auth_configured": true}`. Returns `503` if auth not enabled, `401` if invalid key.
- **`POST /auth/generate-key`**: `{"api_key": "...", "message": "Store this — it won't be shown again"}`. Returns error if auth already configured.
- **`POST /auth/generate-service-token`**: `{"service_token": "...", "message": "Store this for HiveCore or other PatchHive service callers — it won't be shown again"}`. Returns error if service auth already configured.
- **`POST /auth/rotate-service-token`**: `{"service_token": "...", "message": "Store this replacement service token for HiveCore or other PatchHive service callers — it won't be shown again"}`. Returns error if service auth not configured.
- **`GET /auth/status`**: Returns current auth configuration state.

---

## Configuration

| Variable | Default | Description |
|---|---|---|
| `DEP_TRIAGE_PORT` | `8070` | Backend HTTP port |
| `DEP_TRIAGE_DB_PATH` | `dep-triage.db` | SQLite database file path. Ignored when `PATCHHIVE_DB_PATH` is set, as in the unified backend |
| `DEP_TRIAGE_DB_POOL_SIZE` | `PATCHHIVE_DB_POOL_SIZE`, or `4` | SQLite connection pool size |
| `DEP_TRIAGE_API_KEY_HASH` | — | SHA-256 hash, in hex, of the operator API key. Without it, generate the first key on the page |
| `DEP_TRIAGE_SERVICE_TOKEN_HASH` | — | Service-token record, written by `POST /auth/generate-service-token` (optional). A SHA-256 hash set by hand also works, but its token can only read runs |
| `PATCHHIVE_GITHUB_TOKEN_RO` | — | GitHub personal access token for API calls (recommended) |
| `PATCHHIVE_ALLOW_REMOTE_BOOTSTRAP` | — | `true` lets anyone who can reach the port create the first key |
| `RUST_LOG` | `info` | Logging level |

DepTriage also reads the shared settings in
[CONFIGURATION_STANDARDS.md](../CONFIGURATION_STANDARDS.md#shared--suite-level-variables): listen
address, CORS, proxy trust, rate limits, database, settings file and the public opt-out list.

### GitHub Token Scope

Use `public_repo` for public repositories or `repo` for private repositories. Add `security_events` when Dependabot alert enrichment is required.

DepTriage uses the suite-wide classic PAT. Reading pull requests is enough for the base product loop. Dependabot alert reads need the matching security permission; without that access, DepTriage still scores dependency pull requests and reports the limitation clearly.

---

## Technical Architecture

### Service Layout

```
dep-triage/
├── backend/
│   └── src/
│       ├── main.rs             ── Loads settings, starts the server
│       ├── lib.rs              ── Router, auth settings, startup
│       ├── models.rs           ── Request/response types (ScanRequest, TriageScanResult,
│                                   DependencyTriageItem, DependencyPullRef, DependencyAlertRef,
│                                   TriageMetrics, HistoryItem, OverviewPayload, OverviewCounts)
│       ├── db.rs               ── SQLite persistence (scans, history, overview)
│       ├── github.rs           ── GitHub API integration (PRs, PR files, Dependabot alerts)
│       ├── state.rs            ── Shared AppState (reqwest Client)
│       ├── startup.rs          ── Config validation checks
│       └── pipeline/
│           ├── routes.rs       ── All route handlers (health, auth, scan, history, overview), saves the scan
│           ├── analysis.rs     ── Dependency PR analysis, Builder state machine
│           ├── scoring.rs      ── Scan orchestration, grouping, scoring, recommendations
│           └── utils.rs        ── Version parsing, ecosystem inference, manifest detection,
│                                   severity ranking, stale-day calculation, repo validation
├── frontend/                   ── Web page (Vite dev port 5180)
├── docker-compose.yml          ── Docker deployment (backend and web page)
├── .env.example                ── Configuration template
└── README.md                   ── Product README
```

### Dependencies

- **Axum** — HTTP server and routing
- **patchhive-product-core** — Auth macros, SQLite pool, startup checks, rate limiting, CORS
- **patchhive-github-data** — Shared GitHub API client, pull request/file data models
- **patchhive-github-security** — Shared Dependabot alert data models
- **reqwest** — HTTP client to GitHub REST API
- **rusqlite** — SQLite driver
- **serde / serde_json** — Serialization
- **chrono** — Timestamp handling and stale-day calculation
- **uuid** — Scan result IDs
- **tokio** — Async runtime
- **tracing** — Structured logging
- **once_cell** — Lazy static initialization

### Data Flow

```
                     POST /scan/github/dependencies { repo, pr_limit, include_alerts }
                                         │
                                         ▼
                              ┌─────────────────────┐
                              │  github::fetch_      │
                              │  pull_requests()     │  ── GitHub API: GET /repos/{repo}/pulls
                              └─────────┬───────────┘
                                        │
                                        ▼
                       For each PR ──► github::fetch_pull_files()
                                        │
                                        ▼
                              ┌─────────────────────┐
                              │  looks_like_         │  ── Keyword + manifest heuristic
                              │  dependency_pr()     │
                              └─────────┬───────────┘
                                        │ (dependency PRs only)
                                        ▼
                              ┌─────────────────────┐
                              │  analyze_pull()      │  ── Extract package name, ecosystem,
                              └─────────┬───────────┘     update kind, versions, source tool
                                        │
                                        ▼
                     ┌──────────────────────────────────────┐
                     │  github::fetch_dependabot_alerts()    │  ── (if include_alerts)
                     └─────────────────┬────────────────────┘
                                       │
                                       ▼
                              ┌─────────────────────┐
                              │  Group by            │  ── Key: ecosystem:package
                              │  ecosystem:package   │
                              └─────────┬───────────┘
                                        │
                                        ▼
                              ┌─────────────────────┐
                              │  Score + Recommend   │  ── Severity, update kind, runtime,
                              └─────────┬───────────┘     staleness, multiplicity → score
                                        │                 → update_now / watch / ignore_for_now
                                        ▼
                              ┌─────────────────────┐
                              │  Sort by priority    │  ── recommendation → score → stale → name
                              └─────────┬───────────┘
                                        │
                                        ▼
                              ┌─────────────────────┐
                              │  Persist to SQLite   │  ── dep_triage_scans table
                              └─────────┬───────────┘
                                        │
                                        ▼
                             Return TriageScanResult JSON
```

### Manifest Detection

DepTriage detects dependency ecosystems by inspecting changed file paths. Supported ecosystems:

| Ecosystem | Manifest Files | Runtime Impact |
|---|---|---|
| npm | `package.json`, `package-lock.json`, `yarn.lock`, `pnpm-lock.yaml`, `bun.lock`, `bun.lockb` | runtime |
| cargo | `Cargo.toml`, `Cargo.lock` | runtime |
| python | `requirements.txt`, `requirements-dev.txt`, `requirements-test.txt`, `pyproject.toml`, `poetry.lock`, `Pipfile`, `Pipfile.lock`, `uv.lock`, `setup.py`, `setup.cfg` | runtime |
| ruby | `Gemfile`, `Gemfile.lock` | runtime |
| gomod | `go.mod`, `go.sum` | runtime |
| maven | `pom.xml`, `build.gradle`, `build.gradle.kts`, `gradle.properties`, `gradle.lockfile` | runtime |
| composer | `composer.json`, `composer.lock` | runtime |
| hex | `mix.exs`, `mix.lock` | runtime |
| nuget | `Directory.Packages.props`, `packages.config` | runtime |
| github-actions | `.github/workflows/*` | ci |

GitHub uses other names on alerts, such as `pip`, `rust`, `go` and `rubygems`. DepTriage
translates them to the names above, so an alert joins the pull request that fixes it.
Package names are compared the way each registry compares them: PyPI treats `-`, `_` and
`.` as the same, and npm does not.

### Package Name Inference

DepTriage extracts the package name from PR title text using markers (`bump`, `update`, `upgrade`), falling back to the PR body, then to manifest filename (`package.json`, `Cargo.toml`, `pyproject.toml`).

### Source Tool Detection

DepTriage identifies the automation tool from PR content:
- **dependabot**: title/body contains "dependabot"
- **renovate**: title/body contains "renovate"
- **manual**: anything else

---

## Monitoring

### Health Endpoint (`GET /health`)

```json
{
  "status": "ok",
  "version": "0.1.0",
  "product": "DepTriage by PatchHive",
  "auth_enabled": true,
  "config_errors": 0,
  "db_ok": true,
  "db_path": "dep-triage.db",
  "github_ready": true,
  "github": { "token_configured": true, "token_verified": true },
  "scan_count": 23,
  "repo_count": 5,
  "tracked_item_count": 142,
  "update_now_count": 12,
  "watch_count": 48,
  "ignore_count": 82,
  "mode": "dependency-triage"
}
```

### Overview Endpoint (`GET /overview`)

```json
{
  "product": "DepTriage by PatchHive",
  "tagline": "Turn dependency noise into a queue teams can actually act on.",
  "counts": {
    "scans": 23,
    "repos": 5,
    "tracked_items": 142,
    "update_now": 12,
    "watch": 48,
    "ignore_for_now": 82
  },
  "recent_scans": [
    { "id": "...", "repo": "...", "summary": "...", "tracked_items": 5, "update_now": 2, "watch": 1, "ignore_for_now": 2, "created_at": "..." }
  ]
}
```

### Key Metrics

| Metric | Source | What it tells you |
|---|---|---|
| `scan_count` | DB | Total dependency scans performed |
| `update_now / watch / ignore_for_now` | DB | Recommendation distribution — high `ignore_for_now` rate may indicate healthy dependency posture or stale scans |
| `github_ready` | Startup checks | Whether GitHub accepted the token |
| `config_errors` | Startup checks | Count of failed startup validations |
| `tracked_item_count` | DB | Total dependency items tracked across all scans |
| `open_alerts` | Scan result | Total Dependabot security alerts associated with tracked items |

---

## Deployment

### Local Development

```bash
cd products/dep-triage
[ -e .env ] || cp .env.example .env
# Edit .env: set PATCHHIVE_GITHUB_TOKEN_RO and optionally configure auth
../../scripts/set-suite-api-key.sh --products dep-triage --no-suite   # asks for the key you sign in with
mkdir -p data && sudo chown 10001:10001 data   # the container runs as this user
docker compose up --build
```

[Running one product alone](README.md#running-one-product-alone) explains the extra steps.

Split backend and frontend:

```bash
# Terminal 1
cd products/dep-triage/backend
[ -e .env ] || cp ../.env.example .env
cargo run

# Terminal 2
cd products/dep-triage/frontend
npm install
VITE_API_URL=http://127.0.0.1:8070 npm run dev
```

| Layer | URL |
|---|---|
| Backend | `http://localhost:8070` |
| Frontend | `http://localhost:5180` |

Backend: `http://localhost:8070`
Frontend: `http://localhost:5180`

### Docker

The `docker-compose.yml` runs the backend and the web page:

```yaml
services:
  backend:         # image: ghcr.io/patchhive/deptriage-backend
    ports: ["8070:8000"]  # container port 8000, mapped to 8070
    volumes: [./data:/data]
    environment:
      - DEP_TRIAGE_DB_PATH=/data/dep-triage.db
      - DEP_TRIAGE_PORT=8000
    env_file: [.env]

  frontend:        # image: ghcr.io/patchhive/deptriage-frontend
    ports: ["5180:8080"]
```

For production deployment:

1. Set `PATCHHIVE_GITHUB_TOKEN_RO` with appropriate scopes
2. Set `DEP_TRIAGE_API_KEY_HASH` before the first start (`./scripts/set-suite-api-key.sh --products dep-triage --no-suite`)
3. Generate a service token with `POST /auth/generate-service-token` if HiveCore must start scans
4. Keep `./data` (Compose) or the file in `DEP_TRIAGE_DB_PATH` on persistent storage

---

## Troubleshooting

| Symptom | Likely Cause | Check |
|---|---|---|
| `502 BAD_GATEWAY` on scan | GitHub API is unreachable or token invalid | Verify `PATCHHIVE_GITHUB_TOKEN_RO` is set and valid; check GitHub API rate limits |
| Scan returns zero items | No dependency PRs or alerts detected for the repo | Verify repo is correct `owner/name` format; check that dependency PRs are open and use recognized keywords |
| Dependabot alerts not appearing | Token can't read Dependabot alerts, `include_alerts` is `false`, or alerts are turned off for the repository on GitHub | Set `include_alerts: true` (on the page it starts unticked) and add the `security_events` scope |
| `400 BAD_REQUEST` on scan | `repo` field is not in `owner/name` format | Ensure the repo string has exactly one `/` separator |
| `404 NOT_FOUND` on history | Scan ID doesn't exist | Check the ID. Scans are never deleted, so a missing one was not saved, or is in another database file |
| Auth errors on `/scan/github/dependencies` | Service token missing, replaced, or a hash set by hand (403) | `/auth/generate-service-token` for a first token, `/auth/rotate-service-token` to replace one |
| `db_ok: false` | SQLite file path wrong or disk full | Check `DEP_TRIAGE_DB_PATH` and verify filesystem space |
| Consistently low scores / too many `ignore_for_now` | No high-severity alerts and no stale PRs | This is expected for repos with healthy dependency hygiene; scores increase with staleness and security pressure |
| Recommendations seem misaligned | Scoring weights may not match team risk tolerance | The scoring is deterministic — review score_item() and recommend_item() weights in scoring.rs |

### Debugging

- Enable debug logging: `RUST_LOG=debug`
- Use `GET /health` to verify service availability and token readiness
- Check `GET /startup/checks` for startup validation results
- Use `GET /history/:id` to inspect full scan results with per-item scoring details
- Query the SQLite database directly: `sqlite3 dep-triage.db "SELECT id, repo, created_at FROM dep_triage_scans ORDER BY created_at DESC LIMIT 10"`

---

## Related Products

| Product | Relationship |
|---|---|
| **HiveCore** | Primary consumer — dispatches dependency scans via service token |
| **ReleaseSentry** | Future downstream — could weigh dependency health in release readiness |
| **VulnTriage** | Parallel — security posture from different angle (code-level vs. dependency-level) |
| **RepoReaper** | Future downstream — could execute dependency migrations after DepTriage identifies update priority and operator approves |
| **TrustGate** | Future — could gate dependency update execution risk assessment |

---

## Current Status

| Area | Status |
|---|---|
| GitHub dependency PR scan | ✅ Implemented — fetch PRs, filter dependency PRs, analyze, group, score, recommend |
| Dependabot alert integration | ✅ Implemented — optional, with clear warnings when permissions are missing |
| Ecosystem detection | ✅ Implemented — 10 ecosystems via manifest detection with title/body fallback |
| Scoring engine | ✅ Implemented — severity, update kind, runtime impact, staleness, multiplicity |
| Recommendation buckets | ✅ Implemented — update_now, watch, ignore_for_now |
| Persistence & history | ✅ Implemented — full scan persistence, history listing, detail retrieval |
| Auth (API key + service token) | ✅ Implemented |
| Capabilities advertisement | ✅ Implemented — `/capabilities` endpoint for HiveCore |
| Overview API | ✅ Implemented — aggregated counts + recent scans |
| HiveCore integration | ✅ Service token dispatch |
| Web page | ✅ Implemented in `frontend/` |
| Cross-product signal export | ❌ Future — expose dependency health to ReleaseSentry, HiveCore decision engine |
| RepoReaper execution trigger | ❌ Future — auto-create PRs or merge approved updates |
| Scheduled scans | ❌ Future |
| Webhook-driven scans | ❌ Future — GitHub webhook triggers for new PRs |
| Additional scoring factors | ❌ Future — license compliance, maintainer activity, download trends |
| Slack/Teams notifications | ❌ Future — push recommendation summaries to communication channels |

---

## Standalone Repository

The PatchHive monorepo is the source of truth for DepTriage development. The standalone [`patchhive/deptriage`](https://github.com/patchhive/deptriage) repository is an exported mirror of this directory.
