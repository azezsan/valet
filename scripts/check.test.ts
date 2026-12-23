import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { everything, parts, testParts } from "./check.ts";

const read = (path: string) => readFileSync(new URL(`../${path}`, import.meta.url), "utf8");

test("CI's parts are the whole of `pnpm check`, with its one test run split", () => {
  const inParts = new Set(
    Object.values(parts).flatMap((steps) => steps.map(([, command]) => command)),
  );
  for (const command of Object.values(testParts)) assert.ok(inParts.delete(command));
  const whole = everything.map(([, command]) => command);
  const [tests] = whole.filter((command) => !inParts.has(command));
  assert.equal(tests, "cargo test --workspace --no-fail-fast");
  assert.deepEqual([...inParts, tests].sort(), [...whole].sort());
});

test("every split of the tests leaves out exactly what the others run", () => {
  const crates = (flag: string) =>
    Object.values(testParts).flatMap((command) =>
      [...command.matchAll(new RegExp(`${flag} (\\S+)`, "g"))].map(([, name]) => name),
    );
  const shell = "shadowplay-recorder";
  assert.deepEqual([...new Set([...crates("-p"), shell])].sort(), crates("--exclude").sort());
  // The crate no split runs must have nothing to run.
  assert.equal(read("src-tauri/Cargo.toml").match(/^test = false$/gm)?.length, 2);
  const filters = Object.values(testParts).flatMap((command) => command.split(" -- ").slice(1));
  assert.deepEqual(filters, ["editor::", "--skip editor::"]);
});

test("CI has a job for every part", () => {
  const ci = read(".github/workflows/ci.yml");
  const matrix = /part: \[([^\]]+)\]/.exec(ci)?.[1]?.split(", ") ?? [];
  const jobs = [...ci.matchAll(/pnpm check (\S+)/g)].map(([, part]) => part);
  assert.deepEqual([...matrix, ...jobs].sort(), Object.keys(parts).sort());
  assert.match(ci, /needs: \[files, lints, tests\]/);
});
