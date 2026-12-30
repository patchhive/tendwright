// The images in docker/bake.hcl, read as text so that this runs without Docker.
import { readFileSync } from "node:fs";

export function images() {
  const source = readFileSync("docker/bake.hcl", "utf8");
  const found = [...source.matchAll(/^target "([^_"][^"]*)" \{(.*?)^\}/gms)].map(([, target, body]) => {
    const words = name => (body.match(new RegExp(`^\\s*${name}\\s*=\\s*"([^"]*)"`, "m"))?.[1] ?? "").split(/[ ,]+/).filter(Boolean);
    return { target, features: words("FEATURES"), pages: [...words("HOME_APP"), ...words("APPS")] };
  });
  if (!found.length || found.some(image => !image.features.length || !image.pages.length)) {
    throw new Error("docker/bake.hcl: every target needs FEATURES and HOME_APP");
  }
  return found;
}
