# PatchHive Registry

**Status: partial.** The opt-outs and the site are built. Publishing an installation is not.

The PatchHive Registry is PatchHive's public evidence service. Today it keeps the
verified opt-outs that every Tendwright installation reads, and it shows what became of
PatchHive's own pull requests. Later it may also show installations whose operators opt in.

Each section says where it stands:

- **Built:** it's in the code on `main`.
- **Partial:** some of it is, and the section says what isn't.
- **Proposed:** a design. Nothing does it yet.

The registry is ready to host but not online yet. See
[Hosting the registry](registry-hosting.md).

The whole idea, of which only the two GitHub paths are built:

```text
Products -> HiveCore -> PatchHive Registry -> patchhive.dev
GitHub reconciliation ------------^
Repository-owner controls --------^
```

Products should not each phone home independently. HiveCore is the suite brain,
so HiveCore is the one that would collect local state, sanitize it, and publish only the
allowed registry snapshot. The Registry is not the brain. It is the public
evidence and policy relay. A local Tendwright installation keeps working when the
Registry is unavailable, with one exception: RepoReaper writes nothing to GitHub
without a public opt-out list from the last 24 hours. With
`PATCHHIVE_OPT_OUT_LIST=off` it needs no list, but writes only to repositories that
its GitHub account administers.

## What Works Today

**Status: built.** Everything here is in `services/patchhive-registry`.

**The site.** `/` is the overview, and `/activity`, `/statistics` and `/milestones` show what
came of the public pull requests of PatchHive's own account. Every number is read from GitHub.
No installation reports one. 30, 60 and 90 days after a merge the registry looks whether the
lines of the fix are still there, and names the commit that changed them if they aren't.

**Opt-outs.** `/opt-out` is the page where a repository's administrator opts it out, or takes
that back, by signing in with GitHub. Every product except RepoMemory reads the public list.
[HiveCore repository safety and PR budgets](hivecore-repository-safety-and-pr-budgets.md) says
what an opt-out does.

**Installations.** An installation can register, and then send a snapshot and smoke results with
a token of its own. HiveCore doesn't do that yet, so nothing uses this part.

```text
GET    /health
GET    /v1/public/contributions
GET    /v1/public/repository-opt-outs
POST   /v1/repository-opt-outs
DELETE /v1/repository-opt-outs/:owner/:repo
GET    /v1/sync/repository-opt-outs           keyed, for older installs
POST   /v1/installs/register
POST   /v1/installs/:install_id/heartbeat
POST   /v1/installs/:install_id/smoke
GET    /v1/public/installs
GET    /v1/public/installs/:public_slug
```

The [service's README](../services/patchhive-registry/README.md) has the settings and the
headers that each route needs.

Not built: HiveCore as a publisher, contributions of other installations, changing visibility,
replacing a token, deleting an installation, and Maintenance Briefs. The site must not suggest
that any of those is live, and sample data must be labeled as a demo.

## Visibility

**Status: partial.** The registry accepts the modes in the first four rows when an installation
registers. HiveCore has no setting for them yet, and nothing can change the mode afterwards.

| Mode | Name in the code | Who sees it | Status |
| --- | --- | --- | --- |
| Disabled | `disabled` | Nobody. HiveCore sends nothing. This is the default for an installation. | Built |
| Anonymous | `anonymous` | Nobody sees the installation. Its counts of products, versions and smoke results can go into totals. | Partial: stored, no totals yet |
| Named private | `named-private` | Only the operator, for example as "Jeremy local lab". | Partial: stored, no operator page yet |
| Public | `public-demo` | Everyone: a profile with products, their status and the latest smoke results. Versions, image tags and notes are left out. | Built, and to be renamed `public` |
| Unlisted | none | Anyone with the link. It isn't in the directory or in totals. | Proposed |

Use these names, and no others, for the same ideas.

- Public mode needs its own confirmation, because visitors can see it.
- Moving to greater visibility always requires fresh consent.
- Reducing visibility must remove the profile from affected public reads immediately.

## Non-Goals

The registry should not become:

- A remote-control service for local products.
- A cloud dependency for local PatchHive use.
- A place where product secrets, tokens, logs, repo names, file paths, issue
  contents, PR contents, or local machine details are uploaded by default.
- A replacement for HiveCore.
- A hidden telemetry system.

Local PatchHive must continue to work with the registry completely disabled. For
RepoReaper's writes, that takes `PATCHHIVE_OPT_OUT_LIST=off`.

## Canonical Community And Contribution Model

**Status: partial.** The first of the three surfaces below is built. Profiles and collective
impact are proposed.

The Registry may show PatchHive-operated activity and opted-in community
Tendwright installations. Its purpose is to make collective helpful
contribution visible, not to create competition. It must never ship
leaderboards, rankings, streaks, competitive scores, "top contributor" labels,
acceptance-rate comparisons, or volume-based rewards.

The public Registry has three evidence surfaces:

1. **PatchHive-operated contributions:** public PRs opened by PatchHive-owned
   identities and reconciled directly against GitHub.
2. **Community installation profiles:** outbound-only, sanitized snapshots and
   selected public contribution references submitted by operators who opted in.
3. **Collective impact:** evidence-backed totals across eligible public records,
   presented without comparing or ordering installations or people.

An installation profile may show its own factual history, enabled product
slugs, coarse readiness, versions, aggregate activity selected by the operator,
and last-report time. The Registry never probes a local installation, requires
an inbound port, receives a HiveCore control credential, or describes a
heartbeat as proof that an instance is currently reachable.

Visibility is the operator's choice. See [Visibility](#visibility).

Public fields carry provenance and freshness. At minimum, consumers distinguish
`github_verified`, `instance_reported`, `stale`, `verification_failed`,
`not_observed`, and `unknown`. These states must not collapse into zero counts,
a reassuring status, or a single `verified` boolean.

Contribution statistics are summaries over durable public PR references. The
outcome lifecycle distinguishes open, merged, closed without merge,
verification failed, not observed, and unknown evidence. Only GitHub-observed
records contribute to verified totals; instance-reported counts stay labeled
and separate.

A real public PR verifies a GitHub lifecycle, but not which installation created
it. Installation attribution additionally requires a Registry-issued receipt
bound before publication or a GitHub identity whose control the operator
verified. Product attribution requires structured publication evidence or PR
disclosure and is never guessed from prose, repository topic, or author alone.

Useful non-competitive summaries include:

- verified PRs opened, currently open, merged, and closed without merge;
- public repositories helped by at least one verified merged contribution;
- maintenance categories addressed;
- outcome totals over an explicit time window;
- median time to first public maintainer response or merge when observable; and
- observation timestamps with links to the underlying public PRs.

Unsuccessful outcomes remain visible and may feed reviewed FailGuard learning;
they are not hidden to improve a score.

## Privacy Boundary

**Status: partial.** The registry keeps only the snapshot's known fields, and a public
profile leaves out versions, image tags and notes. The preview and the
consent for each field belong to HiveCore's publisher, which is proposed.

The registry is opt-in and sanitized by default.

Never send:

- GitHub tokens, API keys, service tokens, AI provider keys, or suite bootstrap
  secrets.
- Raw logs.
- Local filesystem paths.
- Private repo names or URLs.
- Issue titles, PR titles, commit messages, or file names from private targets.
- Product `.env` values.
- Usernames or machine hostnames unless explicitly configured for a public demo.

Allowed by default after opt-in:

- Installation ID generated by HiveCore.
- HiveCore version.
- Product slugs and versions.
- Product status categories such as `online`, `degraded`, `offline`, or
  `blocked`.
- Capability IDs and contract versions.
- Smoke tier names, timestamps, and pass/warn/fail counts.
- Image mode and image tag summary.
- Whether launcher support is available.
- The installation's [visibility](#visibility).

Richer data should require explicit per-install and per-field consent.

## HiveCore Snapshot Shape

**Status: partial.** The registry accepts this shape. HiveCore doesn't make it yet.

HiveCore should expose it locally first, where the operator can look at it:

```text
GET /registry/snapshot
```

Example response:

```json
{
  "schema_version": "registry.snapshot.v1",
  "install_mode": "anonymous",
  "install_id": "hc_01j...",
  "generated_at": "2026-06-15T18:00:00Z",
  "hivecore": {
    "version": "0.1.0",
    "status": "online",
    "launcher_available": true,
    "suite_bootstrap_enabled": true
  },
  "fleet": {
    "products_total": 12,
    "products_online": 12,
    "products_degraded": 0,
    "products_blocked": 0,
    "products_paired": 12
  },
  "products": [
    {
      "slug": "signal-hive",
      "version": "0.1.0",
      "status": "online",
      "capability_ids": ["scan", "smoke_check"],
      "contract_version": "product-api-contract-v1",
      "image_tag": "main"
    }
  ],
  "smoke": {
    "latest_tier": "read-only-fleet",
    "latest_status": "ready",
    "passed": 47,
    "warned": 16,
    "failed": 0,
    "skipped": 0
  }
}
```

The local snapshot endpoint is useful even before the hosted registry exists.
It gives the website, docs, and local demos one stable contract to consume.

## Planned Registry API

**Status: proposed.** These come on top of the routes under
[What works today](#what-works-today). Once the local snapshot is stable, HiveCore can send it
to the registry, and these let an operator take things back.

```text
POST   /v1/installs/:install_id/briefs
POST   /v1/installs/:install_id/briefs/:snapshot_id/unpublish
POST   /v1/installs/:install_id/contributions
PATCH  /v1/installs/:install_id/visibility
DELETE /v1/installs/:install_id
GET    /v1/public/contributions/summary
GET    /v1/public/briefs/:owner/:repo
GET    /v1/public/briefs/:owner/:repo/versions/:snapshot_id
```

Registration already returns a token that only lets that installation update its own record.
HiveCore should store it locally.

Heartbeats should be idempotent and rate-limited. The registry should tolerate
offline installs and show stale status clearly instead of pretending the fleet is
still live.

Contribution submission accepts bounded public PR
references and source attribution, then queues independent GitHub verification;
it does not accept an installation's claimed merge state as verified truth.

Publishing a brief should use the installation's scoped
registry token plus an explicit per-brief approval record. The latest brief
endpoint may resolve a current public pointer, but every stored version should
remain addressable by an immutable snapshot ID.

Snapshot immutability means published content is never edited in place; it does
not mean publication is irreversible. An authenticated unpublish action should
remove the snapshot from public indexes and latest pointers, return `410 Gone`
for its former public version route, and retain a tombstone plus audit record.
Registry administrators need a narrowly controlled hard-delete path for leaked
secrets, legal requirements, repository-owner opt-outs, and compromised
installations. An active repository opt-out blocks new publication and
unpublishes existing latest pointers without rewriting snapshot history.

## Maintenance Brief Hosting Architecture

**Status: proposed.**

Public Maintenance Briefs should use the same private-to-public boundary as
other Registry data:

```text
Specialist products
    -> HiveCore suite run and private Maintenance Brief
    -> operator preview, redaction, and publication approval
    -> PatchHive Registry versioned public snapshot
    -> patchhive.dev report, download, trend, showcase, and badge views
```

Responsibilities remain separate:

- **Specialist products** own analysis, product-specific evidence, findings,
  scores, warnings, and run history.
- **HiveCore** owns cross-product orchestration, private evidence links,
  coverage/freshness calculation, suggested-action state, and construction of
  the complete private brief.
- **The operator** previews the exact public payload, removes or suppresses
  fields when needed, and explicitly approves each published brief.
- **The Registry** authenticates publication, enforces a public schema and size
  limits, stores immutable/versioned sanitized snapshots, exposes public reads,
  and marks the latest snapshot stale when its freshness window expires.
- **`patchhive.dev`** renders the polished public experience. It does not receive
  local product credentials, read private product APIs, or reconstruct missing
  evidence in the browser.

The public schema is an allowlist, not a recursive copy of the private brief.
It must reject arbitrary HTML or executable content, private or loopback URLs,
local filesystem paths, credentials, private product API references, and
unrecognized embedded fields. Public links must use typed link kinds and
allowed HTTPS hosts. Product/run/finding identifiers may be retained for audit
correlation only when the operator explicitly marks them public; otherwise the
snapshot carries non-resolvable public references.

Candidate public website routes:

```text
/briefs/:owner/:repo
/briefs/:owner/:repo/versions/:snapshot_id
/briefs/:owner/:repo/download.html
/briefs/:owner/:repo/badge.svg
/analyze?repo=:owner/:repo
```

The latest brief route should show the assessed commit, publication time,
evidence freshness, coverage, missing feeds, and a link to immutable versions.
HTML downloads and print-to-PDF should render the same sanitized snapshot rather
than a separate report truth. A badge should link to the brief and degrade to
`stale` or `incomplete evidence` when appropriate; it should not preserve an old
positive status indefinitely.

`/analyze?repo=...` may initially prefill an intake form or explain how to run
PatchHive locally. It must not cause the public website or Registry to call a
private installation. If public visitors can eventually request a fresh scan,
execution belongs to a separate PatchHive-owned hosted runner or hosted HiveCore
deployment with:

- public-repository-only targeting and repository opt-out enforcement;
- strict anonymous and account-level rate limits, queues, and cost budgets;
- pinned-commit inputs and bounded, visible coverage;
- no GitHub write credentials or mutating product actions in the public lane;
- untrusted-repository and prompt-injection handling;
- an explicit rule for whether a completed result is private to the requester,
  operator-reviewed, or eligible for public publication.

The Registry must remain a snapshot store and public read service. It must not
become the job scheduler, AI executor, or remote-control path for local suites.

## Website Surfaces

**Status: partial.** The site shows PatchHive's own contribution history, with a link to every
pull request. The rest of this section is proposed.

Possible further sections:

- Collective verified impact across opted-in installations
- A community installation directory with no ordering by output or quality
- Individual installation profiles showing factual history without comparison
- Last-reported suite card: "12 products reported ready · 4 minutes ago"
- Product fleet map with current versions
- Latest smoke evidence
- Public demo launch links
- Release readiness status
- Operator-published Maintenance Briefs for public repositories, pinned to the
  assessed commit and carrying only explicitly sanitized specialist evidence
- Anonymous install/version adoption charts
- GHCR image freshness

The website must visually separate PatchHive-operated activity, community
activity, GitHub-verified evidence, and instance-reported evidence. Community
copy describes shared helpful impact and must not introduce rankings,
comparisons, streaks, scores, or volume rewards.

Maintenance Brief publication must be snapshot-based. HiveCore should assemble
the authenticated cross-product brief, show the operator the exact sanitized
payload, and publish an immutable or versioned snapshot only after explicit
approval. The public website may offer a shareable repository or brief URL, but
that URL must read saved Registry data rather than directly reaching a local
PatchHive product or triggering a new scan.

Every public brief should show:

- repository, assessed commit, scan time, and snapshot freshness;
- which specialists contributed and links or public references permitted by the
  operator;
- coverage bounds, unavailable feeds, and warnings;
- prioritized evidence and any later public PatchHive PR outcome;
- a clear distinction between observed maintenance pressure and certification.

A curated public-repository showcase is acceptable when PatchHive owns the scan
and publication decision. Arbitrary unauthenticated scans, private evidence, and
unbounded public AI execution do not belong in the Registry.

For marketing, the most important effect is emotional: PatchHive should look
like a live system with a pulse, not a static set of screenshots.

## Security Model

**Status: partial.** The registry keeps one token for each installation and refuses an update
without it. What HiveCore must do is proposed, together with its publisher.

Minimum expectations:

- Registry publishing is disabled by default.
- Registry tokens are scoped per install.
- Heartbeats are signed or authenticated.
- HiveCore owns the allowlist of fields that can leave the machine.
- Operators can preview the exact JSON before enabling publishing.
- Maintenance Brief publication requires an explicit per-brief preview and
  approval even when the installation is already in public-demo mode.
- Public mode requires an explicit confirmation.
- The website never receives registry data directly from browsers on local
  networks.

If customer installs ever use the registry, add:

- data retention controls
- delete install endpoint
- audit log for registry updates
- organization ownership
- clear privacy terms

## Relationship To MaintainerBot

**Status: proposed.**

MaintainerBot can use the registry later as proof of service health.

Example public or private evidence:

- maintained crate count
- maintenance SLA status
- latest crate smoke/check result
- number of proposed PRs
- number of blocked/gated actions

The registry should still avoid exposing repo details unless the maintainer has
explicitly opted into public reporting.

## What Comes Next

**Status: proposed.** In this order:

1. **Local snapshot.** HiveCore makes the sanitized snapshot at `GET /registry/snapshot` from
   its products, their status and capabilities, and the latest smoke results. The operator can
   see exactly what it holds.
2. **Taking things back.** Changing visibility, replacing a token, unpublishing at once, and
   deleting an installation. All of it has to exist before anyone else is invited.
3. **Publisher.** HiveCore gets settings for the mode, the registry's address and its token, a
   preview, a "send now" button and an interval. It sends from its backend, never from the
   browser.
4. **Contributions of other installations.** Receipts, attribution to a source, and checking
   against GitHub.
5. **Public pages for all of that.** Profiles, versions, smoke results, and Maintenance Briefs
   that an operator published. Samples stay labeled as a demo until real evidence exists. An
   earlier static page with sample data is in `patchhive-sites/apps/registry/`, outside this
   repository.

## Decision

The registry is one opt-in, public evidence network and the authority for repository owners'
opt-outs. Products don't phone home separately: what an installation shares goes through
HiveCore. Its community purpose is collective helpful contribution, and it will not ship
competitive mechanics.
