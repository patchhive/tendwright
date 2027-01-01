# ReleaseSentry

ReleaseSentry checks whether a repo, product, or release candidate is actually ready to ship. It is Tendwright's release-readiness layer — the place where CI health, version and changelog drift, release blockers, and deployment surface evidence become a clear `ready`, `watch`, or `hold` decision.

ReleaseSentry runs inside the shared `patchhive-backend`, and can also run as a
standalone product. The dedicated exported repo at
[`patchhive/release-sentry`](https://github.com/patchhive/release-sentry)
should be treated as a mirror, not a second source of truth.

---

## Product Role

ReleaseSentry sits between **merge readiness** and **release execution**. It does not publish packages, push tags, deploy containers, or cut releases. It is a read-only evidence layer first: gather the facts, report the decision, let humans (or HiveCore) act on it.

```
          GitHub       RepoMemory (optional)
             │                │
             └───────┬────────┘
                     ▼
             ┌───────────────┐
             │ ReleaseSentry │
             └───────┬───────┘
                     │
                     ▼
           ready / watch / hold
                     │
                     ▼
            HiveCore / Operator
```

---

## Core Workflow

```
Operator / HiveCore
    │
    │  POST /check/github/release { repo, branch, target_version, ... }
    ▼
ReleaseSentry Backend
    │
    ├── 1. Check repository (archived/disabled/branch mismatch)
    ├── 2. Fetch releases — check tag alignment, draft status
    ├── 3. Fetch tags — look for the target tag
    ├── 4. Fetch CI workflow runs for the newest commit, and failures nobody has run again
    ├── 5. Fetch open issues — detect release blockers by label
    ├── 6. Read CHANGELOG — verify target version/tag is mentioned
    ├── 7. Scan release surface — check manifests and CI/release files
    └── 8. Ask RepoMemory for matching guardrails (if configured)
    │
    ├── Aggregate into ReleaseReadinessResult
    ├── Determine decision: ready / watch / hold
    ├── Compute score (100 — penalties)
    └── Persist to SQLite, return JSON response
```

---

## Inputs

### Request Body (`POST /check/github/release`)

```json
{
  "repo": "patchhive/tendwright",
  "branch": "main",
  "target_version": "0.2.0",
  "target_tag": "v0.2.0",
  "changelog_path": "CHANGELOG.md",
  "workflow_run_limit": 20,
  "blocker_labels": ["release-blocker", "blocker", "critical", "regression"]
}
```

| Field | Type | Default | Description |
|---|---|---|---|
| `repo` | string | — | Repository in `owner/name` format **(required)** |
| `branch` | string | repository default | Branch or tag to check |
| `target_version` | string | `""` | Version being released (e.g., `0.2.0`) |
| `target_tag` | string | derived from `target_version` | Git tag expected for the release. If empty, prepends `v` to `target_version` |
| `changelog_path` | string | `"CHANGELOG.md"` | Path to the changelog file in the repo |
| `workflow_run_limit` | number | `20` | How many of the branch's newest runs to read at once when looking for older failures (clamped 5–100). A workflow that isn't among them is looked up by itself, so this changes the number of requests and not the answer |
| `blocker_labels` | string[] | `["release-blocker", "blocker", "critical", "regression"]` | Issue labels to treat as release blockers. They match as [whole words](#5-release-blockers-key-release-blockers) |

---

## Outputs

### Response (`ReleaseReadinessResult`)

```json
{
  "id": "550e8400-e29b-41d4-a716-446655440000",
  "created_at": "2026-05-15T10:30:00Z",
  "updated_at": "2026-05-15T10:30:00Z",
  "repo": "patchhive/tendwright",
  "branch": "main",
  "target_version": "0.2.0",
  "target_tag": "v0.2.0",
  "status": "watch",
  "decision": "watch",
  "score": 92,
  "title": "patchhive/tendwright release readiness",
  "summary": "ReleaseSentry says watch `v0.2.0` for patchhive/tendwright: 6 passed, 1 warned, 0 blocked.",
  "metrics": {
    "checks": 7,
    "passed": 6,
    "warned": 1,
    "blocked": 0,
    "workflow_runs": 5,
    "workflow_successes": 4,
    "workflow_failures": 0,
    "workflow_pending": 1,
    "workflow_neutral": 0,
    "release_blockers": 0,
    "tags_seen": 42,
    "releases_seen": 18
  },
  "checks": [
    {
      "key": "repository",
      "label": "Repository",
      "status": "pass",
      "detail": "Repository is reachable and active.",
      "evidence": ["Default branch: main", "Last push: 2026-05-14T20:00:00Z"],
      "links": [{ "label": "Repository", "url": "https://github.com/patchhive/tendwright" }]
    },
    {
      "key": "release-history",
      "label": "Release History",
      "status": "pass",
      "detail": "Release `v0.2.0` is not published yet, as expected before a release. Latest release is `v0.1.9`.",
      "evidence": ["tag: v0.1.9", "draft: false", "prerelease: false", "published: 2026-05-13T00:00:00Z"],
      "links": [{ "label": "Release", "url": "https://github.com/patchhive/tendwright/releases/tag/v0.1.9" }]
    },
    {
      "key": "tags",
      "label": "Tags",
      "status": "pass",
      "detail": "Tag `v0.2.0` is not among the 42 newest tags, as expected before a release.",
      "evidence": ["v0.1.9 · a1b2c3d", "v0.1.8 · e4f5a6b", "v0.1.7 · c7d8e9f", "v0.1.6 · b1c2d3e", "v0.1.5 · f4a5b6c"],
      "links": []
    },
    {
      "key": "ci-health",
      "label": "CI Health",
      "status": "warn",
      "detail": "4 successful runs, 0 failed runs, 1 pending run, 0 skipped or neutral runs count for `a1b2c3d`, the newest commit of `main`.",
      "evidence": ["Test Suite #847 · success · a1b2c3d", "Lint #846 · pending · a1b2c3d", "Build #845 · success · a1b2c3d"],
      "links": [{ "label": "Latest workflow run", "url": "https://github.com/patchhive/tendwright/actions/runs/12345" }]
    },
    {
      "key": "release-blockers",
      "label": "Release Blockers",
      "status": "pass",
      "detail": "No open release-blocker issues were found with the configured labels.",
      "evidence": [],
      "links": []
    },
    {
      "key": "changelog",
      "label": "Changelog",
      "status": "pass",
      "detail": "`CHANGELOG.md` mentions the target version or tag.",
      "evidence": ["1243 bytes decoded from `CHANGELOG.md`"],
      "links": [{ "label": "CHANGELOG.md", "url": "https://github.com/patchhive/tendwright/blob/main/CHANGELOG.md" }]
    },
    {
      "key": "release-surface",
      "label": "Release Surface",
      "status": "pass",
      "detail": "Common package and release surface files are present.",
      "evidence": ["Found: Cargo.toml, docker-compose.yml, .github/workflows/ci.yml", "Missing: package.json, .github/workflows/release.yml"],
      "links": []
    }
  ],
  "warnings": []
}
```

### Decision

| Decision | Condition | Action |
|---|---|---|
| `ready` | Zero blocking checks, zero warnings — all pass | Safe to ship |
| `watch` | Zero blocks, but one or more warnings | Proceed with caution — inspect warnings |
| `hold` | One or more blocking checks | Do not release until blocks are resolved |

### Score

```
score = 100 - (blocked × 25) - (warned × 8)
       clamped to minimum of 1
```

| Scenario | Score |
|---|---|
| All pass | 100 |
| 1 warning | 92 |
| 1 block | 75 |
| 2 blocks | 50 |
| 3 blocks | 25 |
| 4+ blocks | 1 |

---

## Safety Boundary

- ReleaseSentry is **read-only** — it recommends, it does not gate. The decision to ship stays with the operator or HiveCore.
- **Validation:** `repo` must match `owner/name` format. `workflow_run_limit` is clamped to 5–100. Empty `branch` falls back to the repository's `default_branch`.
- **Most partial failures are non-fatal.** If releases, tags, CI runs or issues can't be read, the run continues and the error is added to `warnings`. The CI and blocker checks then warn that they could not read them. The release and tag checks warn as if there were none. If the repository itself can't be read, the request fails with 502 and no run is saved.
- **Changelog check** is `warn` (not `block`) when missing — a missing changelog entry shouldn't block but should be flagged.
- **Tag check** passes if no target tag is specified. A target tag that does not exist yet also passes, because the check runs before the release. The detail says so. Only a repository without any tags gets a `warn`.

---

## Unified Backend Mode

ReleaseSentry, like every Tendwright product, is mounted in-process inside
`services/patchhive-backend`. In suite mode, the frontend
talks to the unified backend route instead of a separate ReleaseSentry
backend service:

```bash
# Terminal 1
PATCHHIVE_PRODUCTS=release-sentry \
PATCHHIVE_BIND_ADDR=127.0.0.1:8100 \
cargo run --manifest-path services/patchhive-backend/Cargo.toml

# Terminal 2
npm --prefix products/release-sentry/frontend install
npm --prefix products/release-sentry/frontend run dev
```

The frontend's default API base is:

```text
http://127.0.0.1:8100/api/products/release-sentry
```

The standalone backend at `products/release-sentry/backend` is a thin launcher
around the same product module mounted by the unified backend.

---

## UI

The frontend in `products/release-sentry/frontend/` includes:

- API-key login, first-key generation, sign-out, and a remembered light or dark
  theme.
- A launch board with one decision (Go, Wait or No go) and a station per check
  (Go, Look or No go), what changed since the last check, earlier attempts at the
  same release, and a copyable summary.
- Directed release checks with repository, branch, target version, target tag,
  changelog path, bounded workflow-run limit, and editable blocker-label set.
- Owner/repository and workflow-limit validation before dispatch.
- Ready/watch/hold decision, readiness score, summary, all runtime warnings,
  and the complete release metric set.
- Searchable and filterable release evidence with status/evidence filters,
  sorting, saved views, six-row progressive disclosure, and evidence detail.
- Every returned evidence string and every GitHub artifact link rather than only
  the first link or a link count.
- Saved history with decision/repository filters, target-aware search, sorting,
  saved views, badges, short run identity, selected-run loading, and shareable
  `?run=<id>` URLs.
- Opening a saved run shows it on the launch board.
- Startup messages, backend/DB/auth state, verified GitHub identity, saved
  ready/watch/hold counts, read-only permission guidance, and source safety
  boundaries.

---

## API Endpoints

| Method | Path | Auth | Description |
|---|---|---|---|
| `GET` | `/capabilities` | Public | Advertises ReleaseSentry's capabilities to HiveCore |
| `GET` | `/health` | Public | Service health, DB status, GitHub token readiness, run counts |
| `GET` | `/startup/checks` | Public | Logged startup validation results |
| `GET` | `/auth/status` | Public | Whether auth is configured and enabled |
| `POST` | `/auth/login` | Public | Verify an API key |
| `POST` | `/auth/generate-key` | Localhost only | Generate first API key (one-shot) |
| `POST` | `/auth/generate-service-token` | Localhost before a key exists, API key afterwards | Generate first service token for HiveCore |
| `POST` | `/auth/rotate-service-token` | Localhost before a key exists, API key afterwards | Rotate service token |
| `GET` | `/overview` | API key | Product overview with counts and recent runs |
| `GET` | `/history` | API key | Recent 30 run summaries |
| `GET` | `/history/:id` | API key | Full run result by ID |
| `GET` | `/runs` | API key / Service token | Recent runs in the shared product contract format |
| `GET` | `/runs/:id` | API key / Service token | Same as `/history/:id` (for HiveCore compatibility) |
| `POST` | `/check/github/release` | API key / Service token | Run a release readiness check |

### Auth

- **An API key is required.** Until one exists, every endpoint that isn't public answers 503. Generate the first key from localhost, or set `RELEASE_SENTRY_API_KEY_HASH`.
- **Service token auth** is for HiveCore. Generate a token via `POST /auth/generate-service-token`. A token set through `RELEASE_SENTRY_SERVICE_TOKEN_HASH` can only read runs ([#265](https://github.com/patchhive/tendwright/issues/265)).
- Public paths: `/health`, `/auth/*`, `/capabilities`, `/startup/checks`.
- Service tokens work only on `POST /check/github/release`, `GET /runs` and `GET /runs/:id`. Other routes answer them with 403.
- Key generation limited to localhost bootstrap.

### Error Responses

```json
{
  "error": "Repository must be in owner/name format."
}
```

| Status | Meaning |
|---|---|
| 400 | Invalid request body, missing fields, malformed repo |
| 401 | Missing or invalid API key / service token |
| 403 | Repository opted out, denied or not on the allowlist, a service token on a route it can't use, or a key or token request that isn't allowed |
| 404 | Run ID not found in history |
| 409 | `/auth/rotate-service-token` when there is no token yet |
| 429 | Too many requests |
| 502 | The repository couldn't be read on GitHub; no run is saved |
| 503 | No API key exists yet, or saved history can't be read |

`/auth/login` answers errors without a body.

---

## Check Logic

Every check returns a `ReleaseCheck` with `key`, `label`, `status` (`pass`/`warn`/`block`), `detail`, `evidence`, and `links`.

### 1. Repository Check (`key: "repository"`)

| Condition | Status |
|---|---|
| Archived or disabled | `block` |
| Requested branch differs from default | `warn` |
| Reachable and on default branch | `pass` |

### 2. Release History (`key: "release-history"`)

| Condition | Status |
|---|---|
| No releases found | `warn` |
| Target tag not published yet, as expected before a release | `pass` |
| Target tag exists and is a draft | `pass` |
| Target tag is already published, so the version may be wrong | `warn` |

### 3. Tags (`key: "tags"`)

| Condition | Status |
|---|---|
| No tags found | `warn` |
| Target tag not found, as expected before a release | `pass` |
| Target tag found (or not specified) | `pass` |

### 4. CI Health (`key: "ci-health"`)

| Condition | Status |
|---|---|
| 1+ failing workflows | `block` |
| No run for the newest commit, any run still pending, or no successes | `warn` |
| CI could not be read | `warn` |
| 1+ successful run, and none failing or pending | `pass` |

Only the latest run of each workflow counts, and only for the newest commit of the branch or
tag. A pass on an older commit says nothing about a newer one. A failure on an older commit
still counts until that workflow runs again, because nothing has shown that it is fixed.
Workflows that are switched off, pull requests from forks, and older runs of GitHub's own jobs
(such as Dependabot's) are left out.

Failing conclusions: `failure`, `cancelled`, `timed_out`, `action_required`, `startup_failure`.

### 5. Release Blockers (`key: "release-blockers"`)

| Condition | Status |
|---|---|
| 1+ open issue matching blocker labels (whole words, excludes PRs) | `block` |
| Open issues could not be read | `warn` |
| No matches | `pass` |

A label matches when it has the blocker label as whole words, whatever the case and the
punctuation. `critical` matches `critical`, `severity: critical` and `priority/critical-urgent`.
It doesn't match `noncritical`, or a label that says the opposite, such as `non-critical` or
`not critical`.

### 6. Changelog (`key: "changelog"`)

| Condition | Status |
|---|---|
| `changelog_path` sent as an empty string | `warn` |
| Changelog file not found or unreadable | `warn` |
| File read but doesn't mention target version/tag | `warn` |
| File mentions target version or tag | `pass` |
| File exists and no target version or tag was given | `pass` |

The whole version has to be there. `1.2.10` and `1.2.1-rc.1` don't count for `1.2.1`.

### 7. Release Surface (`key: "release-surface"`)

Scans for presence of common release files. Evaluated by pinging the GitHub Contents API for each:

- `Cargo.toml` or `package.json` (manifest)
- `docker-compose.yml` (deployment definition)
- `.github/workflows/ci.yml` (CI pipeline)
- `.github/workflows/release.yml` (release pipeline)

| Condition | Status |
|---|---|
| Both a manifest AND at least one of the other files found | `pass` |
| No manifest, or none of the other files | `warn` |

A file that can't be read counts as missing.

### 8. FailGuard Guardrails (`key: "failguard-guardrails"`, only with RepoMemory)

| Condition | Status |
|---|---|
| One or more promoted guardrails match | `warn` |
| RepoMemory is configured but doesn't answer | `warn` |
| Nothing matches, or RepoMemory isn't configured | Check is left out |

---

## Configuration

| Variable | Default | Description |
|---|---|---|
| `RELEASE_SENTRY_PORT` | `8120` | Backend HTTP port |
| `RELEASE_SENTRY_DB_PATH` | `release-sentry.db` | SQLite database file path |
| `RELEASE_SENTRY_DB_POOL_SIZE` | `PATCHHIVE_DB_POOL_SIZE`, or 4 | SQLite connection pool size |
| `RELEASE_SENTRY_API_KEY_HASH` | — | Pre-seeded SHA-256 hash, in hex, of the operator API key |
| `RELEASE_SENTRY_SERVICE_TOKEN_HASH` | — | Pre-seeded SHA-256 hash, in hex, of a service token. Such a token can only read runs ([#265](https://github.com/patchhive/tendwright/issues/265)) |
| `PATCHHIVE_GITHUB_TOKEN_RO` | — | GitHub personal access token for API calls |
| `PATCHHIVE_REPO_MEMORY_URL` | — | Optional RepoMemory base URL for promoted FailGuard evidence |
| `PATCHHIVE_REPO_MEMORY_SERVICE_TOKEN` | — | Preferred scoped RepoMemory machine credential in standalone-network mode |
| `PATCHHIVE_REPO_MEMORY_API_KEY` | — | Compatibility RepoMemory operator API key |
| `RUST_LOG` | `info` | Logging level |
| `PATCHHIVE_ALLOW_REMOTE_BOOTSTRAP` | — | Set to `true` to allow API key generation from non-localhost |

`PATCHHIVE_DB_PATH`, when set, wins over `RELEASE_SENTRY_DB_PATH`. Other suite-wide settings (bind address, CORS, rate limits, opt-out list) are in [CONFIGURATION_STANDARDS.md](../CONFIGURATION_STANDARDS.md).

### GitHub Token Scope

Use `public_repo` for public repositories or `repo` for private repositories. PatchHive constrains this credential to repository, release, tag, issue, file, and Actions reads.

---

## Technical Architecture

### Service Layout

```
release-sentry/
├── backend/
│   └── src/
│       ├── lib.rs           ── Router, middleware, auth module
│       ├── main.rs          ── Starts the standalone server
│       ├── pipeline.rs      ── Re-exports the handlers
│       ├── pipeline/
│       │   ├── routes.rs    ── Route handlers
│       │   └── analysis.rs  ── Check logic, decision, scoring
│       ├── models.rs        ── Request/response types
│       ├── db.rs            ── SQLite persistence (runs, history, overview)
│       ├── github.rs        ── GitHub API integration (releases, tags, issues, CI, content)
│       ├── startup.rs       ── Config validation checks
│       └── state.rs         ── Shared AppState (reqwest Client)
├── frontend/                ── ReleaseSentry UI
├── docker-compose.yml       ── Docker deployment
├── .env.example             ── Configuration template
└── README.md                ── Product README
```

### Dependencies

- **Axum** — HTTP server and routing
- **patchhive-product-core** — Auth macros, SQLite pool, startup checks, rate limiting, CORS
- **patchhive-github-data** — Shared GitHub repository, release, tag, content, workflow, and issue client/models
- **reqwest** — HTTP client to GitHub REST API
- **rusqlite** — SQLite driver
- **serde / serde_json** — Serialization
- **chrono** — Timestamp handling
- **uuid** — Run result IDs
- **tokio** — Async runtime
- **tracing** — Structured logging

---

## Monitoring

### Health Endpoint (`GET /health`)

```json
{
  "status": "ok",
  "version": "0.1.0",
  "product": "ReleaseSentry by PatchHive",
  "auth_enabled": true,
  "config_errors": 0,
  "db_ok": true,
  "db_path": "release-sentry.db",
  "github_ready": true,
  "github": { "token_configured": true, "token_verified": true },
  "run_count": 47,
  "repo_count": 3,
  "ready_count": 28,
  "watch_count": 15,
  "hold_count": 4,
  "mode": "release-readiness"
}
```

Counts are `null` when the database can't be read.

### Overview Endpoint (`GET /overview`)

```json
{
  "product": "ReleaseSentry by PatchHive",
  "tagline": "Check release readiness with CI, tags, changelog, blocker, and release evidence.",
  "counts": {
    "runs": 47,
    "repos": 3,
    "ready": 28,
    "watch": 15,
    "hold": 4
  },
  "recent_runs": [
    { "id": "...", "repo": "patchhive/tendwright", "decision": "ready", "score": 100, ... }
  ]
}
```

### Key Metrics

| Metric | Source | What it tells you |
|---|---|---|
| `run_count` | DB | Total release checks performed |
| `ready / watch / hold` | DB | Decision distribution — high `hold` rate signals release process issues |
| `github_ready` | Startup checks | Whether GitHub accepted `PATCHHIVE_GITHUB_TOKEN_RO` at the last check |
| `config_errors` | Startup checks | Count of failed startup validations |

---

## Deployment

### Local Development

```bash
cd products/release-sentry
[ -e .env ] || cp .env.example .env
# Edit .env: set PATCHHIVE_GITHUB_TOKEN_RO and optionally configure auth
../../scripts/set-suite-api-key.sh --products release-sentry --no-suite   # asks for the key you sign in with
mkdir -p data && sudo chown 10001:10001 data   # the container runs as this user
docker compose up --build
```

[Running one product alone](README.md#running-one-product-alone) explains the extra steps.

Split backend and frontend:

```bash
# Terminal 1
cd products/release-sentry/backend
[ -e .env ] || cp ../.env.example .env
cargo run

# Terminal 2
cd products/release-sentry/frontend
npm install
VITE_API_URL=http://127.0.0.1:8120 npm run dev
```

| Layer | URL |
|---|---|
| Backend | `http://localhost:8120` |
| Frontend | `http://localhost:5184` |

Backend: `http://localhost:8120`
Frontend: `http://localhost:5184`

### Docker

The `docker-compose.yml` runs the backend and frontend by default,
with SQLite on a mounted volume. For production:

1. Set `PATCHHIVE_GITHUB_TOKEN_RO` with appropriate scopes
2. Set `RELEASE_SENTRY_API_KEY_HASH`, as the script above does
3. Keep `./data` on a disk that is backed up. It holds the database; Compose sets `RELEASE_SENTRY_DB_PATH` itself
4. Generate a service token for HiveCore once the backend runs

---

## Troubleshooting

| Symptom | Likely Cause | Check |
|---|---|---|
| `502 BAD_GATEWAY` on release check | GitHub API is unreachable, the token is invalid or can't see the repository, or the repository doesn't exist | Verify `PATCHHIVE_GITHUB_TOKEN_RO` is set and valid; check GitHub API rate limits |
| Repository check returns `warn` | The requested branch isn't the repository's default branch | Leave `branch` empty to use the default, or accept the warning |
| CI health always `warn` | No workflow ran for the newest commit, or one is still running | Open the commit on GitHub. If path filters skipped every workflow, run one by hand |
| CI health `block` for an old failure | That workflow failed on an older commit and did not run since | Run the workflow again, or disable it on GitHub if it is no longer used |
| Release blockers missing | The label isn't one of the blocker labels | Check that the issue's label has one of the blocker labels as whole words |
| 401 or 403 on `/check/github/release` with a service token | Wrong token, or one set by hash, which can only read runs ([#265](https://github.com/patchhive/tendwright/issues/265)) | Generate one via `/auth/generate-service-token`, or replace it via `/auth/rotate-service-token` |
| `db_ok: false` | SQLite file path wrong or disk full | Check `RELEASE_SENTRY_DB_PATH` and verify filesystem space |
| Changelog check always `warn` | `changelog_path` misconfigured, or file doesn't mention target version | Verify file path and check changelog content for the version string |

---

## Related Products

| Product | Relationship |
|---|---|
| **HiveCore** | Primary consumer — dispatches release checks via service token |
| **MergeKeeper** | Decides if single pull requests can merge. No data is exchanged |
| **DepTriage** | Planned signal for dependency health. Not read today |
| **VulnTriage** | Planned signal for security posture. Not read today |
| **FlakeSting** | Planned signal for CI flakiness. Not read today |
| **RepoMemory** | Optional. Matching promoted guardrails add a warned check |
| **RepoReaper** | No data is exchanged |

---

## Current Status

| Area | Status |
|---|---|
| GitHub release check | ✅ Implemented — 7 checks plus an optional FailGuard check, decision, scoring, persistence |
| Repository & surface checks | ✅ Implemented |
| Release history, tags, changelog checks | ✅ Implemented |
| CI health and blocker detection | ✅ Implemented |
| History & overview APIs | ✅ Implemented |
| Auth (API key + service token) | ✅ Implemented |
| Capabilities advertisement | ✅ Implemented |
| Frontend UI | ✅ Implemented |
| HiveCore integration | ✅ Service token dispatch |
| Dependency health import (DepTriage) | ❌ Future |
| Security posture import (VulnTriage) | ❌ Future |
| CI flakiness integration (FlakeSting) | ❌ Future |
| Release checklist presets | ❌ Future |
| RepoMemory promoted FailGuard evidence | ✅ Implemented — matching guardrails add a warned release check and record the match. A RepoMemory that is configured but does not answer warns too |
| Broader RepoMemory release convention lookup | ❌ Future |
| Cross-product signal aggregation | ❌ Future |
| Manual release hold / unhold UI | ❌ Future |
