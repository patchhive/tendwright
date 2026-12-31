// Start the suite image the way an owner does: a data volume, and a key from the setup code.
import { spawnSync } from "node:child_process";
import { docker } from "./container.mjs";

const wait = milliseconds => new Promise(done => setTimeout(done, milliseconds));

/** A container's own output. The program logs to both streams. */
export function logs(name) {
  const { stdout, stderr } = spawnSync("docker", ["logs", name], { encoding: "utf8", maxBuffer: 1 << 28 });
  return stdout + stderr;
}

export const runArgs = ({ image, name, options = [] }) => [
  "run", "--detach", "--name", name, "--publish", "127.0.0.1::8100",
  "--cap-drop", "ALL", "--read-only", "--tmpfs", "/tmp", "--security-opt", "no-new-privileges",
  ...options, image,
];

/** Wait for Docker's own verdict, which is what an owner's `docker ps` shows. */
export async function ready(name) {
  for (let tries = 0; tries < 120; tries += 1) {
    const [state, health] = docker("inspect", "--format", "{{.State.Status}} {{.State.Health.Status}}", name).split(" ");
    if (health === "healthy" && state === "running") return;
    if (state === "exited") break;
    await wait(500);
  }
  throw new Error(`never became healthy\n${logs(name).split("\n").slice(-15).join("\n")}`);
}

/** Returns `ask(path, { key, body, method })` -> { status, body }. Call `ask.moved()` after a restart. */
export function client(name) {
  let base;
  const ask = async (path, { key, body, method = body ? "POST" : "GET", timeout = 60_000 } = {}) => {
    base ??= `http://${docker("port", name, "8100/tcp").split("\n")[0]}`;
    const response = await fetch(base + path, {
      method,
      headers: { "content-type": "application/json", ...(key && { "x-api-key": key }) },
      body: body && JSON.stringify(body),
      signal: AbortSignal.timeout(timeout),
    });
    const text = await response.text();
    try {
      return { status: response.status, body: JSON.parse(text) };
    } catch {
      return { status: response.status, body: text };
    }
  };
  // Docker publishes a restarted container on another port.
  ask.moved = () => { base = undefined; };
  return ask;
}

/**
 * Creates Tendwright's first key, for the "suite", or a product's own. After the suite has
 * its key, a product makes no more of its own.
 */
export async function createKey(name, product) {
  const code = logs(name).match(/setup code ([0-9a-f]{20})/)?.[1];
  if (!code) throw new Error("no setup code in the log");
  const base = `http://${docker("port", name, "8100/tcp").split("\n")[0]}`;
  const path = product === "suite" ? "/api/auth/generate-key" : `/api/products/${product}/auth/generate-key`;
  const response = await fetch(base + path, { method: "POST", headers: { "x-patchhive-setup-code": code } });
  const { api_key: key } = await response.json();
  if (!key) throw new Error(`the setup code did not create a key for ${product}`);
  return key;
}

export function check(good, what, answer) {
  if (!good) throw new Error(`${what}: ${answer?.status} ${JSON.stringify(answer?.body ?? answer).slice(0, 4000)}`);
}
