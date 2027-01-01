# SignalHive

<p align="center">
  <img src="../assets/patchhive3.png" width="120" alt="PatchHive logo" />
</p>

SignalHive is Tendwright's maintenance reconnaissance product. It scans GitHub signals and lightweight code markers to surface stale work, duplicate reports, recurring bug patterns, and hidden maintenance drag before anyone asks for a patch.

SignalHive keeps its standalone backend binary and exported product repo, while
its engine is also mounted in-process by the unified PatchHive backend. It owns
its frontend, SQLite data, GitHub discovery logic, and product workflow in both
deployment shapes.

---

## Product Role

SignalHive is the visibility-first layer of PatchHive. Its job is to find and explain maintenance pressure without changing repositories. It is entirely read-only: it never opens pull requests, mutates repositories, or posts issues.

---

## Core Workflow

```
Operator / HiveCore
    │
    │  POST /scan { search_query, topics, languages, ... }
    ▼
SignalHive Backend
    │
    ├── 1. Select target mode
    │       ├── Direct: fetch the exact `repo:owner/repository` target
    │       └── Discovery: the allowlisted repositories, or without an allowlist a
    │               GitHub search by query, topics, languages, and min_stars
    │               └── Safety filters: allowlist / denylist / opt_out
    ├── 2. For each repo: fetch open issues (non-PR)
    ├── 3. Analyze issues: stale backlog, duplicate candidates, recurring bug clusters
    ├── 4. Sort by issue-only priority score
    ├── 5. For every repo: scan TODO/FIXME via GitHub code search, waiting when GitHub's limit is reached
    └── 6. Compute final priority score, build signals/summary, persist to SQLite
    │
    ├── Enrich with trend (compare against previous scan with same params signature)
    └── Return ScanRecord JSON
```

---

## Inputs

### Request Body (`POST /scan`)

```json
{
  "search_query": "",
  "topics": [],
  "languages": ["rust"],
  "min_stars": 25,
  "max_repos": 8,
  "issues_per_repo": 30,
  "stale_days": 45
}
```

| Field | Type | If `0` | Description |
|-------|------|--------|-------------|
| `search_query` | string | — | GitHub discovery query, or `repo:owner/repository` for one direct target |
| `topics` | string[] | — | Extra search words, one per topic. They are not GitHub `topic:` filters |
| `languages` | string[] | — | Programming languages to filter by |
| `min_stars` | number | `25` | Discovery minimum star count (server-bounded to 1–1,000,000) |
| `max_repos` | number | `8` | Discovery repository cap (server-bounded to 1–25) |
| `issues_per_repo` | number | `30` | Max open issues to fetch per repo (server-bounded to 5–100) |
| `stale_days` | number | `45` | Days without update to consider an issue stale (server-bounded to 1–730) |

Every field is required. A missing one gives 422.

Run trigger and target mode are independent. `POST /scan` is an operator or
orchestration trigger; a saved schedule is a schedule trigger. Either may use a
direct repository or bounded discovery scope. Presets, schedules, scan history,
timelines, and suite schedule records preserve the selected target mode.

---

## Outputs

### Response (`ScanRecord`)

An example with its longer lists cut short:

```json
{
  "id": "550e8400-e29b-41d4-a716-446655440000",
  "created_at": "2026-06-28T10:30:00Z",
  "params": {
    "search_query": "",
    "topics": [],
    "languages": ["rust"],
    "min_stars": 25,
    "max_repos": 8,
    "issues_per_repo": 30,
    "stale_days": 45
  },
  "target_selection_mode": "discovery",
  "summary": {
    "total_repos": 4,
    "total_signals": 7,
    "top_repo": "owner/repo"
  },
  "repos": [
    {
      "full_name": "owner/repo",
      "repo_url": "https://github.com/owner/repo",
      "description": "A repository under maintenance pressure",
      "language": "Rust",
      "stars": 428,
      "open_issues": 34,
      "sampled_issues": 30,
      "stale_issues": 8,
      "unlabeled_issues": 3,
      "stale_bug_issues": 2,
      "stale_high_comment_issues": 1,
      "duplicate_candidates": [
        {
          "left_number": 101,
          "right_number": 205,
          "left_title": "Crash on startup when config file missing",
          "right_title": "Startup crash when config file missing",
          "similarity": 1.0
        }
      ],
      "recurring_bug_clusters": [
        {
          "label": "config / file / missing",
          "issue_count": 4,
          "shared_terms": ["config", "file", "missing"],
          "examples": [
            {
              "number": 101,
              "title": "Crash on startup when config file missing",
              "url": "https://github.com/owner/repo/issues/101",
              "updated_at": "2026-03-15T08:00:00Z",
              "age_days": 105,
              "comments": 7
            }
          ]
        }
      ],
      "todo_count": 14,
      "fixme_count": 3,
      "todo_available": true,
      "fixme_available": true,
      "priority_score": 58.5,
      "score_breakdown": [
        {
          "key": "stale_backlog",
          "label": "Stale backlog",
          "impact": 15.4,
          "max": 26.2,
          "detail": "8 of 30 sampled issues are stale"
        },
        {
          "key": "stale_bug",
          "label": "Stale bug pressure",
          "impact": 10.9,
          "max": 13.1,
          "detail": "2 stale bug-like issues are still open"
        }
      ],
      "summary": "Recurring bug pattern 'config / file / missing' appears across 4 sampled issues · 2 stale bug-like issues are still open",
      "signals": [
        "Recurring bug pattern 'config / file / missing' appears across 4 sampled issues",
        "2 stale bug-like issues are still open",
        "8 of 30 sampled issues look stale"
      ],
      "issue_examples": [
        {
          "number": 101,
          "title": "Crash on startup when config file missing",
          "url": "https://github.com/owner/repo/issues/101",
          "updated_at": "2026-03-15T08:00:00Z",
          "age_days": 105,
          "comments": 7
        }
      ],
      "warnings": [],
      "trend": {
        "status": "rising",
        "compared_to_scan_id": "previous-uuid",
        "compared_to_created_at": "2026-06-21T10:30:00Z",
        "previous_priority_score": 45.4,
        "priority_delta": 13.1,
        "stale_delta": 3,
        "duplicate_delta": 0,
        "marker_delta": 2,
        "recurring_delta": 1
      }
    }
  ],
  "warnings": [],
  "trigger_type": "operator",
  "schedule_name": null,
  "trend": {
    "compared_to_scan_id": "previous-uuid",
    "compared_to_created_at": "2026-06-21T10:30:00Z",
    "total_repos_delta": 0,
    "total_signals_delta": 2,
    "new_repos": 0,
    "dropped_repos": 0,
    "rising_repos": 1,
    "improving_repos": 0,
    "steady_repos": 3,
    "comparable_repos": 4,
    "cohort_comparable": true
  }
}
```

### Priority Score

The priority score is the sum of eight factors, which together can reach 100:

| Factor | Max Impact | What it measures |
|--------|-----------|------------------|
| Stale backlog | 26.2 | Ratio of stale issues plus count bonus |
| Stale bug pressure | 13.1 | Stale issues with a bug label or a bug word in the title |
| Stalled discussions | 10.5 | Stale issues with ≥ 3 comments |
| Recurring bug pattern | 13.1 | Clusters of bug-like issues sharing key terms |
| Duplicate issue pressure | 12.4 | Title-similarity overlap between open issues |
| Triage gap | 8.7 | Unlabeled issues indicating triage drift |
| Code-search matches | 8.7 | Files that contain TODO or FIXME |
| Open issue density | 7.3 | Issues per star, normalized |

Each factor in `score_breakdown` has its `max`. A factor at its maximum does not grow any
more: a repository with 3 stale bugs and one with 30 get the same points for them.

Repositories with the same score are ordered by stale bug reports, then stale issues, then
stars, then name. The API, the saved scan and the page all use this order.

A saved scan whose factors have no `max` was scored on an older scale. SignalHive works out
its scores, and which repository came first, once when it starts.

---

## Safety Boundary

SignalHive is **read-only**. It does not open pull requests, mutate repositories, or post issues. It does not require AI for its base loop.

Repository safety controls (applied before direct reads and retained during discovery):

- `opt_out` wins over all other controls — repos here are always excluded
- `denylist` excludes direct targets and repositories that match discovery
- `allowlist`: as soon as it has an entry, a discovery scan reads only those repositories (up to `max_repos`) and ignores query, topics, languages and stars. A direct target must be on it
- When allowlist is empty and no search query/topics/languages are provided, the scan is rejected with a 400 error
- Ambiguous policy fails closed: invalid list types are rejected by `normalize_repo_list_type`

The lists are shared with every PatchHive product on the same database. SignalHive also reads
the public opt-out list when it starts and every five minutes. `PATCHHIVE_OPT_OUT_LIST=off`
stops that.

---

## Local Development

```bash
cd products/signal-hive
[ -e .env ] || cp .env.example .env
../../scripts/set-suite-api-key.sh --products signal-hive --no-suite   # asks for the key you sign in with
mkdir -p data && sudo chown 10001:10001 data   # the container runs as this user
docker compose up --build
```

[Running one product alone](README.md#running-one-product-alone) explains the extra steps.

### Default Ports

| Layer | URL |
|-------|-----|
| Backend | `http://localhost:8010` |
| Frontend | `http://localhost:5174` |

Backend: `http://localhost:8010`
Frontend: `http://localhost:5174`

### Split Workflow

```bash
# Terminal 1
cd products/signal-hive/backend
[ -e .env ] || cp ../.env.example .env
cargo run

# Terminal 2
cd products/signal-hive/frontend
npm install
VITE_API_URL=http://127.0.0.1:8010 npm run dev
```

---

## Configuration

| Variable | Default | Description |
|----------|---------|-------------|
| `PATCHHIVE_GITHUB_TOKEN_RO` | — | Suite-wide classic PAT. Use `public_repo` for public repositories or `repo` for private repositories |
| `SIGNAL_DB_PATH` | `signal-hive.db` | SQLite database file path. Ignored when `PATCHHIVE_DB_PATH` is set, as in the unified backend |
| `SIGNAL_DB_POOL_SIZE` | `PATCHHIVE_DB_POOL_SIZE`, or `4` | SQLite connection pool size |
| `SIGNAL_PORT` | `8010` | Backend HTTP port |
| `SIGNAL_API_KEY_HASH` | — | SHA-256 hash, in hex, of the operator API key. Without it, generate the first key on the page |
| `SIGNAL_SERVICE_TOKEN_HASH` | — | Service-token record, written by `POST /auth/generate-service-token` (optional). A SHA-256 hash set by hand also works, but its token can only read runs |
| `PATCHHIVE_ALLOW_REMOTE_BOOTSTRAP` | — | Set to `true` to allow API key generation from non-localhost |
| `RUST_LOG` | `info` | Logging level |

SignalHive also reads the shared settings in
[CONFIGURATION_STANDARDS.md](../CONFIGURATION_STANDARDS.md#shared--suite-level-variables): listen
address, CORS, proxy trust, rate limits, database, settings file and the public opt-out list.

### GitHub Token Scopes

Use a classic token with `public_repo` for public repositories, or `repo` if private ones are in
scope. That covers repositories, issues and code search. See
[github-token-scopes.md](../github-token-scopes.md).

### Auth Setup

To keep the same password across SignalHive, TrustGate, RepoReaper, and HiveCore, run `./scripts/set-suite-api-key.sh --stack first` from the monorepo root and restart the stack. For every PatchHive product, run `./scripts/set-suite-api-key.sh` with no extra flags.

To give HiveCore a dedicated machine credential instead of reusing the operator login secret, generate a service token from `POST /auth/generate-service-token` and save that token in HiveCore Settings.

---

## Technical Architecture

### Service Layout

```
products/signal-hive/
├── backend/
│   └── src/
│       ├── main.rs                ── Loads settings, starts the server
│       ├── lib.rs                 ── Router, auth settings, health, list, preset and schedule handlers
│       ├── models.rs              ── Request/response types (ScanParams, RepoSignal, etc.)
│       ├── db.rs                  ── SQLite persistence (re-exports its modules)
│       ├── db/
│       │   ├── schema.rs          ── Schema init, migrations, connection pool
│       │   ├── repos.rs           ── Repo lists, presets, scan count
│       │   ├── scans.rs           ── Save/list/get scan records, timeline, trend lookups
│       │   └── schedules.rs       ── Scan schedule persistence and claiming
│       ├── github.rs              ── GitHub API integration (discovery, issues, code search)
│       ├── pipeline.rs            ── Re-exports its modules
│       ├── pipeline/
│       │   ├── routes.rs          ── Route handlers for scan, history, presets, schedules, smoke
│       │   ├── scanning.rs        ── Scan execution orchestration, trend enrichment, reports, scheduler
│       │   ├── analysis.rs        ── Per-repo analysis: issue draft + marker collection
│       │   ├── scoring.rs         ── Issue analysis, duplicate detection, bug clustering, scoring
│       │   └── utils.rs           ── Parameter clamping, age calc, title tokenization, label helpers
│       ├── startup.rs             ── Config validation checks
│       └── state.rs               ── Shared AppState (reqwest Client, 20s timeout)
├── frontend/                      ── Web page
├── docker-compose.yml             ── Docker deployment
├── .env.example                   ── Configuration template
└── README.md                      ── Product README
```

### Dependencies

- **Axum** — HTTP server and routing
- **patchhive-product-core** — Auth macros, SQLite pool, startup checks, rate limiting, CORS
- **patchhive-github-data** — Shared GitHub API client (search, issues, code search, token validation)
- **reqwest** — HTTP client to GitHub REST API (20-second timeout)
- **rusqlite** — SQLite driver
- **serde / serde_json** — Serialization
- **chrono** — Timestamp handling
- **uuid** — Scan record IDs
- **tokio** — Async runtime
- **tracing** — Structured logging

### Data Flow

1. **Target Selection** — `github::discover_repositories` either fetches one explicit `repo:owner/repository` target, reads the allowlisted repositories, or, without an allowlist, searches GitHub by query/topics/languages/min_stars. Denylist and opt-out apply in every case
2. **Issue Analysis** — `scoring::issue_signals` computes stale counts, duplicate candidates (Jaccard title similarity ≥ 0.72), and recurring bug clusters (graph-connected bug issues sharing ≥ 2 terms at ≥ 0.34 similarity)
3. **Marker Scanning** — `analysis::collect_marker_counts` searches every repository for `TODO` and `FIXME`. It waits up to 70 seconds for GitHub's code-search limit to reset. A count it can't get is marked unavailable
4. **Scoring** — `scoring::priority_score` combines all factors into a 0–100 priority score with per-factor breakdown
5. **Persistence** — Scan results saved to SQLite (scans + repo_signals + metadata)
6. **Trend Enrichment** — If a previous comparable scan exists, per-repo and scan-level trend deltas are computed. Direct comparisons ignore discovery-only fields such as topics, languages, stars, and repo cap.
7. **Scheduler** — Background `tokio::spawn` loop polls every 60s for due scan schedules

### Extensibility Points

- Additional discovery methods can be added (org-based, starred-by-user, etc.)
- New code markers can be detected
- Alternative scoring algorithms can be plugged in
- Additional output formats can be generated

---

## API Endpoints

| Method | Path | Auth | Description |
|--------|------|------|-------------|
| `GET` | `/capabilities` | Public | Advertises SignalHive's capabilities to HiveCore |
| `GET` | `/health` | Public | Service health, DB status, auth status, scan counts, repo list counts, schedule status |
| `GET` | `/startup/checks` | Public | Logged startup validation results |
| `GET` | `/auth/status` | Public | Whether auth is configured and enabled |
| `POST` | `/auth/login` | Public | Verify an API key |
| `POST` | `/auth/generate-key` | Localhost only | Generate first API key (one-shot) |
| `POST` | `/auth/generate-service-token` | API key (localhost before a key exists) | Generate first service token for HiveCore |
| `POST` | `/auth/rotate-service-token` | API key (localhost before a key exists) | Rotate service token |
| `GET` | `/runs` | API key / Service token | The same 25 scans as `/history`, in the HiveCore run format |
| `GET` | `/runs/:id` | API key / Service token | Full scan record by ID (same as `/history/:id`) |
| `GET` | `/overview` | API key | Totals of the latest 25 scans, and the latest 6 scans |
| `POST` | `/smoke` | API key / Service token | Smoke check — verify SignalHive is ready without running a live GitHub scan |
| `GET` | `/presets` | API key | List saved scan presets |
| `POST` | `/presets` | API key | Save a scan preset |
| `DELETE` | `/presets/:name` | API key | Delete a scan preset |
| `GET` | `/schedules` | API key | List scan schedules |
| `POST` | `/schedules` | API key | Save a scan schedule |
| `DELETE` | `/schedules/:name` | API key | Delete a scan schedule |
| `POST` | `/schedules/:name/run` | API key / Service token | Trigger a saved scan schedule immediately |
| `GET` | `/repo-lists` | API key | List all repo list entries (allowlist, denylist, opt_out) |
| `POST` | `/repo-lists` | API key | Add a repo to a list (allowlist/denylist/opt_out) |
| `DELETE` | `/repo-lists/*repo` | API key | Remove a repo from one list: `?list_type=allowlist`, `denylist` or `opt_out` (required) |
| `POST` | `/scan` | API key / Service token | Run a signal scan with the given params |
| `GET` | `/history` | API key | List recent scan history (last 25 scans) |
| `GET` | `/history/:id` | API key | Get full scan record by ID |
| `GET` | `/history/:id/timeline` | API key | Get trend timeline for a scan (same-params historical comparison, up to 12 points) |
| `GET` | `/history/:id/report` | API key | Get a Markdown report for a scan |

### Request Shapes

#### `POST /scan`

Body: `ScanParams` (see Inputs section above).

For a direct scan, set `search_query` to `repo:owner/repository`. The response,
history row, and timeline point then expose `target_selection_mode: "direct"`.

#### `POST /presets`

```json
{
  "name": "weekly-rust-scan",
  "params": {
    "search_query": "",
    "topics": ["database", "async"],
    "languages": ["rust"],
    "min_stars": 50,
    "max_repos": 12,
    "issues_per_repo": 30,
    "stale_days": 45
  }
}
```

#### `POST /schedules`

```json
{
  "name": "weekly-rust-scan",
  "params": { ... },
  "cadence_hours": 168,
  "enabled": true
}
```

#### `POST /repo-lists`

```json
{
  "repo": "owner/repo",
  "list_type": "allowlist"
}
```

Valid `list_type` values: `allowlist`, `denylist` (or `blocklist`), `opt_out` (or `opt-out` / `optout`).

#### `POST /auth/login`

```json
{
  "api_key": "sh-..."
}
```

### Response Shapes

#### `GET /health`

```json
{
  "status": "ok",
  "version": "0.1.0",
  "product": "SignalHive by PatchHive",
  "scan_count": 42,
  "auth_enabled": true,
  "config_errors": 0,
  "db_ok": true,
  "db_path": "signal-hive.db",
  "github_ready": true,
  "github": { "token_configured": true, "token_verified": true },
  "read_only": true,
  "repo_lists": {
    "allowlist": 2,
    "denylist": 1,
    "opt_out": 0
  },
  "schedules": {
    "total": 3,
    "enabled": 2,
    "next_run_at": "2026-07-05T10:30:00Z"
  }
}
```

#### `POST /smoke`

```json
{
  "ok": true,
  "service": "signal-hive",
  "check": "smoke_check",
  "scan_count": 25,
  "latest_scan_id": "550e8400-e29b-41d4-a716-446655440000",
  "message": "SignalHive accepted HiveCore service-token dispatch without running a live GitHub scan."
}
```

`scan_count` is at most 25 here. `/health` has the total.

#### `GET /capabilities`

Representative contract excerpt (the live response also includes smoke and
saved-schedule actions):

```json
{
  "schema_version": "patchhive.product.contract.v1",
  "product_slug": "signal-hive",
  "display_name": "SignalHive",
  "version": "0.1.0",
  "standalone": true,
  "operating_modes": {
    "triggers": ["operator", "orchestration", "schedule"],
    "target_selection": ["direct", "discovery"]
  },
  "actions": [
    {
      "id": "scan",
      "label": "Run signal scan",
      "method": "POST",
      "path": "/scan",
      "description": "Surface maintenance signals for a direct repository target or repositories discovered from a bounded scope.",
      "starts_run": true,
      "destructive": false,
      "effect": { "kind": "writes_local_state" },
      "approval": "automatic",
      "read_only": false,
      "mutating": true,
      "scheduleable": true,
      "operating_modes": {
        "triggers": ["operator", "orchestration", "schedule"],
        "target_selection": ["direct", "discovery"]
      }
    }
  ],
  "links": [
    { "id": "overview", "label": "Overview", "path": "/overview" },
    { "id": "history", "label": "History", "path": "/history" },
    { "id": "presets", "label": "Presets", "path": "/presets" },
    { "id": "schedules", "label": "Schedules", "path": "/schedules" }
  ]
}
```

#### `GET /history/:id/report`

```json
{
  "filename": "signalhive-report-550e8400.md",
  "markdown": "# SignalHive by PatchHive\n\n> Maintenance visibility before automation\n\n## Scan 550e8400-...\n\n- Scan ID: `550e8400-...`\n- Trigger: `operator`\n- ...",
  "exported_at": "2026-06-28T10:30:00Z"
}
```

The frontend also creates a self-contained HTML dashboard snapshot from the
saved scan and comparable timeline. The snapshot is generated entirely in the
browser, escapes repository evidence before rendering, and does not add a new
backend write path.

### Auth

- **An API key is required.** Generate the first one, or set `SIGNAL_API_KEY_HASH`. Until there is a key or a service token, every endpoint that is not public answers 503.
- **Service token auth** for HiveCore dispatch. Enabled by generating a token with `POST /auth/generate-service-token`.
- A service token may call only `/scan`, `/smoke`, `/schedules/{name}/run`, and `GET /runs` and `/runs/{id}`. The API key works everywhere.
- Public paths: `/health`, `/auth/*`, `/capabilities`, `/startup/checks`.
- Key generation limited to localhost bootstrap (or `PATCHHIVE_ALLOW_REMOTE_BOOTSTRAP`).

### Error Responses

```json
{
  "error": "Provide a target repository, search query, topic, or language, or configure an allowlist."
}
```

| Status | Meaning |
|--------|---------|
| 400 | Invalid request body, malformed direct target, missing scope, or empty params with no allowlist |
| 401 | Missing or invalid API key / service token |
| 403 | Direct target blocked by allowlist, denylist, or opt-out policy, or a service token used where it isn't allowed |
| 404 | Scan ID not found in history |
| 422 | A field is missing or has the wrong type |
| 429 | Too many requests. See `Retry-After` |
| 500 | Internal error (logged), or `/schedules/:name/run` with an unknown name |
| 503 | No key exists yet, or saved history could not be read |

---

## Scoring & Signal Detection

### Priority Score Formula

```
stale_backlog_impact     = min(stale_ratio * 34, 24) + min(stale_count * 2.2, 12)
stale_bug_impact         = min(stale_bug_count * 7.5, 18)
stalled_discussion       = min(stalled_high_comment_count * 4.8, 14.4)
recurring_bug_impact     = min(min(recurring_issue_count, 6) * 2.8 + cluster_count * 3.5, 18)
duplicate_impact         = min(similarity_sum * 10, 14) + (pair_count ≥ 2 ? 3 : 0)
triage_gap               = min(unlabeled_ratio * 18 + min(unlabeled_count, 4) * 1.4, 12)
marker_impact            = min(min(todo, 20) * 0.45 + min(fixme, 15) * 0.8, 12)
issues_per_100_stars     = open_issues / max(stars, 25) * 100
density_impact           = max((issues_per_100_stars - 10) * 0.35, 0)  capped at 10

each factor = points * 100 / 137.4   (137.4 is the most points that all eight can have)
total       = sum(factors)
```

### Duplicate Detection

Compares every pair of open issues using Jaccard similarity of title tokens (stop words removed, case-insensitive). Threshold: ≥ 0.72 similarity, with at least two shared words. If one title contains the other, and both have more than 10 characters without their stop words, a floor of 0.78 is applied. All pairs are returned, strongest first.

### Recurring Bug Clustering

Filters bug-like issues (label match or title hint), extracts significant tokens (excluding generic bug-related words), builds a graph of issues sharing ≥ 2 tokens at ≥ 0.34 similarity, finds connected components (minimum 2 issues). Each cluster gets a label from its top shared terms, three at most. All clusters are returned, largest first.

### Trend Calculation

Trend compares each scan against the most recent previous scan with the same params signature. Per-repo deltas are computed for priority score, stale count, duplicates, markers, and recurring bugs. A repo is classified as:
- **rising** — priority delta ≥ 5, or stale ≥ 2, or duplicates/recurring > 0, or markers ≥ 3 (and not improving)
- **improving** — priority delta ≤ -5, or stale ≤ -2, or duplicates/recurring < 0, or markers ≤ -3 (and not rising)
- **steady** — otherwise
- **new** — repo not present in previous scan

---

## Monitoring

### Health Endpoint (`GET /health`)

See response shape above. Key fields:

| Field | What it tells you |
|-------|-------------------|
| `status` | `"ok"` or `"degraded"` — degraded on startup errors or DB failure |
| `scan_count` | Total scans stored in database |
| `db_ok` | Whether the SQLite database is reachable |
| `config_errors` | Count of failed startup validations |
| `read_only` | Always `true` (SignalHive never writes to GitHub) |
| `repo_lists` | Counts of allowlist, denylist, opt_out entries |
| `schedules` | Total and enabled schedules with next run time |

### Key Metrics

| Metric | Source | What it tells you |
|--------|--------|-------------------|
| `scan_count` | DB | Total signal scans performed |
| `config_errors` | Startup checks | Count of failed startup validations |
| `db_ok` | DB probe | Whether SQLite is reachable |
| `repo_lists.*` | DB | Number of allowlist/denylist/opt_out entries |
| `schedules.*` | DB | Schedule health and next expected run |

---

## Deployment

### Docker

```yaml
# docker-compose.yml excerpt
services:
  backend:
    build:
      context: ../..
      dockerfile: docker/backend-product.Dockerfile
      args: { PRODUCT_SLUG: signal-hive, BINARY_NAME: signal-hive }
    ports: ["8010:8000"]
    volumes: ["./data:/data"]
    environment:
      - SIGNAL_DB_PATH=/data/signal-hive.db
      - SIGNAL_PORT=8000
    env_file: [.env]
  frontend:
    build:
      context: ../..
      dockerfile: products/signal-hive/frontend/Dockerfile
    ports: ["5174:8080"]
```

### Production Checklist

1. Set `PATCHHIVE_GITHUB_TOKEN_RO` with appropriate scopes
2. Set `SIGNAL_API_KEY_HASH` before the first start (`./scripts/set-suite-api-key.sh --products signal-hive --no-suite`)
3. Generate a service token with `POST /auth/generate-service-token` if HiveCore must start scans
4. Keep `./data` (Compose) or the file in `SIGNAL_DB_PATH` on persistent storage
5. Create scan schedules as needed via `POST /schedules`

### Resource Requirements

- **Backend:** ~256 MB RAM, 1 CPU core (scales with concurrent scans)
- **Frontend:** ~256 MB RAM
- **Database:** SQLite file storage (size depends on scan history retention)

---

## Troubleshooting

| Symptom | Likely Cause | Check |
|---------|--------------|-------|
| `POST /scan` returns 400 | No search query, topics, languages, or allowlist configured | Provide at least one filter or add repos to the allowlist |
| Scan discovers no repos | GitHub search returned empty; token may lack permissions | Check that `PATCHHIVE_GITHUB_TOKEN_RO` has `public_repo` or `repo`; try a broader query |
| TODO/FIXME counts are missing | GitHub code search limits or a missing token scope | Look at `todo_available` and `fixme_available` and the scan's warnings. Check that the token has `public_repo` or `repo` |
| "GitHub code search rate-limited TODO/FIXME scanning" warning | GitHub code search API rate limit hit mid-scan | Lower `max_repos`, or leave more time between scans |
| `db_ok: false` in health response | SQLite file path wrong, disk full, or permission denied | Check `SIGNAL_DB_PATH` and verify filesystem |
| Auth errors on `/scan` or `/schedules/:name/run` | Service token missing, replaced, or a hash set by hand (403) | `/auth/generate-service-token` for a first token, `/auth/rotate-service-token` to replace one |
| Schedules not running | Scheduler polls every 60s; schedule may be disabled or next_run_at in the future | Verify `enabled: true` and check `next_run_at` in `GET /schedules` |
| `401 UNAUTHORIZED` on login | Wrong API key, or `SIGNAL_API_KEY_HASH` is not the key's SHA-256. Without any key, login answers 503 | Set the hash again with `./scripts/set-suite-api-key.sh --products signal-hive --no-suite` and restart |
| A repository is missing from the result | Its issues could not be read, or a list excludes it | Read the scan's `warnings` |
| A repository shows no issues | It has no open issues | Nothing to fix |

---

## Related Products

| Product | Relationship |
|---------|--------------|
| **HiveCore** | Primary consumer — dispatches scans via service token, monitors health and capabilities |
| **RepoReaper** | Downstream — candidates from SignalHive scans can be handed off to RepoReaper for automated patch generation |

---

## Current Status

| Area | Status |
|------|--------|
| Repository discovery (query, topics, languages, stars) | ✅ Implemented |
| Issue analysis (stale counts, duplicate detection, bug clustering) | ✅ Implemented |
| TODO/FIXME code marker scanning | ✅ Implemented |
| Priority scoring with score breakdown | ✅ Implemented |
| Trend comparison against previous scans | ✅ Implemented |
| Markdown report generation | ✅ Implemented |
| Scan presets (save/load/delete) | ✅ Implemented |
| Scan schedules with background scheduler | ✅ Implemented |
| Repo lists (allowlist, denylist, opt_out) | ✅ Implemented |
| Auth (API key + service token) | ✅ Implemented |
| Capabilities advertisement | ✅ Implemented |
| HiveCore smoke check endpoint | ✅ Implemented |
| History & timeline APIs | ✅ Implemented |
| Web page (radar, history, controls, checks, scan settings) | ✅ Implemented |
| HiveCore integration | ✅ Service token dispatch |
| Database migrations (column additions) | ✅ Implemented |
| Organization-based discovery | ❌ Future |
| Star-based discovery | ❌ Future |
| Webhook-triggered scans | ❌ Future |
| Cross-product signal aggregation | ❌ Future |
| Automated handoff to RepoReaper | ✅ Implemented through HiveCore finding receipts and the leased work engine |

---

## Standalone Repository

The PatchHive monorepo is the source of truth for SignalHive development. The standalone [`patchhive/signalhive`](https://github.com/patchhive/signalhive) repository is an exported mirror of this directory.
