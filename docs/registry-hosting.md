# Hosting the registry

One small server runs the public registry, at two addresses:

| Address | What it serves |
| --- | --- |
| `tendwright.patchhive.dev` | the site, with RepoReaper's results and the page where owners opt out, and the API |
| `registry.patchhive.dev` | the API only. This address is built into every install |

RepoReaper writes nothing to GitHub without a list from the last 24 hours. So when the registry
is down for a day, every RepoReaper stops.

HiveCore does not belong on either address. Keep an install's own pages on a private one.

## First start

You need a server with Docker, and ports 80 and 443 open to everyone.

1. Point both names at the server with DNS `A` records, and `AAAA` records if it has IPv6.
2. Create a GitHub OAuth app in the `patchhive` account, under Settings, Developer settings,
   OAuth Apps:
   - Homepage URL: `https://tendwright.patchhive.dev`
   - Authorization callback URL: `https://tendwright.patchhive.dev/opt-out/callback`
3. On the server, clone this repository and write the app's id and secret to
   `services/patchhive-registry/.env`, readable only by you:

   ```bash
   REGISTRY_GITHUB_CLIENT_ID=...
   REGISTRY_GITHUB_CLIENT_SECRET=...
   ```

4. Build and start it:

   ```bash
   cd services/patchhive-registry
   docker compose up --detach --build --wait
   ```

Caddy gets the certificates by itself and renews them. Docker starts both containers again after
a crash or a reboot.

To try it at other addresses, set `REGISTRY_SITE` and `REGISTRY_LIST` in the same file.

The site counts the pull requests of the `patchhive` account, and counts repositories of `patchhive`
and `coe0718` as our own. `REGISTRY_ACCOUNT` and `REGISTRY_OWN_OWNERS` change that.

Without the OAuth app everything works except the page's form, which says that signing in isn't
set up yet.

## Check it

- `https://registry.patchhive.dev/v1/public/repository-opt-outs` returns the list.
- `https://tendwright.patchhive.dev/statistics` has numbers, and says when GitHub was last read.
- Opt out a repository that an organization owns, signed in as an administrator who is not its
  owner. The sign-in asks for no permissions, and this is the one case the automatic test can only
  imitate. Then withdraw it.
- Start RepoReaper with an empty data folder. Its startup checks say that the list was read.

## Watch it

Have an uptime service ask for `https://registry.patchhive.dev/health` every few minutes, and tell
you when it fails twice in a row. It answers 503 when the database can't be read.

## Copies and restoring

The registry copies its database every day to `backups/` in its data volume, checks the copy, and
keeps the last 14. Those are on the same disk, so also bring them somewhere else, for example with
a daily job:

```bash
docker compose cp registry:/var/lib/patchhive-registry/backups ./registry-backups
```

To go back to a copy:

```bash
docker compose stop registry
docker compose run --rm registry restore 2026-12-31   # without a day, the newest copy
docker compose up --detach --wait
```

The database it replaces stays in the volume, with `.replaced-` in its name. Opt-outs made after
the copy are only in there.

## Update it

```bash
git pull
docker compose up --detach --build --wait
```

## What the tests cover

`scripts/release-test/registry.mjs` starts these same files with a stand-in for GitHub. It opts
repositories out and back in, checks the numbers on the site, tries what must be refused, restarts the registry, and restores a
copy.
