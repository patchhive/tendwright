# FailGuard

FailGuard is Tendwright's reviewed failure-learning loop. It is owned by
RepoMemory rather than deployed as a standalone product.

Its job is to turn evidence-backed bad outcomes into durable, reusable, and
observable safeguards:

1. PatchHive products submit bad outcomes automatically when RepoMemory is
   configured.
2. FailGuard correlates repeated open outcomes instead of creating an endless
   duplicate queue.
3. FailGuard optionally attaches a typed, bounded AI interpretation after the
   deterministic candidate is durably stored.
4. A human reviews and edits the proposed outcome, lesson, prevention, paths,
   and evidence.
5. Promotion writes the durable explanation into RepoMemory as a pinned or
   policy-weighted `failure_pattern` memory.
6. Promotion also compiles product-specific guardrail suggestions.
7. Later product context requests return matching guardrails and record a match
   in the FailGuard ledger.
8. HiveCore can eventually summarize recurrence and guardrail effectiveness
   from that shared ledger.

FailGuard deliberately does not auto-promote producer submissions. Collection
and correlation are automatic; turning a proposed lesson into durable policy
requires an operator decision.

The current semantic worker calls the OpenAI-compatible `PATCHHIVE_AI_URL`
gateway synchronously after saving the raw candidate. Its result is a tagged
`observed`, `failed`, `not_observed`, or `unknown` interpretation stored beside,
not over, the deterministic candidate. Correlated evidence resets the
interpretation to pending and produces a fresh bounded pass. AI outage,
misconfiguration, timeout, malformed output, or hourly admission exhaustion
does not discard failure evidence and cannot activate a guardrail.

## AI-first decision model

FailGuard should use AI for nearly all semantic interpretation while keeping
the evidence ledger and safety authority deterministic:

```text
deterministic evidence -> AI interpretation -> deterministic enforcement
```

AI is the preferred mechanism for work that depends on meaning rather than an
exact predicate:

- classify why a pull request, review, run, release, or incident ended badly;
- explain maintainer feedback and distinguish PatchHive mistakes from unrelated
  outcomes;
- extract repository conventions, corrective lessons, and proposed prevention;
- correlate semantically similar failures across producers and repositories;
- recommend the narrowest repository, owner, path, product, or suite scope; and
- determine whether a promoted lesson appears relevant to new work.

Built today: the classification, the explanation, and the proposed lesson, prevention and
scope (the repository or the affected paths). Correlation across repositories, wider scopes
and relevance by AI are goals.

AI output is a proposal with provenance, confidence, and an explicit
interpretation state. Model timeout, malformed output, unavailable providers,
or insufficient evidence remain `failed`, `not_observed`, or `unknown` as
appropriate. They must never decode as a confirmed PatchHive failure, a safe
outcome, or permission to activate a guardrail.

FailGuard's semantic workers may use a ChatGPT subscription through the shared
`@patchhive/ai-local` Codex adapter. FailGuard does not own an OAuth flow or
provider credential store; standalone and suite deployments both use
`PATCHHIVE_AI_URL`. Provider availability and auth are explicit runtime
evidence, and unavailable AI pauses or fails interpretation rather than
promoting a candidate or permitting enforcement. See
[ChatGPT Subscription AI](../chatgpt-subscription-ai.md).

The deterministic layer remains authoritative for:

- immutable source evidence, normalized identity, timestamps, and provenance;
- typed outcome, interpretation, candidate, promotion, and guardrail lifecycle;
- scope boundaries, deduplication, expiry, revision, and retirement;
- exact machine-checkable predicates and product-specific enforcement;
- promotion authority, audit history, rollback, and pause controls; and
- fail-closed behavior when required evidence or interpretation is unavailable.

### Outcome classification

A closed-unmerged pull request is evidence that needs interpretation, not proof
that PatchHive produced bad work. FailGuard must retain a typed outcome taxonomy
that can distinguish at least:

- confirmed PatchHive defect;
- maintainer preference or repository convention;
- duplicate or superseded work;
- stale or abandoned work;
- external failure unrelated to the patch;
- reverted change;
- policy or safety rejection; and
- unknown or insufficient evidence.

Every interpretation proposes a lesson and a prevention, also when the classification
is unknown. An unknown classification is shown as unknown, and the original outcome
evidence remains attached.

### Untrusted-input boundary

Repository files, issue bodies, pull-request descriptions, review comments,
logs, and maintainer discussion are untrusted model input. FailGuard must use
bounded context, constrained structured output, and validated schemas. Input
text may supply evidence but may not issue tool commands, alter system policy,
select credentials, widen scope, promote a candidate, or bypass approval.

### Guardrail maturity

The target lifecycle separates learning from enforcement:

```text
raw outcome evidence
    -> AI interpretation
    -> reviewable candidate
    -> historical replay/evaluation
    -> advisory or shadow observation
    -> operator-promoted guardrail
    -> active product enforcement
    -> revalidation, revision, or retirement
```

Current v1 keeps operator-edited promotion as the only route from candidate to
durable policy. This design does not authorize autonomous AI promotion. A future
evidence-earned promotion mode would require a separate explicit architecture
decision, configured authority, repeatable evaluation thresholds, shadow-mode
evidence, complete auditability, immediate rollback, and deterministic limits;
until then, AI-generated lessons remain reviewable suggestions.

Free-form promoted lessons may guide agents and raise advisory findings. A hard
block requires either an exact machine-checkable predicate or a product-owned
deterministic policy decision. A model conclusion alone must not become the
final blocking authority.

## Ownership and data flow

```text
TrustGate / RepoReaper / HiveCore
                  |
                  | POST /failguard/candidates
                  v
       correlated open candidate
                  |
          typed AI proposal
                  |
          human edit + promote
                  |
       +----------+-----------+
       |                      |
       v                      v
RepoMemory failure_pattern   compiled guardrail
                              |
             +----------------+----------------+
             |                |                |
             v                v                v
         TrustGate       RepoReaper       MergeKeeper / ReleaseSentry
         policy input    preflight input   warning / gate evidence
             \                |                /
              +---------------+---------------+
                              |
                       recorded matches
```

## What TrustGate submits

TrustGate submits a candidate for a `warn` or `block` review. A guardrail match or
a RepoMemory that did not answer is not a new failure, so it is left out, and a review
with no other finding submits nothing. When
no single file is marked, as with missing tests, the candidate names the changed files.
RepoReaper does the same when it uses its built-in review instead of TrustGate.

## What HiveCore submits

HiveCore submits a candidate when a PatchHive pull request is closed without a merge. It
names no files, so its promotion has to add paths or set `"whole_repo": true`.

## Candidate correlation

Candidates are correlated while they are open or dismissed. The correlation key is
repository-scoped and derives from the normalized producer type, outcome title,
and first affected path bucket. When a matching outcome arrives again,
FailGuard:

- increments `occurrence_count`, once for each `incident_ref`;
- updates `last_seen_at`;
- keeps the higher confidence;
- merges affected paths and evidence within bounded limits; and
- preserves the same review item.

`incident_ref` says what counts as one failure, and defaults to `source_ref`. TrustGate
uses the pull request, or the diff itself when it was pasted. RepoReaper uses the issue
and the run. A report that carries neither always counts.

A dismissed candidate stays dismissed. The same outcome is counted on it and does not
open a new one, until an operator reopens it. Because correlation uses the title and the
first path bucket, a dismissal also covers similar outcomes in that part of the
repository.

A later matching bad outcome after promotion, from another incident, creates a new reviewable candidate linked
through `recurrence_of`, increments the guardrail's `recurrence_count`, and
updates `last_recurred_at`. The operator can then decide whether the existing
guardrail worked, was bypassed, or needs revision.

## Promotion contract

The promotion request may edit every meaningful lesson field:

```json
{
  "title": "Validate webhook signatures before parsing payloads",
  "outcome": "An unsigned payload reached product logic.",
  "lesson": "Webhook authentication must fail closed.",
  "prevention": "Verify the HMAC signature before reading or dispatching the body.",
  "affected_paths": ["backend/src/webhook.rs"],
  "evidence": ["run-123", "https://github.com/example/repo/pull/42"],
  "disposition": "policy",
  "pinned": true
}
```

Promotion creates both:

- a durable RepoMemory `failure_pattern`; and
- an active compiled guardrail keyed by that memory reference.

Each promoted candidate gets a reference of its own, so two candidates with the same
title keep separate guardrails. A promotion that names no paths is refused unless it
sets `"whole_repo": true`, because such a guardrail applies to every change.

A promotion can also name the test that guards the lesson. See
[A lesson that names its test](#a-lesson-that-names-its-test).

Direct `POST /failguard/lessons` capture is reserved for a lesson that has
already been reviewed elsewhere. It performs the same memory and guardrail
compilation but bypasses the candidate record. Capturing the same title again for the
same repository revises the saved lesson.

## A lesson that names its test

A lesson that only names files applies to every change of those files, also to a change
that follows it. A `guard` narrows it to the regression test that came with the fix:

```json
"guard": {
  "path": "backend/tests/webhook.rs",
  "text": "#[tokio::test]\nasync fn unsigned_payloads_are_refused() { ... }",
  "check": "rust-check"
}
```

TrustGate then looks for that text in the files as the change leaves them. Spacing does
not matter, and it works for every language.

| What the change does | `guard_state` | TrustGate |
| --- | --- | --- |
| Leaves the test alone, or moves it to another changed file | `kept` | Lets it through |
| Edits the test, or adds an attribute such as `#[ignore]` above it | `changed` | Warns |
| Started before the test was there | `changed` | Warns |
| Removes or renames the test | `removed` | Warns or blocks, as the lesson says |
| Touches the test's file, and the file cannot be read | `unread` | Warns or blocks, as the lesson says |

- The guard's file counts as one of the lesson's paths, so removing the test there is
  always a match.
- On a pull request TrustGate reads the files from GitHub. A pasted diff and RepoReaper's
  own review have only the diff, so more of them are `unread`.
- When a lesson is saved, RepoMemory looks the test up on the default branch and refuses
  a text that is not there. If GitHub does not answer, the lesson is saved and the message
  says that the test was not looked up.
- RepoReaper is told the name of the test and that it has to stay.
- `POST /failguard/guardrails/:id/guard` with `{"guard": {...}}` adds or changes the test
  of a saved lesson, and `{"guard": null}` takes it away. It refuses service tokens.
- Text is all that is compared. A test that is switched off from elsewhere, for example
  by a skipped group around it, still counts as kept.
- ReleaseSentry does not look at the guard. It warns as before.

MergeKeeper also reads the GitHub check named in `check` and records the result:

| Test | Check on the same commit | MergeKeeper | Outcome |
| --- | --- | --- | --- |
| In the branch as saved | Passed | Does not hold for this lesson | `compliant`, or `corrected` after an earlier `intervention` |
| In the branch as saved | Failed | Holds | `intervention` |
| In the branch as saved | Running, skipped, cancelled or missing | Holds | stays as it was |
| Removed | Any | Holds | `intervention` |
| Not in the branch as saved, or not readable | Any | Holds | stays as it was |

- MergeKeeper looks for the test in the branch even when the change leaves its file alone.
  A branch from before the test does not have it, so a passing check there proves nothing.
- `check` is the exact name that GitHub shows. When several checks share it, all of them
  have to pass. A lesson without a check name gets a result only when a change removes
  its test.
- The check can fail because of another test. A person can overrule the result, and the
  test does not change it back.

## Retiring a guardrail

A guardrail is `active` exactly while its memory is not suppressed. Retiring the
guardrail suppresses the memory, suppressing the memory retires the guardrail, and
restoring either brings both back. A retired guardrail matches nothing, and restarts
leave it retired.

At start, RepoMemory creates a guardrail only for a promoted candidate that has none.
Older versions let one lesson replace another. The replaced lesson comes back from its
candidate, without the edits made at promotion, because those were lost. It comes back
retired when its candidate names no paths.

## Compiled consumer suggestions

One promoted lesson compiles into four typed suggestions:

| Consumer | Suggestion kind | Current behavior |
| --- | --- | --- |
| TrustGate | `policy-rule-proposal` | A matching policy lesson becomes a structured warn/block finding in diff review. |
| RepoReaper | `preflight-constraint` | The constraint is injected into the patch context as a human-promoted instruction that must not be bypassed. |
| MergeKeeper | `merge-warning` | A match adds a hold-level merge warning with the prevention evidence, until the lesson's test is there and passes. |
| ReleaseSentry | `release-gate-evidence` | A match adds a warned release check, affecting the ship decision. |

These suggestions are deliberately consumer-specific. RepoMemory owns the
durable explanation and match ledger; each product owns how its domain applies
the suggestion.

RepoReaper's current enforcement is contextual: the preflight constraint is
placed in the agent input. A future deterministic validator may hard-reject a
patch when a guardrail has a machine-checkable predicate. The UI and docs must
not claim that free-form prevention text is already a deterministic code rule.

## Matching and recurrence

Products already request RepoMemory context with their repository, consumer
name, changed paths, task summary, and diff summary. RepoMemory matches active
guardrails during that same request:

- path-scoped guardrails match only changes that touch their paths or path buckets;
- textual overlap can match a path-scoped guardrail only when the request names no
  changed paths;
- guardrails without affected paths apply repository-wide; and
- ReleaseSentry treats active repository guardrails as release-wide evidence.

The `failure_pattern` memory behind a guardrail follows the same scope. When the
guardrail does not apply to a change, the memory is left out of the context for
every consumer that has a compiled suggestion. Other consumers still receive it.

Each returned match receives a unique match ID and records:

- guardrail and memory references;
- repository and consumer;
- product context reference;
- matched paths and terms; and
- match time.

The guardrail maintains `match_count` and `last_matched_at` as usage signals. They rise
with every check. `outcomes` counts changes, by state.
`recurrence_count` and `last_recurred_at` are updated only when a matching bad
outcome is submitted after promotion. HiveCore can surface both without
misrepresenting a guardrail match as a repeated failure.

## API

All routes are mounted inside RepoMemory. The `GET` routes need the API key. The `POST`
routes also accept a service token, unless the table says otherwise.

| Method | Route | Purpose |
| --- | --- | --- |
| `POST` | `/failguard/candidates` | Submit or correlate an evidence-backed candidate. |
| `GET` | `/failguard/candidates` | List candidates; supports `repo` and `status`. |
| `POST` | `/failguard/candidates/:id/promote` | Edit, promote, and compile an open candidate. Refuses service tokens. |
| `POST` | `/failguard/candidates/:id/dismiss` | Dismiss an open candidate with a resolution note. Refuses service tokens. |
| `POST` | `/failguard/candidates/:id/reopen` | Put a dismissed candidate back in the review queue. Refuses service tokens. |
| `POST` | `/failguard/candidates/:id/interpret` | Retry bounded AI interpretation for an open candidate. |
| `GET` | `/failguard/outcomes` | List outcome records and their counts; supports `repo`, `guardrail_id`, and bounded `limit`. |
| `POST` | `/failguard/outcomes/:id` | Record a person's decision: `state` and an optional `note`. Refuses service tokens. |
| `POST` | `/failguard/changes/result` | Record that a pull request was `merged`, `closed_unmerged` or `reopened`. |
| `POST` | `/failguard/changes/checks` | Report what a commit did to the lessons' tests: `repo`, `change`, and `results` with `guardrail_id`, `guard` and `check`. |
| `POST` | `/failguard/simulate` | Show which reviewed changes a lesson would have applied to. Saves nothing. |
| `POST` | `/failguard/lessons` | Capture an already-reviewed lesson and compile it. Refuses service tokens. |
| `GET` | `/failguard/guardrails` | List compiled guardrails; supports `repo` and `status`. |
| `POST` | `/failguard/guardrails/:id/retire` | Retire a guardrail and suppress its memory. Refuses service tokens. |
| `POST` | `/failguard/guardrails/:id/guard` | Set or remove the test that guards a lesson. Refuses service tokens. |
| `POST` | `/failguard/guardrails/:id/restore` | Make a retired guardrail and its memory active again. Refuses service tokens. |
| `GET` | `/failguard/matches` | List match records; supports `repo`, `consumer`, and bounded `limit`. |
| `POST` | `/context` | Retrieve RepoMemory context, evaluate guardrails, and record matches. |

Inside Tendwright, HiveCore can also promote, dismiss, reopen, retire, restore and capture a
lesson, each time after an operator approves it there. A HiveCore that runs on its own sends
you to RepoMemory's page instead.

There is no candidate-detail GET route. Clients retain the selected object from
the candidate list or refresh the list after a mutation.

## Producer configuration

TrustGate, RepoReaper, HiveCore, MergeKeeper and ReleaseSentry use the shared RepoMemory
client from `patchhive-product-core`. Tendwright connects them by itself. A product that runs
alone needs:

```text
PATCHHIVE_REPO_MEMORY_URL=http://127.0.0.1:8100/api/products/repo-memory
PATCHHIVE_REPO_MEMORY_SERVICE_TOKEN=<scoped RepoMemory service token>
# PATCHHIVE_REPO_MEMORY_API_KEY=<compatibility operator API key>
```

Without that configuration, producer runs continue safely but do not submit
FailGuard candidates or consume compiled guardrails. Startup diagnostics must
make that degraded integration visible.

## Interpretation configuration

| Variable | Purpose | Default |
| --- | --- | --- |
| `PATCHHIVE_AI_URL` | OpenAI-compatible gateway; use `@patchhive/ai-local` for ChatGPT subscription execution. | unset |
| `PATCHHIVE_AI_GATEWAY_API_KEY` | Scoped bearer credential for a loopback PatchHive AI gateway. | unset |
| `PATCHHIVE_AI_API_KEY` | Credential for a deliberately configured non-loopback gateway. | unset |
| `REPO_MEMORY_FAILGUARD_AI_ENABLED` | Enables semantic interpretation without affecting deterministic capture. | `true` |
| `REPO_MEMORY_FAILGUARD_AI_MODEL` | Requested interpretation model. | `gpt-5.4-mini` |
| `REPO_MEMORY_FAILGUARD_AI_TIMEOUT_SECS` | Completion deadline, clamped to 5–30 seconds. | `30` |
| `REPO_MEMORY_FAILGUARD_AI_MAX_CALLS_PER_HOUR` | Durable suite-wide RepoMemory admission limit, clamped to 1–200. | `20` |

## Safety boundaries

- Automatic producers may suggest; they may not promote. RepoMemory refuses it from their
  service tokens.
- Only open candidates may be promoted or dismissed.
- Dismissal never creates product context or enforcement.
- Evidence and path collections are normalized, deduplicated, and bounded.
- Model input treats every evidence field as untrusted data; typed output may
  reference only supplied evidence indices and cannot widen path scope.
- AI calls are durably admitted and audited, and raw model output is not stored.
- A promoted lesson remains visible as human-reviewed policy.
- Match counts are observability, not proof of recurrence.
- Product behavior must describe whether enforcement is deterministic,
  advisory, or agent-contextual.

## Simulation before promotion

An operator can try a lesson on earlier changes before promoting it. RepoMemory asks
TrustGate for the changes it reviewed in that repository (`POST /reviews/changes`),
compiles the lesson with the same code as a promotion, and applies the same file
matching. It records no match and changes no count.

- Reviews of one pull request, or of the same pasted diff, count as one change. The
  latest review decides its files and its verdict.
- Only the newest 500 reviews are read. The result says when older ones were left out.
- The result names each change the lesson applies to, what TrustGate said about it and
  what it would say now, and whether the lesson catches the failure it came from.
- `trust_gate_not_connected`, `nothing_to_replay` and `failed` are separate results.
  None of them means that the lesson has no effect.
- Without a guard, the comparison covers files only. It cannot tell whether a change
  already followed the lesson.
- With a guard, it looks for the test in the saved diffs. Changes that kept it are counted
  apart, and a change whose diff does not show the whole test is reported as unclear.
- "What TrustGate said" includes the guardrails and rules that were active at the time.

In Tendwright the two products find each other. A standalone RepoMemory needs
`PATCHHIVE_TRUST_GATE_URL` and `PATCHHIVE_TRUST_GATE_SERVICE_TOKEN`.

## Outcomes

A match only says that a lesson may apply. Each lesson keeps one outcome record per
change, however often the change is checked. A change is a pull request, or the text of a
pasted diff. The record holds one state:

| State | Meaning | Decided by |
| --- | --- | --- |
| `matched` | The lesson may apply. Nothing else is known yet | FailGuard |
| `compliant` | The change already follows the lesson | The lesson's test, or a person |
| `intervention` | The change needs correction | The lesson's test, or a person |
| `corrected` | A later commit no longer touches the lesson's files, or the fix was checked | The next check, the lesson's test, or a person |
| `abandoned` | The change was dropped after an intervention | The pull request's result, or a person |
| `overridden` | The change was let through anyway | A person |
| `false_positive` | The lesson did not belong here | A person |
| `missed` | The failure came back in a change the lesson did not match | A TrustGate report |

- A record stays `matched` until there is evidence. It never counts as a success, and a
  merge alone changes nothing.
- No service can choose a state: the decision route refuses service tokens. MergeKeeper
  reports what happened to the lesson's test, and FailGuard decides from that. AI never
  sets one.
- The next check corrects an `intervention` only when it sees another commit. The file
  coming back opens the intervention again.
- New commits that still match take back `compliant`, and a `corrected` that a person
  chose, because nobody has looked at them.
- `missed` is counted apart from the matches. It covers only repeats that TrustGate
  reports with the same title in the same part of the repository, so the real number can
  be higher.
- Records start with the version that added them. Older matches did not name their
  change, so they are not converted.

Where records come from:

- TrustGate reviews name their change. A dry run does not.
- MergeKeeper names the pull request and its commit, and reports what happened to the
  lessons' tests. It checks again when GitHub says that a check finished, if its webhook is
  set up.
- When a check fails and then passes on the same commit, the outcome is `compliant`. A flaky
  check is not a fix.
- A new commit takes back a result that came from a test, until the test has run on it.
- RepoReaper asks for advice before a change exists, and ReleaseSentry covers a release,
  so neither creates a record.
- TrustGate's GitHub webhook passes on that a pull request was merged, closed or
  reopened. Without the webhook that stays unknown.
- A patch that was reviewed as a pasted diff and later opened as a pull request counts as
  two changes.

## Remaining work

- Add ReviewBee, reverted-PR, incident, and release-failure producers when their
  evidence contracts are mature.
- Give HiveCore a suite view of candidates, guardrails, matches, recurrences,
  and guardrails that no longer appear useful.
- Add machine-checkable predicates for guardrails that can safely become hard
  RepoReaper preflight validators or exact TrustGate rules.
- Add an explicit guardrail revision route instead of editing historical promoted
  candidates.
