// Merges a pull request the safe way: `pnpm merge <pr>`.
// Waits for the PR's checks and squash-merges. If main then holds exactly the
// files the checks passed on, which is so whenever the PR was up to date with
// main, it is done: CI still runs on main, and is not waited for. Otherwise it
// waits for that run and fails if it does not pass.
// A PR whose version was released after its checks passed is refused: main
// would hold files that cannot be released.

import { execFileSync, spawnSync } from "node:child_process";
import process from "node:process";
import { setTimeout as sleep } from "node:timers/promises";
import { needsABump, releasedFrom } from "./app-version.ts";
import { workspaceVersion } from "./release-tag.ts";

const pr = process.argv[2];
if (!pr) {
  console.error("usage: pnpm merge <pr>");
  process.exit(1);
}

function run(...args: string[]): void {
  console.log(`$ gh ${args.join(" ")}`);
  const result = spawnSync("gh", args, { stdio: "inherit" });
  if (result.status !== 0) process.exit(result.status ?? 1);
}

function read(...args: string[]): string {
  return execFileSync("gh", args, { encoding: "utf8" }).trim();
}

const head = read("pr", "view", pr, "--json", "headRefOid", "--jq", ".headRefOid");
run("pr", "checks", pr, "--watch", "--fail-fast");
const cargoToml = read(
  "api",
  `repos/{owner}/{repo}/contents/Cargo.toml?ref=${head}`,
  ...["-H", "Accept: application/vnd.github.raw+json"],
);
const version = workspaceVersion(cargoToml);
if (!version || releasedFrom(version)) {
  console.error(`✗ ${version ? needsABump(version) : "the PR's Cargo.toml has no version"}`);
  process.exit(1);
}
// Merges what was checked, and nothing pushed since.
run("pr", "merge", pr, "--squash", "--match-head-commit", head);

const commit = read("pr", "view", pr, "--json", "mergeCommit", "--jq", ".mergeCommit.oid");
const tree = (sha: string) =>
  read("api", `repos/{owner}/{repo}/git/commits/${sha}`, "--jq", ".tree.sha");
if (tree(commit) === tree(head)) {
  console.log(`✓ merged as ${commit}, the very files the checks passed on`);
  process.exit(0);
}
console.log(`merged as ${commit}, which no check has run on yet; waiting for CI on main`);

let runId = "";
for (let attempt = 0; attempt < 30 && !runId; attempt++) {
  runId = read(
    "run",
    "list",
    "--commit",
    commit,
    "--json",
    "databaseId",
    "--jq",
    ".[0].databaseId",
  );
  if (!runId) await sleep(5000);
}
if (!runId) {
  console.error(`no CI run appeared for ${commit}`);
  process.exit(1);
}
run("run", "watch", runId, "--exit-status");
console.log("✓ main is green");
