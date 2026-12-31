// Start fake-forge.mjs: a GitHub stand-in with real git repositories, and a fake AI.
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { docker } from "./container.mjs";

export const NODE_IMAGE = readFileSync("docker/tendwright.Dockerfile", "utf8").match(/^ARG NODE_IMAGE=(.+)$/m)[1];
export const TEAM = ["scout", "judge", "reaper", "smith", "gatekeeper"].map(role => (
  { id: role, name: role, role, provider: "openai", model: "test" }));

// Three lines. The fake AI changes the second one.
const SEED = `set -e
for full in $REPOS; do
  git init --quiet --initial-branch main /tmp/$full; cd /tmp/$full
  printf 'one\\ntwo\\nthree\\n' > calc.txt; git add calc.txt; git commit --quiet --message seed
  git clone --quiet --bare . /forge/$full.git
  git clone --quiet --bare --shared /forge/$full.git /forge/bot/\${full#*/}.git
done`;

/**
 * `image` lends its git. With `http`, git needs a password and works over the network, as on
 * GitHub. Otherwise a product must mount the volume `<id>-forge` at /forge.
 */
export async function startForge({ image, id, http = false, ...world }) {
  const host = `${id}.test`;
  const name = `${id}-forge`;
  /** Run git as the products' own user, which owns every repository. */
  const git = (script, env = {}, user = "10001") => docker("run", "--rm", "--user", user, "--entrypoint", "sh",
    ...Object.entries({
      HOME: "/tmp", GIT_AUTHOR_NAME: "test", GIT_AUTHOR_EMAIL: "test@example.com",
      GIT_COMMITTER_NAME: "test", GIT_COMMITTER_EMAIL: "test@example.com", ...env,
    }).flatMap(([key, value]) => ["--env", `${key}=${value}`]),
    "--volume", `${name}:/forge`, image, "-c", script);

  /** What GitHub saw. `change` closes a pull request or changes how the fake behaves. */
  async function github(change) {
    const port = docker("port", name, "80/tcp").split("\n")[0];
    const response = await fetch(`http://${port}/_test`, { method: "POST", body: JSON.stringify(change ?? {}) });
    return response.json();
  }

  function stop() {
    for (const args of [["rm", "--force", "--volumes", name], ["volume", "rm", "--force", name], ["network", "rm", id]]) {
      try { docker(...args); } catch { /* it never started */ }
    }
  }

  try {
    docker("network", "create", id);
    docker("volume", "create", name);
    git("chown 10001 /forge", {}, "0");
    git(SEED, { REPOS: Object.keys(world.repos).join(" ") });
    let runs = [NODE_IMAGE, "node"];
    if (http) {
      // Only the image has git, and only the other one has node.
      docker("run", "--rm", "--user", "10001", "--volume", `${name}:/forge`, "--entrypoint", "cp", NODE_IMAGE, "/usr/local/bin/node", "/forge/node");
      runs = ["--entrypoint", "/forge/node", image];
    }
    docker("run", "--detach", "--name", name, "--network", id, "--network-alias", host, "--publish", "127.0.0.1::80",
      "--env", `WORLD=${JSON.stringify({ ...world, http: http && host })}`, "--volume", `${name}:/forge`,
      "--volume", `${resolve("scripts/release-test/fake-forge.mjs")}:/fake.mjs:ro`, ...runs, "/fake.mjs");
    // Products check their GitHub token once, at startup, and keep the answer (#100).
    for (let tries = 0; !(await github().catch(() => false)); tries += 1) {
      if (tries === 90) throw new Error(`the fake GitHub never started\n${docker("logs", name)}`);
      await new Promise(done => setTimeout(done, 500));
    }
  } catch (error) {
    stop();
    throw error;
  }
  const env = {
    PATCHHIVE_TEST_GITHUB_API_URL: `http://${host}`,
    PATCHHIVE_OPT_OUT_FEED_URL: `http://${host}/opt-outs`,
    OPENAI_BASE_URL: `http://${host}/v1`,
    PATCHHIVE_GITHUB_TOKEN_RO: "release-test",
    REPO_REAPER_GITHUB_TOKEN_RW: "release-test",
    PROVIDER_API_KEY: "release-test",
    BOT_GITHUB_USER: "bot",
    BOT_GITHUB_EMAIL: "bot@example.com",
  };
  return { env, git, github, stop };
}
