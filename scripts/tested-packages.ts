// The packages CI made of a commit whose checks passed, so that a release
// publishes exactly what was tested instead of building it again.
//
//   node scripts/tested-packages.ts name     what CI calls the packages of this checkout
//   node scripts/tested-packages.ts fetch    download them, if there are any to publish
//
// CI names the packages after the git tree they were built from. A tree is
// the content of every file and nothing else, so the packages a pull
// request's checks made are found again from the commit it was merged as.
//
// `fetch` puts them where `app-package.ts publish` takes them from and says
// `found=true`, or `found=false` when they have to be built, as a line for
// GitHub Actions' step outputs.

import { execFileSync } from "node:child_process";
import { appendFileSync, rmSync } from "node:fs";
import process from "node:process";
import { assetsFolder, publishedBefore, readPacked } from "./app-package.ts";
import type { Packed } from "./app-package.ts";

const CI_WORKFLOW = ".github/workflows/ci.yml";

export function packagesName(tree: string): string {
  return `valet-packages-${tree}`;
}

/** A run of CI that kept packages, as GitHub's API describes it. */
export type Run = {
  id: number;
  path: string;
  conclusion: string | null;
  repository: { id: number };
  head_repository: { id: number } | null;
};

/**
 * Whether a run's packages may be published: CI itself made them, every one
 * of its jobs passed, and it ran on a branch of this repository. The last is
 * what keeps a stranger out: a pull request from a fork runs the fork's own
 * version of CI, which can give any file the name looked for here.
 */
export function mayPublish(run: Run): boolean {
  return (
    run.path === CI_WORKFLOW &&
    run.conclusion === "success" &&
    run.head_repository?.id === run.repository.id
  );
}

/**
 * Why packages that passed cannot be published any more, if they cannot. The
 * small update package only fits copies of the release it was made against.
 */
export function outdated(packed: Packed, latest: string | undefined): string | undefined {
  if (packed.previous === (latest ?? null)) return undefined;
  return `they were packed against ${packed.previous ?? "no release"}, and the latest is ${latest ?? "none"}`;
}

function read(command: string, ...args: string[]): string {
  return execFileSync(command, args, { encoding: "utf8" }).trim();
}

/** The run whose packages of `tree` may be published, if there is one. */
export function testedRun(tree: string): Run | undefined {
  const query = `name=${packagesName(tree)}&per_page=100`;
  const ids = read(
    "gh",
    ...["api", `repos/{owner}/{repo}/actions/artifacts?${query}`],
    ...["--jq", ".artifacts[] | select(.expired | not) | .workflow_run.id"],
  );
  return ids
    .split("\n")
    .filter(Boolean)
    .map((id) => JSON.parse(read("gh", "api", `repos/{owner}/{repo}/actions/runs/${id}`)) as Run)
    .find(mayPublish);
}

function fetch(tree: string): boolean {
  const run = testedRun(tree);
  if (!run) {
    console.log(`no run of CI passed with packages of ${tree}`);
    return false;
  }
  const assets = assetsFolder();
  rmSync(assets, { recursive: true, force: true });
  read("gh", "run", "download", String(run.id), "--name", packagesName(tree), "--dir", assets);
  const packed = readPacked(assets);
  const reason = outdated(packed, publishedBefore(packed.version));
  if (reason) {
    console.log(`the packages of run ${run.id} cannot be used: ${reason}`);
    return false;
  }
  console.log(`✓ the packages of run ${run.id}, which passed every check`);
  return true;
}

if (import.meta.main) {
  const tree = read("git", "rev-parse", "HEAD^{tree}");
  const command = process.argv[2];
  if (command === "name") {
    console.log(packagesName(tree));
  } else if (command === "fetch") {
    const line = `found=${fetch(tree)}`;
    console.log(line);
    if (process.env.GITHUB_OUTPUT) appendFileSync(process.env.GITHUB_OUTPUT, `${line}\n`);
  } else {
    console.error("usage: node scripts/tested-packages.ts name | fetch");
    process.exit(1);
  }
}
