#!/usr/bin/env node
// Check what the docs say about this repository, as far as a program can:
//
//   - links between files go somewhere, headings included
//   - docs/README.md lists every doc
//   - a doc about a design says how much of it is built
//   - a setting that is named exists in the code
//   - a script or npm command that is named exists, and the release commands run as dry runs
//
//   scripts/check-docs.mjs
//
// It cannot tell whether a label or a sentence is true. That still takes a reader.
// Files in docs/archive/ describe the past, so only their links are checked.
import { execFileSync, spawnSync } from "node:child_process";
import { existsSync, readFileSync, statSync } from "node:fs";
import { dirname, join, normalize } from "node:path";

const INDEX = "docs/README.md";
// Each doc in these parts of the index needs a status label.
const LABELED_PARTS = ["How it works", "Safety", "The registry", "Plans"];
const WITHOUT_LABEL = ["docs/registry-hosting.md"]; // Instructions, not a design.
const LABEL = /^\*\*Status: (built|partial|proposed)[.,]\*\*/;
// Written like a setting, but something else.
const NOT_SETTINGS = new Set(["PRODUCT_CATALOG"]);
// Nothing reads these any more, and the text about them is still to be removed.
const LEFTOVER_SETTINGS = new Set(["SIGNAL_MARKER_REPO_LIMIT"]);
const RELEASE_DOCS = ["docs/release-checklist.md", "docs/product-export-workflow.md", "docs/releasing.md"];

const problems = [];
const report = (file, text) => problems.push(`${file}: ${text}`);
const read = file => readFileSync(file, "utf8");

const files = execFileSync("git", ["ls-files", "--cached", "--others", "--exclude-standard"], {
  encoding: "utf8",
  maxBuffer: 1 << 28,
}).split("\n").filter(file => file && existsSync(file));
const markdown = files.filter(file => file.endsWith(".md"));
const current = markdown.filter(file => !file.startsWith("docs/archive/"));

/** The text without code blocks, so an example is not taken for a link or a heading. */
const prose = text => text.replace(/^( *)(```|~~~)[\s\S]*?^\1\2 *$/gm, "");
const bashBlocks = text => [...text.matchAll(/^ *```bash\n([\s\S]*?)^ *```/gm)].map(match => match[1]);

const anchors = new Map();
function anchorsOf(file) {
  if (!anchors.has(file)) {
    const found = new Set();
    const seen = new Map();
    for (const [, heading] of prose(read(file)).matchAll(/^#{1,6}\s+(.*?)\s*#*$/gm)) {
      const plain = heading.replace(/\[([^\]]*)\]\([^)]*\)/g, "$1").toLowerCase();
      const slug = plain.replace(/[^\p{L}\p{N}_\- ]/gu, "").replaceAll(" ", "-");
      const times = seen.get(slug) ?? 0;
      seen.set(slug, times + 1);
      found.add(times ? `${slug}-${times}` : slug);
    }
    anchors.set(file, found);
  }
  return anchors.get(file);
}

function checkLinks(file) {
  const text = prose(read(file)).replace(/`[^`\n]*`/g, "");
  const targets = [...text.matchAll(/\]\(<?([^)\s>]+)>?(?:\s+"[^"]*")?\)/g), ...text.matchAll(/\b(?:src|href)="([^"]+)"/g)];
  for (const [, target] of targets) {
    if (/^[a-z][a-z+.-]*:|^\/\//i.test(target)) continue;
    const [path, anchor] = target.split("#");
    const goal = path ? normalize(join(path.startsWith("/") ? "." : dirname(file), decodeURIComponent(path))) : file;
    if (!existsSync(goal)) report(file, `link goes nowhere: ${target}`);
    else if (anchor && goal.endsWith(".md") && statSync(goal).isFile() && !anchorsOf(goal).has(anchor)) {
      report(file, `no such heading: ${target}`);
    }
  }
}

function checkIndex() {
  const index = read(INDEX);
  for (const file of markdown) {
    if (!file.startsWith("docs/") || file === INDEX || /^docs\/products\/README\.md$/.test(file)) continue;
    if (!index.includes(`](${file.slice("docs/".length)})`)) report(INDEX, `does not list ${file}`);
  }
}

function checkLabels() {
  const parts = read(INDEX).split(/^## /m);
  for (const name of LABELED_PARTS) {
    const part = parts.find(text => text.startsWith(`${name}\n`));
    if (!part) {
      report(INDEX, `has no part "${name}"`);
      continue;
    }
    for (const [, target] of part.matchAll(/^\| \[[^\]]*\]\(([^)#]+\.md)\)/gm)) {
      const file = normalize(join("docs", target));
      if (!file.startsWith("docs/") || WITHOUT_LABEL.includes(file) || !existsSync(file)) continue;
      const opening = prose(read(file)).split(/^## /m)[0];
      if (!opening.split("\n").some(line => LABEL.test(line))) {
        report(file, 'say before the first part how much is built: "**Status: built.**", "**Status: partial.**" and what is missing, or "**Status: proposed.**"');
      }
    }
  }
  for (const file of current.filter(name => /^docs\/[^/]+$/.test(name))) {
    for (const line of prose(read(file)).split("\n")) {
      if (/^(\*\*)?Status:/.test(line) && !LABEL.test(line)) report(file, `not one of the three labels: ${line}`);
      if (/^\*\*Status: partial[.,]\*\*\s*$/.test(line)) report(file, "a partial label says what is missing");
    }
  }
  // Code and other docs point at these parts by number, and each stands for itself.
  const parts3 = read("docs/hivecore-architecture.md").split(/^#{2,3} /m).filter(text => /^3\.\d+ /.test(text));
  for (const part of parts3) {
    if (!part.split("\n").slice(1).find(Boolean)?.match(LABEL)) {
      report("docs/hivecore-architecture.md", `no status label under "${part.split("\n")[0]}"`);
    }
  }
}

function checkSettings() {
  const NAME = "[A-Z][A-Z0-9]*(?:_[A-Z0-9]+)+";
  const known = new Set();
  for (const file of files) {
    if (!/\.(rs|[cm]?[jt]sx?|sh|hcl|ya?ml|toml)$|Dockerfile/.test(file) || file.endsWith("package-lock.json") || file === "scripts/check-docs.mjs") continue;
    for (const [name] of read(file).matchAll(new RegExp(NAME, "g"))) known.add(name);
  }
  const all = [...known];
  // A table of one product's settings may leave out the product's prefix.
  const exists = name => known.has(name) || NOT_SETTINGS.has(name) || LEFTOVER_SETTINGS.has(name) || all.some(other => other.endsWith(`_${name}`));
  for (const file of files.filter(name => name.endsWith(".env.example") || current.includes(name))) {
    const pattern = file.endsWith(".md") ? `\`(${NAME})(?:=[^\`]*)?\`|^(?:export )?(${NAME})=` : `^#? ?(${NAME})=()`;
    const names = [...read(file).matchAll(new RegExp(pattern, "gm"))].map(match => match[1] || match[2]);
    for (const name of new Set(names)) {
      if (!exists(name)) report(file, `no code reads the setting ${name}`);
    }
  }
}

function checkCommands() {
  const workspace = JSON.parse(read("package.json")).scripts;
  const packages = ["ui", "product-shell", "ai-models"];
  const expand = text => (text.includes("<name>") ? packages.map(name => text.replaceAll("<name>", name)) : [text]);
  for (const file of current) {
    const text = read(file);
    for (const [path] of text.matchAll(/(?<![\w/.-])(?:\.\/)?scripts\/[\w./-]+\.(?:sh|mjs)\b/g)) {
      const at = [path, join(dirname(file), path)];
      if (!at.some(existsSync)) report(file, `no such script: ${path}`);
    }
    if (!file.startsWith("docs/") || file.startsWith("docs/products/")) continue;
    for (const [, name] of text.matchAll(/^ *npm run ([\w:<>.-]+)/gm)) {
      // After a `cd`, it is another package's command.
      if (name.includes(":") && expand(name).some(each => !workspace[each])) report(file, `no such npm command: ${name}`);
    }
  }
}

/**
 * Run each release command of the docs with --dry-run. Only commands that have a dry run are
 * here, and --dry-run is always added, so nothing is pushed, tagged or published.
 */
function checkReleaseCommands() {
  const tags = () => execFileSync("git", ["tag", "--list"], { encoding: "utf8" });
  const before = tags();
  const commands = new Map();
  for (const file of RELEASE_DOCS) {
    for (const line of bashBlocks(read(file)).flatMap(block => block.split("\n"))) {
      const text = line.trim().replace(/\s+#.*$/, "").replaceAll("<name>", "ui");
      const words = text.split(/\s+/);
      if (words[0] === "./scripts/release-suite.sh") words.push("--branch", "main", "--dry-run");
      else if (words[0] === "./scripts/tag-release.sh") {
        // The other half reads the mirror's remote, which a checkout does not have.
        const own = words.filter(word => word !== "--standalone-only");
        words.splice(0, words.length, ...own, "--monorepo-only", "--dry-run");
      } else if (/^npm run version:/.test(text)) words.push("--dry-run");
      else continue;
      commands.set(words.join(" "), [file, words]);
    }
  }
  if (commands.size < 5) report(RELEASE_DOCS[0], "the release commands were not found, so none was tried");
  for (const [text, [file, [program, ...args]]] of commands) {
    const result = spawnSync(program, args, { encoding: "utf8" });
    if (result.status !== 0) report(file, `this fails: ${text}\n${result.stdout}${result.stderr}`);
  }
  if (tags() !== before) report("scripts", "a dry run made a tag");
}

markdown.forEach(checkLinks);
checkIndex();
checkLabels();
checkSettings();
checkCommands();
checkReleaseCommands();

if (problems.length) {
  for (const problem of problems) console.error(`docs: ${problem}`);
  console.error(`\nThe docs check found ${problems.length} problem(s).`);
  process.exit(1);
}
console.log(`Docs check passed: ${markdown.length} files.`);
