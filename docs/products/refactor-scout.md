# RefactorScout

<p align="center">
  <img src="../assets/patchhive3.png" width="120" alt="Tendwright by PatchHive" />
</p>

RefactorScout surfaces evidence-ranked structural review candidates before code quality drift turns expensive. It is a read-only scouting product inside PatchHive: it scans local repository paths or public GitHub repositories and ranks signals such as oversized runtime modules, oversized functions, and repeated string usage.

## Product Role

RefactorScout is refactor-first, read-only, and conservative. Its job is to help teams schedule cleanup work without confusing a heuristic with proof that a change is safe. It does **not** rewrite code, apply codemods, or open pull requests. It identifies review candidates — humans decide whether a refactor exists and when to do it.

## Core Workflow

1. **Target** — Point RefactorScout at a local repository path inside an allowed root, or a public GitHub repo slug (e.g., `owner/repo`), or a GitHub URL.
2. **Walk** — Traverse the repository without mutating anything. GitHub repos are shallow-cloned into a temporary directory.
3. **Analyze** — Apply conservative, context-aware heuristics to surface structural review candidates.
4. **Rank** — Sort candidates by evidence strength and score, with test and fixture code ranked below equivalent runtime-code leads.
5. **Store** — Save the scan result to SQLite history.
6. **Clean up** — Remove any temporary GitHub clone after the scan finishes.
7. **Repeat safely** — Save either a **Target repo** schedule or an
   **Autonomous discovery** schedule. Target-repo schedules accept an allowed
   local path or public GitHub repository. Autonomous schedules save a bounded
   GitHub query/topic/language scope, select one eligible repository per run,
   and skip repositories recently selected by that schedule.

Future write-capable flows (e.g., "Create refactor PR") should stay behind an explicit action: scan first, select a lead, branch in an isolated clone, run tests, pass TrustGate, then open a clearly attributed PR. A normal scan remains read-only.

## Inputs

| Input | Description |
|-------|-------------|
| **Local filesystem path** | An absolute or relative path inside one of the configured allowed roots. |
| **Public GitHub repo slug** | e.g. `owner/repo`, or a full URL (`https://github.com/owner/repo.git`, `git@github.com:owner/repo.git`). |
| **`max_files`** | Optional integer (25–1,500) capping the number of source files scanned. Default: 250. |
| **Allowed roots** | Colon-separated filesystem paths set via `REFACTOR_SCOUT_ALLOWED_ROOTS`. |
| **Autonomous discovery scope** | Optional GitHub query, topics, languages, minimum stars, and a 1–365 day per-schedule repository cooldown. |

## Outputs

| Output | Description |
|--------|-------------|
| **Ranked refactor opportunities** | Every detected opportunity retained and sorted by evidence rank, score (descending), source span, then path. The UI renders the complete set progressively. |
| **Scan metrics** | Counts: `files_scanned`, `files_skipped`, `opportunities`, `high_safety`, `medium_safety`, `large_file_count`, `long_function_count`, `repeated_literal_count`. |
| **Summary** | A human-readable sentence describing the strongest lead and aggregate counts. |
| **Evidence per opportunity** | File path, language, line range, score (0–100), safety label (`high`/`medium`), effort label (`low`/`medium`), suggestion text, and evidence strings. |
| **Warnings** | Up to 12 non-blocking scan warnings (e.g., skipped large files, truncated limit). |
| **Scan history** | Persisted in SQLite; accessible via `/history` and `/overview`. |

## Evidence Policy

RefactorScout's scores prioritize inspection; they do not certify that a
refactor is safe or even necessary.

- Inline Rust `#[cfg(test)] mod ...` ranges are excluded from runtime file-size
  and long-function measurements. Runtime code before and after those ranges
  still counts.
- Long bodies are classified before scoring. Declarative JSX, embedded styles,
  SQL/schema declarations, and lookup tables remain visible but receive
  category-specific explanations and lower complexity weight than branching
  application logic. A body must also clear a shape-specific evidence floor:
  short straight-line functions, sub-80-line declarative components, and small
  schema/table wrappers do not enter the queue merely for crossing 60 lines.
- Repeated strings are judged by usage context as well as count. Validation
  paths and technical contract values with one consistent usage role may
  become high-confidence candidates. Contract-shaped strings in declarative
  registries or mixed configuration roles remain closer-review candidates,
  as do interface copy and general repetition when they have enough recurrence
  to justify inspection. Three generic or interface-copy occurrences alone do
  not create a finding.
- File and function size use bounded scoring curves, and equal scores are
  ordered by source span. This keeps the review queue ranked without turning
  every large body into the same near-maximum score.
- Public wording uses **high-confidence candidate** and **review candidate**.
  The serialized `high` and `medium` values remain for API compatibility, but
  neither value authorizes a write or promises behavior-preserving extraction.

## Safety Boundary

- **Read-only analysis.** No code rewriting, no codemods, no pull requests.
- **Filesystem allowlist.** Scans are confined to paths inside `REFACTOR_SCOUT_ALLOWED_ROOTS`.
- **Localhost default.** A scan started from another address, even of a public GitHub repository, is refused unless `REFACTOR_SCOUT_ALLOW_REMOTE_FS=true`. Requests through Docker count as another address. For schedules the limit covers only local paths.
- **GitHub clone cleanup.** Temporary clones are created under `$TMPDIR/refactor-scout-clones/` and removed after the scan.
- **Auth protection.** API-key auth and service-token auth gate all endpoints except public ones (`/health`, `/auth/login`, `/auth/status`, `/auth/generate-key`, `/auth/generate-service-token`, `/auth/rotate-service-token`, `/startup/checks`, `/capabilities`).
- **Rate limiting.** All requests go through `patchhive-product-core`'s rate-limit middleware.

## Local Development

### Docker

```bash
cd products/refactor-scout
[ -e .env ] || cp .env.example .env
../../scripts/set-suite-api-key.sh --products refactor-scout --no-suite   # asks for the key you sign in with
mkdir -p data && sudo chown 10001:10001 data   # the container runs as this user
echo "REFACTOR_SCOUT_ALLOW_REMOTE_FS=true" >> .env   # without it, Docker's requests can't start a scan
docker compose up --build
```

[Running one product alone](README.md#running-one-product-alone) explains the extra steps.

This setup scans GitHub repositories. To scan folders on your machine, run the backend from source, or mount the
folder read-only in `docker-compose.yml` and put its path inside the container in `REFACTOR_SCOUT_ALLOWED_ROOTS`.

| Service | URL |
|---------|-----|
| Frontend | `http://localhost:5182` |
| Backend | `http://localhost:8090` |

Backend: `http://localhost:8090`
Frontend: `http://localhost:5182`

### Split backend and frontend

```bash
# Terminal 1
cd products/refactor-scout/backend
[ -e .env ] || cp ../.env.example .env
cargo run

# Terminal 2
cd products/refactor-scout/frontend
npm install
VITE_API_URL=http://127.0.0.1:8090 npm run dev
```

### Unified backend

The RefactorScout engine is also mounted in-process by the shared suite backend:

```bash
mkdir -p data
PATCHHIVE_DB_PATH="$PWD/data/patchhive.db" \
PATCHHIVE_PRODUCTS=refactor-scout \
cargo run --manifest-path services/patchhive-backend/Cargo.toml
```

This serves the same routes under
`/api/products/refactor-scout`. The root `.env` is the canonical monorepo
configuration source, and `PATCHHIVE_DB_PATH` selects the shared suite database.

### UI

The frontend lives in `products/refactor-scout/frontend/`. It has five tabs:

- **Refactor map**: a map of the files with findings, a grid of evidence against effort, where each finding sits
  in a file, the full list with filters, sorting and saved views, scan warnings, and copyable Markdown.
- **History**: saved scans, with filters, sorting and saved views.
- **Controls**: presets, schedules, repository lists, and the service token.
- **Checks**: startup checks, the folders it may read, and counts of saved data.
- **Scan settings**: the scan form.

The page remembers the light or dark theme.

## Configuration

Variables come from the environment, then the repository-root `.env`, then the `.env` in the folder you run from. The first value found wins.

| Variable | Required | Default | Purpose |
|----------|----------|---------|---------|
| `REFACTOR_SCOUT_DB_PATH` | No | `refactor-scout.db` | SQLite database path for scan history. |
| `REFACTOR_SCOUT_PORT` | No | `8090` | Backend HTTP listen port. |
| `REFACTOR_SCOUT_ALLOWED_ROOTS` | For local scans | *(none)* | Colon-separated filesystem root paths allowed for local scans. Local scans are refused until this is set. |
| `REFACTOR_SCOUT_ALLOW_REMOTE_FS` | No | *(unset)* | Set to `true` to let signed-in callers that are not on localhost start scans, GitHub scans included. Needed with Docker. |
| `REFACTOR_SCOUT_API_KEY_HASH` | No | *(none)* | Pre-seeded SHA-256 hash, in hex, of the API key. If unset, a key can be generated via `POST /auth/generate-key` on first run. |
| `REFACTOR_SCOUT_SERVICE_TOKEN_HASH` | No | *(none)* | Pre-seeded SHA-256 hash, in hex, of a service token for HiveCore or other PatchHive callers. Such a token can only read runs ([#265](https://github.com/patchhive/tendwright/issues/265)). To let a caller start scans, generate the token via `POST /auth/generate-service-token`. |
| `REFACTOR_SCOUT_CLONE_TIMEOUT_SECS` | No | `120` | Timeout (seconds) for temporary public GitHub clones. |
| `REFACTOR_SCOUT_DB_POOL_SIZE` | No | `PATCHHIVE_DB_POOL_SIZE`, or 4 | SQLite connection pool size. |
| `PATCHHIVE_ALLOW_REMOTE_BOOTSTRAP` | No | *(unset)* | Allow first-time key bootstrap from non-localhost clients. |
| `PATCHHIVE_GITHUB_TOKEN_RO` | No | *(none)* | Suite-wide classic PAT with `public_repo`, used to search GitHub in discovery runs. Cloning never uses it, so private repositories can't be scanned. |
| `PATCHHIVE_HIVECORE_URL`, with `PATCHHIVE_HIVECORE_SERVICE_TOKEN` or `PATCHHIVE_HIVECORE_API_KEY` | No | *(none)* | Asks HiveCore which GitHub repositories may be scanned. If HiveCore is set but doesn't answer, GitHub scans and discovery stop. |
| `RUST_LOG` | No | `info` | Rust/`tracing` logging level. |

`PATCHHIVE_DB_PATH`, when set, wins over `REFACTOR_SCOUT_DB_PATH`. Other suite-wide settings are in
[CONFIGURATION_STANDARDS.md](../CONFIGURATION_STANDARDS.md).

> **Important:** Set `REFACTOR_SCOUT_ALLOWED_ROOTS` before pointing RefactorScout at broader checkout directories. Public GitHub repo inputs are cloned into a temporary directory, scanned, and removed after the scan. By default only localhost callers can start a scan, even when API-key auth is enabled. With Docker, set `REFACTOR_SCOUT_ALLOW_REMOTE_FS=true`.

## Technical Architecture

### Module tree

```
backend/src/
├── lib.rs               — Shared engine initialization and router
├── main.rs              — Thin standalone server bootstrap
├── models.rs            — Request/response types (ScanRequest, ScanMetrics,
│                          RefactorOpportunity, RefactorScanResult, HistoryItem,
│                          OverviewCounts, OverviewPayload, DiscoveryScope,
│                          ScanPreset, RepoListItem)
├── db.rs                — SQLite persistence (init_db, save_scan, get_scan,
│                          history, overview_counts, health_check)
├── state.rs             — AppState (allowed_roots, remote_fs_enabled)
├── startup.rs           — validate_config: startup checks for auth, roots, git
├── pipeline.rs          — Module aggregator; re-exports all route handlers
└── pipeline/
    ├── routes.rs        — Route handlers (health, overview, history, scan, auth)
    ├── analysis.rs      — Metrics builder, summary builder, scan-request
    │                      authorization, safety ranking helpers
    ├── discovery.rs     — GitHub search for scan targets, repository policy
    ├── schedules.rs     — Saved schedules and the loop that runs them
    ├── scan_hygiene.rs  — Floors and filters that drop weak candidates
    └── scanning.rs      — File walker, heuristics (large file, long function,
                           repeated literal), GitHub clone, path resolution
```

### Dependencies

| Crate | Purpose |
|-------|---------|
| `axum 0.8` | HTTP framework with macros |
| `tokio 1` | Async runtime |
| `rusqlite 0.31` (bundled) | SQLite database |
| `serde` / `serde_json` | Serialization |
| `chrono 0.4` | Timestamps |
| `uuid 1` | Scan/opportunity IDs |
| `regex 1` | Function/literal detection |
| `walkdir 2` | Filesystem traversal |
| `anyhow` | Error handling |
| `reqwest` | HTTP client |
| `tracing` / `tracing-subscriber` | Structured logging |
| `once_cell` | Lazy static initialization |
| `patchhive-product-core` | Auth, rate-limit, startup helpers, CORS, `.env` loading, contract types |
| `patchhive-github-data` | GitHub repository search |

### Data flow

```
1. POST /scan/local { repo_path, max_files }
       │
       ▼
2. scan_request_allowed() — checks localhost / remote_fs_enabled flag
       │
       ├── Local: resolve_scan_root() — canonicalize & verify within allowed roots
       └── GitHub: parse_github_repo_target() → TemporaryClone → git clone --depth 1
       │
       ▼
3. scan_repo() — deterministic WalkDir traversal (skip dependency, build, cache, and VCS directories such as .git, node_modules, dist, build, target, .next, and __pycache__)
       │   Filter: only .rs, .py, .js, .jsx, .ts, .tsx, .go files
       │   Skip: files > 350 KB, unreadable text, walk errors
       │
       ▼
4. analyze_file() per file:
       ├── > 320 lines   → "large_file" opportunity (safety: medium)
       ├── > 60 lines/fn → "long_function" opportunity (safety: medium), if it also has
       │                   80 lines or 4 control-flow markers (JSX 80 lines, tables and
       │                   schemas 100, stylesheets 200)
       └── repeated ≥12-char string → "repeated_literal" or "repeated_validation", one per file.
                           3 uses are enough for contract or validation text, 4 for general
                           strings, 5 for UI text. Safety: high for validation or error text
                           and for 5+ uses of a contract value in one role, never in tests;
                           otherwise medium
       │
       ▼
5. Sort by safety desc → score desc → source span desc → path asc and retain
   every detected candidate
       │
       ▼
6. build_metrics() + build_summary() → RefactorScanResult
       │
       ▼
7. db::save_scan() → SQLite INSERT
       │
       ▼
8. Return JSON RefactorScanResult to caller
```

## API Endpoints

All endpoints verified against source (`lib.rs` route table and `pipeline/routes.rs` handlers).

### Public (no auth required)

| Method | Path | Handler | Description |
|--------|------|---------|-------------|
| `GET` | `/health` | `pipeline::health` | Service health, version, auth status, DB health, scan counts, allowed roots |
| `GET` | `/startup/checks` | `pipeline::startup_checks_route` | Startup validation results |
| `GET` | `/capabilities` | `pipeline::capabilities` | Advertised product capabilities (HiveCore contract) |
| `GET` | `/auth/status` | `pipeline::auth_status` | Auth configuration status |
| `POST` | `/auth/login` | `pipeline::login` | Verify an API key |
| `POST` | `/auth/generate-key` | `pipeline::gen_key` | Generate first API key (localhost-only unless `PATCHHIVE_ALLOW_REMOTE_BOOTSTRAP`) |
| `POST` | `/auth/generate-service-token` | `pipeline::gen_service_token` | Generate a service token for HiveCore callers (localhost before a key exists, `X-API-Key` afterwards) |
| `POST` | `/auth/rotate-service-token` | `pipeline::rotate_service_token` | Rotate an existing service token (same access rule) |

### Authenticated (require `X-API-Key`; service tokens only where noted)

| Method | Path | Handler | Description |
|--------|------|---------|-------------|
| `GET` | `/runs` | `pipeline::runs` | Last 30 scan runs (HiveCore contract format) |
| `GET` | `/runs/:id` | `pipeline::history_detail` | Scan detail by ID (aliased to `/history/:id`) |
| `GET` | `/overview` | `pipeline::overview` | Aggregate counts and product metadata |
| `GET` | `/history` | `pipeline::history` | Last 30 scans as history items |
| `GET` | `/history/:id` | `pipeline::history_detail` | Full scan result by ID |
| `GET` | `/schedules` | `pipeline::scan_schedules` | List saved RefactorScout schedules and suite-facing schedule records |
| `POST` | `/schedules` | `pipeline::save_scan_schedule` | Save typed scan inputs, explicit `direct`/`discovery` target mode, and a bounded cadence |
| `DELETE` | `/schedules/:name` | `pipeline::delete_scan_schedule` | Delete one saved schedule |
| `POST` | `/schedules/:name/run` | `pipeline::run_scan_schedule_now` | Run one schedule immediately and record a scheduled scan |
| `GET` | `/presets` | `pipeline::scan_presets` | List saved scan presets |
| `POST` | `/presets` | `pipeline::save_scan_preset` | Save a preset: `name`, `params`, `target_selection_mode` |
| `DELETE` | `/presets/:name` | `pipeline::delete_scan_preset` | Delete one preset |
| `GET` | `/repo-lists` | `pipeline::repo_lists` | List repository list entries |
| `POST` | `/repo-lists` | `pipeline::add_repo_list` | Add an entry: `repo`, `list_type` |
| `DELETE` | `/repo-lists/:owner/:repo` | `pipeline::remove_repo_list` | Remove an entry |
| `POST` | `/scan/local` | `pipeline::scan_local_repo` | **Trigger a scan** (see below) |

> A valid `X-PatchHive-Service-Token` works on `GET /runs`, `GET /runs/:id`, `POST /scan/local` and
> `POST /schedules/:name/run`. Other routes answer it with 403, so creating and deleting schedules needs `X-API-Key`.

### Request & response shapes

**`POST /scan/local`**

Request:
```json
{
  "repo_path": "/home/user/projects/my-app",
  "max_files": 250
}
```

- `repo_path` (string, required) — Local filesystem path or GitHub slug/URL.
- `max_files` (u32, optional, default: 250, clamped: 25–1,500) — Max source files to scan.

Response (`RefactorScanResult`):
```json
{
  "id": "uuid-v4",
  "created_at": "2026-01-15T10:30:00+00:00",
  "repo_path": "/home/user/projects/my-app",
  "repo_name": "my-app",
  "summary": "RefactorScout found 12 review candidates across 250 scanned files. 3 high-confidence candidates, 9 candidates needing closer review. Top review priority: ...",
  "metrics": {
    "files_scanned": 250,
    "files_skipped": 3,
    "opportunities": 12,
    "returned_opportunities": 12,
    "opportunities_truncated": false,
    "high_safety": 3,
    "medium_safety": 9,
    "large_file_count": 2,
    "long_function_count": 6,
    "repeated_literal_count": 4
  },
  "opportunities": [
    {
      "id": "uuid-v4",
      "kind": "repeated_literal",
      "title": "Review repeated string usage",
      "summary": "`src/client.ts` repeats the string `service unavailable while syncing` 4 times. Review semantic ownership before deciding whether a shared constant improves the code.",
      "path": "src/client.ts",
      "language": "typescript",
      "score": 52,
      "safety": "medium",
      "effort": "low",
      "line_start": 42,
      "line_end": 42,
      "suggestion": "Compare the surrounding responsibilities first. Keep the values inline when proximity is clearer; share them only when they represent one concept.",
      "evidence": [
        "4 repeated occurrences",
        "The occurrences are real, but their surrounding contexts do not prove shared ownership.",
        "Confirm the occurrences represent the same concept before sharing one constant."
      ]
    }
  ],
  "warnings": [
    "Skipped /home/user/projects/my-app/src/bundle.js because it is larger than 341 KB.",
    "Scan stopped after 250 supported files. Raise max files if this repo regularly pushes the cap."
  ],
  "trigger_type": "operator",
  "schedule_name": null,
  "target_selection_mode": "direct"
}
```

**`GET /health`**

Response:
```json
{
  "status": "ok",
  "version": "0.1.0",
  "product": "RefactorScout by PatchHive",
  "auth_enabled": false,
  "config_errors": 0,
  "db_ok": true,
  "db_path": "refactor-scout.db",
  "scan_count": 5,
  "repo_count": 3,
  "opportunity_count": 47,
  "high_safety_count": 31,
  "medium_safety_count": 16,
  "allowed_roots": ["/home/user/code"],
  "remote_fs_enabled": false,
  "schedules": {"total": 1, "enabled": 1, "next_run_at": "2026-01-16T10:30:00+00:00"},
  "mode": "local-refactor-scout"
}
```

**`GET /overview`**

Response (`OverviewPayload`):
```json
{
  "product": "RefactorScout by PatchHive",
  "tagline": "Surface evidence-ranked structural review candidates before code quality drift turns expensive.",
  "scan_count": 5,
  "repo_count": 3,
  "opportunity_count": 47,
  "high_safety_count": 31,
  "medium_safety_count": 16,
  "large_file_count": 8,
  "long_function_count": 22,
  "repeated_literal_count": 17,
  "last_repo": "my-app",
  "allowed_roots": ["/home/user/code"],
  "remote_fs_enabled": false
}
```

**`GET /history`**

Response (`Vec<HistoryItem>`):
```json
[
  {
    "id": "uuid-v4",
    "created_at": "2026-01-15T10:30:00+00:00",
    "repo_path": "/home/user/projects/my-app",
    "repo_name": "my-app",
    "summary": "RefactorScout found 12 review candidates...",
    "opportunities": 12,
    "high_safety": 3,
    "medium_safety": 9,
    "trigger_type": "operator",
    "schedule_name": null,
    "target_selection_mode": "direct"
  }
]
```

**`GET /history/:id`**

Response: Full `RefactorScanResult` (same shape as scan response).

**`GET /runs`**

Response (`ProductRunsResponse` — HiveCore contract format, derived from same `db::history(30)`).

**`GET /runs/:id`**

Response: Full `RefactorScanResult`.

**`GET /capabilities`**

Response (`ProductCapabilities` — HiveCore contract format listing one action `scan_local_repo` and links to `overview`, `history`, `presets`, `schedules` and `repository_controls`).

**`GET /startup/checks`**

Response:
```json
{
  "checks": [
    {"level": "info", "msg": "RefactorScout SQLite database: refactor-scout.db. Back up this file..."},
    {"level": "warn", "msg": "API-key auth is not enabled yet...", "code": "api_key_auth", "status": "missing"}
  ]
}
```

**`POST /auth/login`**

Request: `{"api_key": "refactor-scout-..."}`

Response: `{"ok": true, "auth_enabled": true, "auth_configured": true}`

**`POST /auth/generate-key`**

Response: `{"api_key": "refactor-scout-...", "message": "Store this — it won't be shown again"}`

**`POST /auth/generate-service-token`**

Response: `{"service_token": "refactor-scout-svc-...", "message": "Store this for HiveCore..."}`

**`POST /auth/rotate-service-token`**

Response: `{"service_token": "refactor-scout-svc-...", "message": "Store this replacement service token..."}`

**`GET /auth/status`**

Response: Auth status payload (reflects whether API key auth and/or service token auth are enabled).

## Monitoring

### Health endpoint (`GET /health`)

The health endpoint returns basic operational status. No Prometheus, no Kubernetes probes — the health check reports:

| Field | Type | Description |
|-------|------|-------------|
| `status` | string | `"ok"` or `"degraded"` |
| `version` | string | Product version |
| `product` | string | `"RefactorScout by PatchHive"` |
| `auth_enabled` | bool | Whether API-key auth is configured |
| `config_errors` | u32 | Number of startup check errors |
| `db_ok` | bool | SQLite connectivity check |
| `db_path` | string | Active database path |
| `scan_count` | u32 | Total scans in history |
| `repo_count` | u32 | Unique repository paths scanned |
| `opportunity_count` | u32 | Total opportunities across all scans |
| `high_safety_count` | u32 | High-safety opportunities |
| `medium_safety_count` | u32 | Medium-safety opportunities |
| `allowed_roots` | [string] | Filesystem roots allowed for scanning |
| `remote_fs_enabled` | bool | Whether callers that are not on localhost may start scans |
| `schedules` | object | Total and enabled schedules, and the next run time |
| `mode` | string | Always `"local-refactor-scout"` |

Counts and `schedules` are `null` when the database can't be read.

### Logging

Configured via `RUST_LOG` environment variable. Uses `tracing` / `tracing-subscriber` with env-filter. Logs include:

- Server startup: `🧭 RefactorScout by PatchHive — listening on <addr>`
- Startup checks (info/warn levels per check)
- Error paths propagate via `anyhow` and `tracing`

### Startup checks

Run at boot via `startup::validate_config()`, and again when settings are saved in Tendwright. Checks:

| Check | Condition |
|-------|-----------|
| DB path | Reports active database path |
| API-key auth | Info if enabled, warn if not |
| Allowed roots | Info if configured, warn if empty or unset |
| Remote FS | Warn if enabled, info if disabled |
| Git CLI | Info if available, warn if missing |
| Product role | Info about read-only capability |
| Opt-out list | State of the public opt-out list |

## Deployment

### Docker Compose

The `docker-compose.yml` at `products/refactor-scout/` orchestrates two services:

| Service | Image (default) | Internal Port | Published Port |
|---------|-----------------|---------------|----------------|
| `backend` | `ghcr.io/patchhive/refactorscout-backend:main` | 8000 | 8090 |
| `frontend` | `ghcr.io/patchhive/refactorscout-frontend:main` | 8080 | 5182 |

Key details:

- The backend listens on port **8000 inside the container** (mapped to host 8090).
- Database is stored in `./data/refactor-scout.db` (mounted volume).
- Image tags are configurable via `PATCHHIVE_REFACTOR_SCOUT_BACKEND_IMAGE`, `PATCHHIVE_REFACTOR_SCOUT_FRONTEND_IMAGE`, and `PATCHHIVE_IMAGE_TAG`.
- Pull policy defaults to `missing` (build if image not found locally).
- Backend user/group IDs are configurable via `PATCHHIVE_BACKEND_UID` / `PATCHHIVE_BACKEND_GID`.
- All services restart `unless-stopped`.

### Dockerfile

- Backend: `docker/backend-product.Dockerfile`, shared by all products
- Frontend: `products/refactor-scout/frontend/Dockerfile`

## Troubleshooting

| Issue | Likely cause | Check / fix |
|-------|-------------|-------------|
| `POST /scan/local` returns 403: "limited to localhost callers" | The caller is not on localhost, or the request came through Docker | Set `REFACTOR_SCOUT_ALLOW_REMOTE_FS=true` if intentional. |
| `POST /scan/local` returns 403: "Repository policy blocks" | The repository is opted out, denied or not on the allowlist, or HiveCore's rules block it | Check the repository lists in Controls. |
| `POST /scan/local` returns 400: "Could not access" or "is outside the configured allowed roots" | Path doesn't exist or is outside allowed roots | Verify the path is inside one of the paths listed in `REFACTOR_SCOUT_ALLOWED_ROOTS`. |
| `POST /scan/local` returns 400: "no readable allowed roots" | `REFACTOR_SCOUT_ALLOWED_ROOTS` not set, or none of its folders can be read | Set `REFACTOR_SCOUT_ALLOWED_ROOTS` to one or more absolute paths. |
| "Timed out cloning" | Large GitHub repo or slow network | Increase `REFACTOR_SCOUT_CLONE_TIMEOUT_SECS` (default: 120s). |
| "Could not start git clone" | `git` CLI not installed | Install git, or scan a local filesystem path instead. |
| Protected endpoints return 503 | Key not generated | Generate a key via `POST /auth/generate-key` from localhost. |
| `POST /auth/generate-key` returns 403: "already configured" | A key exists | Use the existing key. To replace a lost one, put the SHA-256 hash of a new key in `REFACTOR_SCOUT_API_KEY_HASH` and restart. |
| `POST /auth/generate-key` returns error about localhost | Remote bootstrap attempt without `PATCHHIVE_ALLOW_REMOTE_BOOTSTRAP` | Set `PATCHHIVE_ALLOW_REMOTE_BOOTSTRAP=true` if intentional. |
| Scan returns 0 opportunities | Repo has no files matching supported extensions, all are above 350 KB, or nothing crossed a threshold | Ensure the repo contains `.rs`, `.py`, `.js`, `.jsx`, `.ts`, `.tsx`, or `.go` files under 350 KB. |
| Health shows `"status": "degraded"` | Startup check failure or DB connectivity issue | Check `/startup/checks` for details. Verify `REFACTOR_SCOUT_DB_PATH` is writable. |
| Service token `X-PatchHive-Service-Token` rejected | Wrong token, a route that service tokens can't use, or a token set by hash, which can only read runs ([#265](https://github.com/patchhive/tendwright/issues/265)) | Generate the token via `POST /auth/generate-service-token`. |

## Related Products

- **HiveCore** — The PatchHive suite orchestrator. Can surface RefactorScout health, capabilities, run history, and cleanup opportunities via the `/runs` and `/capabilities` endpoints. HiveCore should not expand filesystem access beyond RefactorScout's own guardrails.
- **TrustGate** — A future write-capable flow ("Create refactor PR") would pass through TrustGate for approval before mutating a repository. RefactorScout stays read-only; TrustGate approves writes.

## Current Status

- **Version:** `0.1.0`
- **Stage:** Active development within the PatchHive monorepo.
- **Heuristics implemented:**
  - Oversized files (> 320 lines) — safety: medium
  - Oversized functions (> 60 lines, and at least 80 lines or 4 control-flow markers; higher floors for tables, schemas and stylesheets) — safety: medium
  - Repeated string literals (≥ 12 chars, 3 to 5 uses or more depending on kind) — safety: mostly medium, high only for strong cases
- **Supported languages:** Rust, Python, JavaScript, TypeScript (JSX/TSX), Go.
- **Scan cap:** 1,500 files max, 350 KB per file. Every opportunity is returned.
- **GitHub scanning:** Shallow clone (`--depth 1`, `--single-branch`), temporary directory, auto-cleanup on drop.

## Standalone Repository

RefactorScout should be developed in the PatchHive monorepo first. The standalone [`patchhive/refactorscout`](https://github.com/patchhive/refactorscout) repository is an exported mirror of this directory rather than a second source of truth.
