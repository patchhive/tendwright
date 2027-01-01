# First Run

**Status: built.** How a new Tendwright goes from nothing to its front page. The pages are in
`products/hive-core/frontend/src/home/`.

## Start it

No image is published yet, so build one from a checkout:

```bash
docker buildx bake --file docker/bake.hcl --load tendwright
docker run --detach --name tendwright --publish 127.0.0.1:8100:8100 \
  --volume tendwright:/var/lib/patchhive \
  ghcr.io/patchhive/tendwright:local
```

Open `http://localhost:8100`. It shows four steps until there is a key, and never again after
that. [Image distribution](image-distribution.md) covers updates, mounted folders, and the
images of single products.

## The four steps

1. **Your key.** In a container, the page first asks for the setup code. It is in the log:
   `docker logs tendwright`. When you run from source on the same machine, there is no code.
   Then it makes one key for all of Tendwright and shows it once, so save it before you go on.
2. **GitHub.** Give it a token that the specialists read with. The server asks GitHub about it
   first and saves only a token that GitHub accepts. You can skip this, but most scans need it.
   [GitHub token scopes](github-token-scopes.md) says which permissions it needs.
3. **Specialists.** Choose which ones to use. You can change this later.
4. **Ready.** What the server can confirm at that moment. Each line says Ready, To do or
   Unknown. Something the server can't check is Unknown, never Ready.

## What you may still have to set

- **The GitHub token is fixed** when the server was started with `PATCHHIVE_GITHUB_TOKEN_RO`.
  The page then says so, and the token is changed there.
- **RepoReaper needs more than the others.** It needs `REPO_REAPER_GITHUB_TOKEN_RW`,
  `BOT_GITHUB_USER`, `BOT_GITHUB_EMAIL`, and a key for an AI provider. Give it those when you
  start the server. The last step names the token and the AI key if they are missing, but not
  the other two. RepoReaper itself refuses to start a run without them and says what is missing.
- **A lost key** can't be shown again. To set a new one, see
  [The setup code](image-distribution.md#the-setup-code).

## Where things are kept

The key's hash and the GitHub token are in `patchhive.env` on the data volume. Everything else
is in the database next to it. Keep the volume when you replace the container.

[One sign-in](decisions/0002-one-sign-in.md) explains why one key opens every product.

## What came before

An earlier design had HiveCore start each product as a container of its own, through
`patchhive-launcher`, and write a settings file for each. Tendwright now runs every product in
one process, so it refuses those steps. The
[bootstrap wizard design](archive/hivecore-suite-bootstrap-wizard.md) is kept as history.
