// Run one product alone in a built image, with the limits a careful owner would set.
import { execFile, execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { promisify } from "node:util";

const KEY = "release-test-key";
const KEY_HASH = { "repo-reaper": "REAPER_API_KEY_HASH", "signal-hive": "SIGNAL_API_KEY_HASH", "trust-gate": "TRUST_API_KEY_HASH" };

export const docker = (...args) =>
  execFileSync("docker", args, { encoding: "utf8", stdio: ["ignore", "pipe", "inherit"] }).trim();

/** Starts the image's own, unchanged program. Returns `ask(path, body)` -> { status, body }. */
export async function startProduct({ image, product, name, options = [] }) {
  const run = async (...args) => (await promisify(execFile)("docker", args)).stdout.trim();
  const hash = KEY_HASH[product] ?? `${product.replaceAll("-", "_").toUpperCase()}_API_KEY_HASH`;
  await run("run", "--detach", "--name", name, "--publish", "127.0.0.1::8100",
    "--cap-drop", "ALL", "--read-only", "--tmpfs", "/tmp", "--security-opt", "no-new-privileges",
    "--env", `PATCHHIVE_PRODUCTS=${product}`,
    "--env", `${hash}=${createHash("sha256").update(KEY).digest("hex")}`,
    ...options, image);
  const base = `http://${await run("port", name, "8100/tcp")}/api/products/${product}`;
  for (let tries = 0; ; tries += 1) {
    if ((await fetch(`${base}/health`).catch(() => null))?.ok) break;
    if (tries === 60) throw new Error("never became healthy");
    await new Promise(done => setTimeout(done, 500));
  }
  return async (path, body, key = KEY) => {
    const response = await fetch(base + path, {
      method: body ? "POST" : "GET",
      headers: { "content-type": "application/json", "x-api-key": key },
      body: body && JSON.stringify(body),
      signal: AbortSignal.timeout(60_000),
    });
    const text = await response.text();
    try {
      return { status: response.status, body: JSON.parse(text) };
    } catch {
      return { status: response.status, body: text };
    }
  };
}

/** Wait until the fake GitHub in this container answers. A product reads the opt-out list once
 *  at its start, and then only much later again. */
export function fakeIsUp(name) {
  const wait = `const ask = left => fetch("http://127.0.0.1/").catch(error => {
    if (!left) throw error;
    return new Promise(done => setTimeout(done, 100)).then(() => ask(left - 1));
  });
  ask(300);`;
  docker("exec", name, "node", "-e", wait);
}
