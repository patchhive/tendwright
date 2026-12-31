# PatchHive Registry Service

`patchhive-registry` is the hosted-service MVP for the PatchHive Registry plan.
It accepts opt-in, sanitized PatchHive suite snapshots and exposes only public
`public-demo` records.

The target Registry also includes operator-controlled community instance
profiles and GitHub-verified public contribution evidence. Those capabilities
are not implemented by this MVP. The Registry is intentionally
non-competitive: it will not rank installations or contributors, award
volume-based scores, or present instance-reported counts as verified facts. See
[`docs/patchhive-registry.md`](../../docs/patchhive-registry.md) for the
canonical boundary and implementation plan.

This service does not require HiveCore yet. HiveCore can later publish the same
snapshot shape to these endpoints.

## Run

```bash
cd services/patchhive-registry
PATCHHIVE_REGISTRY_BIND_ADDR=127.0.0.1:8130 cargo run
```

The SQLite database defaults to `patchhive-registry.db`. Override it with:

```bash
PATCHHIVE_REGISTRY_DB_PATH=/tmp/patchhive-registry.db cargo run
```

On an address that other machines can reach, installs can register only with the key in
`PATCHHIVE_REGISTRY_REGISTRATION_KEY`. Without one, registration is closed and everything
else works.

The site counts the public pull requests of the GitHub account in `PATCHHIVE_REGISTRY_ACCOUNT`.
It asks GitHub every hour. `PATCHHIVE_REGISTRY_OWN_OWNERS` lists the owners whose repositories
are our own, separated by commas; those are counted apart. `PATCHHIVE_REGISTRY_GITHUB_TOKEN` is
optional and needs no permissions. Without it GitHub allows 60 questions an hour, which is
enough until more than about 50 pull requests change in one hour.

30, 60 and 90 days after a merge it looks whether the lines of the fix are still there. If not, it
names the commit that changed them, and says whether that commit calls itself a revert. Each look
takes four or more of those questions; what doesn't fit is looked at in a later hour.

The pages' font is Inter, under the license in `assets/inter-LICENSE.txt`.

To host it, with a certificate and a daily copy of the database, see
[Hosting the registry](../../docs/registry-hosting.md).

Set `PATCHHIVE_REGISTRY_OPT_OUT_SYNC_KEY` to a machine-random secret before
exposing the keyed opt-out feed. An install that reads it uses the same value as
`PATCHHIVE_OPT_OUT_SYNC_KEY`. The public list needs no key.

## API

- `GET /health` — 503 when the database cannot be read
- `GET /`, `/activity`, `/statistics` and `/milestones` — what RepoReaper's public pull requests came to
- `GET /v1/public/contributions` — the same as data
- `GET /opt-out` — the page where owners opt out by signing in with GitHub
- `POST /v1/installs/register`
- `POST /v1/installs/:install_id/heartbeat`
- `POST /v1/installs/:install_id/smoke`
- `GET /v1/public/installs`
- `GET /v1/public/installs/:public_slug`
- `POST /v1/repository-opt-outs` — assert an opt-out after GitHub administrator verification
- `DELETE /v1/repository-opt-outs/:owner/:repo` — revoke an assertion after the same verification
- `GET /v1/public/repository-opt-outs` — the list every PatchHive product except RepoMemory reads: repository, state and time, with no person and no reason
- `GET /v1/sync/repository-opt-outs` — keyed feed with the full record, for installs older than the public list

The assert and revoke routes require the repository administrator's GitHub
token as `Authorization: Bearer <github_token>`. The sync route requires
`X-PatchHive-Opt-Out-Sync-Key` instead. Active and revoked assertions are both
durable so an interrupted or stale consumer cannot invent the current state.

The registry keeps GitHub's repository id, so an owner can withdraw an opt-out that was made
before a rename. It refuses an opt-out for a private repository, because the list is public.

Registration returns a one-time registry token. Send it on update endpoints as:

```text
Authorization: Bearer <registry_token>
```

or:

```text
X-PatchHive-Registry-Token: <registry_token>
```

Tokens are stored as SHA-256 hashes. Public endpoints only return installs that
were registered with `install_mode: "public-demo"` and have submitted a snapshot.

## Example

```bash
curl -s http://127.0.0.1:8130/v1/installs/register \
  -H 'content-type: application/json' \
  -d '{"install_mode":"public-demo","display_name":"PatchHive public demo","public_slug":"patchhive-public-demo"}'
```
