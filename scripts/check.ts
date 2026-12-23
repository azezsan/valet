// Runs every check the project has, in order, and stops at the first failure.
// This is the one command that says whether a change is good: `pnpm check`.
//
// CI runs the same list as jobs side by side, one part each:
// `node scripts/check.ts <part>`. The parts together are the whole list
// (check.test.ts), and .github/workflows/ci.yml has a job for each.

import { spawnSync } from "node:child_process";
import process from "node:process";
import { withFfmpegOnPath } from "./ffmpeg.ts";

type Step = [name: string, command: string];

const onWindows = process.platform === "win32";

/** The Rust build links FFmpeg, and the tests make videos with it. */
const ffmpeg: Step = ["FFmpeg is set up", "node scripts/ffmpeg.ts"];

/** What needs neither Windows nor a build of the Rust code. */
const files: Step[] = [
  ["the version is not released yet", "node scripts/app-version.ts check"],
  ["script tests", 'node --test "scripts/*.test.ts"'],
  ["Prettier", "pnpm exec prettier --check ."],
  ["ESLint", "pnpm exec eslint ."],
  ["svelte-check", "pnpm exec svelte-check --tsgo --tsconfig ./tsconfig.json"],
  ["rustfmt", "cargo fmt --all --check"],
  ["cargo-deny", "cargo deny check"],
  ["pnpm audit", "pnpm audit"],
  ["gitleaks", "gitleaks dir . --no-banner --redact"],
];

/** Generated code and lints. The UI bundle is embedded by the Rust build. */
const lints: Step[] = [
  ["build the UI", "pnpm ui:build"],
  // A debug build of the Tauri app writes the TypeScript bindings.
  ["generate the bindings", "cargo run -p shadowplay-recorder -- --export-bindings"],
  ["bindings are up to date", "git diff --exit-code -- src/lib/bindings.ts"],
  ["Clippy", "cargo clippy --workspace --all-targets -- -D warnings"],
  // Off Windows, also lint the core, the recorder process and the site window
  // for Windows, where the core's platform layer, the recorder's capture code
  // and the site window's platform code are the real ones. Neither shell crate
  // can be cross-checked this way; for the new app, GPUI's build script needs
  // a Windows resource compiler. SQLite's C code cannot be compiled for
  // Windows here either (no Windows headers), and a lint links nothing, so
  // the two variables tell its build script to expect a ready-made library
  // and compile none. See docs/apis/sqlite.md.
  ...(onWindows
    ? []
    : ([
        [
          "Clippy for Windows",
          "LIBSQLITE3_SYS_USE_PKG_CONFIG=1 SQLITE3_LIB_DIR=. cargo clippy -p recorder-core -p recorder-process -p recorder-site-window --all-targets --target x86_64-pc-windows-msvc -- -D warnings",
        ],
      ] satisfies [string, string][])),
];

/**
 * The Rust tests, whole and as CI splits them. The splits leave out what
 * another one runs, so a new test or crate falls into one of them by itself.
 * The Tauri shell has no tests, and `lints` builds it.
 */
const tests = "cargo test --workspace --no-fail-fast";
export const testParts: Record<string, string> = {
  "test-editor": "cargo test -p recorder-app --no-fail-fast -- editor::",
  "test-app": "cargo test -p recorder-app --no-fail-fast -- --skip editor::",
  "test-render": "cargo test -p recorder-render --no-fail-fast",
  "test-rest":
    "cargo test --workspace --exclude recorder-app --exclude recorder-render --exclude shadowplay-recorder --no-fail-fast",
};

export const parts: Record<string, Step[]> = {
  files,
  lints: [ffmpeg, ...lints],
  ...Object.fromEntries(
    Object.entries(testParts).map(([part, command]) => [
      part,
      [ffmpeg, ["Rust tests", command] as Step],
    ]),
  ),
};

export const everything: Step[] = [ffmpeg, ...lints, ["Rust tests", tests], ...files];

function run(steps: Step[]): void {
  for (const [name, command] of steps) {
    console.log(`\n── ${name}: ${command}`);
    // On Windows the test programs load FFmpeg's DLLs from the path.
    const env = withFfmpegOnPath(process.env);
    const result = spawnSync(command, { stdio: "inherit", shell: true, env });
    if (result.status !== 0) {
      console.error(`\n✗ ${name} failed`);
      process.exit(result.status ?? 1);
    }
  }
}

if (import.meta.main) {
  const part = process.argv[2];
  const steps = part === undefined ? everything : parts[part];
  if (!steps) {
    console.error(`no part ${part}; there are ${Object.keys(parts).join(", ")}`);
    process.exit(1);
  }
  run(steps);
  console.log(`\n✓ ${part === undefined ? "all checks" : part} passed`);
}
