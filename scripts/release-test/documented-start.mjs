#!/usr/bin/env node
// Start Tendwright with the commands that the docs give, word for word, and sign in.
//
//   scripts/release-test/documented-start.mjs image    docs/first-run.md, with a built image
//   scripts/release-test/documented-start.mjs source   docs/suite-backend-direction.md
//
// Both also set a key by hand the way docs/CONFIGURATION_STANDARDS.md says, because a wrong
// kind of hash locks the owner out. Nothing here has a token or publishes anything.
// "image" uses the container, volume and port of the docs, so it stops when they are taken.
import { spawn, spawnSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { docker } from "./container.mjs";
import { check, logs } from "./suite.mjs";

const SITE = "http://localhost:8100";
const KEY = "a key set by hand";

/** The one command in a doc that holds all these words, as it is written in a bash block or a sentence. */
function command(file, ...words) {
  const text = readFileSync(file, "utf8");
  const blocks = [...text.matchAll(/^ *```bash\n([\s\S]*?)^ *```/gm)].map(match => match[1]);
  const sentences = text.replace(/^ *```[\s\S]*?^ *```/gm, "");
  const found = [
    ...blocks.flatMap(block => block.replaceAll("\\\n", " ").split("\n")),
    ...[...sentences.matchAll(/`([^`\n]+)`/g)].map(match => match[1]),
  ].filter(line => words.every(word => line.includes(word)));
  if (found.length !== 1) throw new Error(`${file} has ${found.length} commands with "${words.join(" ")}"`);
  return found[0].trim();
}

function bash(text, env = {}) {
  const result = spawnSync("bash", ["-euo", "pipefail", "-c", text], { encoding: "utf8", env: { ...process.env, ...env } });
  if (result.status !== 0) throw new Error(`this fails: ${text}\n${result.stdout}${result.stderr}`);
  return result.stdout.trim();
}

/** What the doc's own command makes of a key. The doc says to keep the 64 characters before the space. */
function documentedHash() {
  const [hash] = bash(command("docs/CONFIGURATION_STANDARDS.md", "sha256sum"), { KEY }).split(" ");
  if (!/^[0-9a-f]{64}$/.test(hash)) throw new Error(`the documented command does not make a hash: ${hash}`);
  return hash;
}

async function ask(path, { headers, ...options } = {}) {
  const response = await fetch(SITE + path, {
    ...options,
    headers: { "content-type": "application/json", ...headers },
    signal: AbortSignal.timeout(30_000),
  });
  const text = await response.text();
  const cookie = response.headers.get("set-cookie")?.split(";")[0];
  try {
    return { status: response.status, cookie, body: JSON.parse(text) };
  } catch {
    return { status: response.status, cookie, body: text };
  }
}

async function answers(stopped, minutes) {
  for (const end = Date.now() + minutes * 60_000; Date.now() < end;) {
    if (stopped()) break;
    if ((await ask("/api/health").catch(() => null))?.status === 200) return;
    await new Promise(done => setTimeout(done, 500));
  }
  throw new Error(`nothing answers at ${SITE}`);
}

/** Sign in the way the page does, and read something that only a signed-in browser may. */
async function signIn(key, product) {
  const wrong = await ask("/api/auth/login", { method: "POST", body: JSON.stringify({ api_key: "wrong" }) });
  check(wrong.status === 401, "a wrong key is refused", wrong);
  const login = await ask("/api/auth/login", { method: "POST", body: JSON.stringify({ api_key: key }) });
  check(login.status === 200 && login.cookie, "the key signs in", login);
  const runs = `/api/products/${product}/runs`;
  const locked = await ask(runs);
  check(locked.status === 401, "runs need a sign-in", locked);
  const open = await ask(runs, { headers: { cookie: login.cookie, [SESSION_HEADER]: "1" } });
  check(open.status === 200, "the sign-in opens a product", open);
}

const SESSION_HEADER = readFileSync("crates/patchhive-product-core/src/suite_sign_in.rs", "utf8")
  .match(/SESSION_HEADER: &str = "([^"]+)"/)[1];

async function image() {
  const run = command("docs/first-run.md", "docker run");
  const show = command("docs/first-run.md", "docker logs");
  const [name, volume, local] = [/--name (\S+)/, /--volume (\w+):/, /(\S+)$/].map(pattern => run.match(pattern)[1]);
  const build = command("docs/first-run.md", "docker buildx bake");
  // The image is built already. This is the same command, unless the doc went its own way.
  check(build === "docker buildx bake --file docker/bake.hcl --load tendwright", "the documented build", { body: build });
  check(local === "ghcr.io/patchhive/tendwright:local", "the documented image", { body: local });
  for (const kind of ["container", "volume"]) {
    const taken = spawnSync("docker", [kind, "inspect", kind === "volume" ? volume : name], { stdio: "ignore" }).status === 0;
    if (taken) throw new Error(`there is a ${kind} named ${kind === "volume" ? volume : name} already, so this stops before it touches it`);
  }

  const gone = () => docker("inspect", "--format", "{{.State.Status}}", name) === "exited";
  try {
    bash(run);
    await answers(gone, 2);
    const page = await ask("/");
    check(page.status === 200 && /<html/i.test(page.body), "the front page", page);
    const code = spawnSync("bash", ["-c", `${show} 2>&1`], { encoding: "utf8" }).stdout.match(/setup code ([0-9a-f]{20})/)?.[1];
    if (!code) throw new Error(`no setup code in: ${show}`);
    const refused = await ask("/api/auth/generate-key", { method: "POST" });
    check(refused.status === 403, "the first key needs the setup code", refused);
    const made = await ask("/api/auth/generate-key", { method: "POST", headers: { "x-patchhive-setup-code": code } });
    check(made.status === 200 && made.body.api_key, "the setup code makes a key", made);
    await signIn(made.body.api_key, "signal-hive");

    // docs/image-distribution.md, "The setup code": replace the hash in patchhive.env and restart.
    const file = "/var/lib/patchhive/patchhive.env";
    docker("exec", name, "sed", "-i", `s/^PATCHHIVE_SUITE_API_KEY_HASH=.*/PATCHHIVE_SUITE_API_KEY_HASH=${documentedHash()}/`, file);
    docker("restart", name);
    await answers(gone, 2);
    await signIn(KEY, "signal-hive");
  } catch (error) {
    if (spawnSync("docker", ["inspect", name], { stdio: "ignore" }).status === 0) console.error(logs(name).split("\n").slice(-20).join("\n"));
    throw error;
  } finally {
    spawnSync("docker", ["rm", "--force", name], { stdio: "ignore" });
    spawnSync("docker", ["volume", "rm", volume], { stdio: "ignore" });
  }
}

async function source() {
  const taken = await ask("/api/health").catch(() => null);
  if (taken) throw new Error(`something answers at ${SITE} already`);
  for (const products of ["all", "signal-hive"]) {
    const text = command("docs/suite-backend-direction.md", `PATCHHIVE_PRODUCTS=${products} `, "cargo run");
    const folder = mkdtempSync(join(tmpdir(), "documented-start-"));
    // Its own process group, so that the program stops together with cargo.
    const server = spawn("bash", ["-c", `exec env ${text}`], {
      detached: true,
      stdio: ["ignore", "inherit", "inherit"],
      // Only what cargo needs. A token or setting of this machine must not help or get used.
      env: {
        ...Object.fromEntries(Object.entries(process.env).filter(([name]) => /^(PATH|HOME|USER|TERM|CARGO|RUST)/.test(name))),
        PATCHHIVE_OPT_OUT_LIST: "off",
        PATCHHIVE_DB_PATH: join(folder, "patchhive.db"),
        PATCHHIVE_SUITE_API_KEY_HASH: documentedHash(),
      },
    });
    const ended = new Promise(done => server.once("exit", done));
    try {
      await answers(() => server.exitCode !== null, 30);
      await signIn(KEY, "signal-hive");
    } finally {
      if (server.exitCode === null) process.kill(-server.pid, "SIGTERM");
      await ended;
      rmSync(folder, { recursive: true, force: true });
    }
  }
}

const [way] = process.argv.slice(2);
const ways = { image, source };
if (!ways[way]) {
  console.error("usage: scripts/release-test/documented-start.mjs image | source");
  process.exit(2);
}
await ways[way]();
console.log(`The documented start works: ${way}.`);
