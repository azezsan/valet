// Packs the new app (crates/app) into its Setup and update packages, and
// publishes them. CI packs every change; a release publishes what CI packed
// (tested-packages.ts).
//
//   node scripts/app-package.ts pack [--no-ffmpeg] [--no-previous]
//   node scripts/app-package.ts publish <tag>
//   node scripts/app-package.ts vpk-version
//
// `pack` expects `cargo build --release -p recorder-app -p recorder-process`
// to have run and Velopack's packer `vpk` to be installed. It works under
// `<target>/app-package/` and leaves in `assets` there what a release
// carries, with a note of what it is; `publish` takes it from there. What is
// relied on from Velopack, and why a release is published the way it is, is
// in docs/apis/velopack.md.

import { execFileSync, spawnSync } from "node:child_process";
import {
  copyFileSync,
  existsSync,
  mkdirSync,
  readdirSync,
  readFileSync,
  renameSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { join } from "node:path";
import process from "node:process";
import { fileURLToPath } from "node:url";
import { checkAppReleaseTag, latestAppTag } from "./app-release-tag.ts";
import { workspaceVersion } from "./release-tag.ts";

/**
 * What the installed app is to Windows. The id names its folder in
 * `%LocalAppData%` and must never change once a release is out: a copy
 * installed under another id is a different app and gets no update. It must
 * also differ from the app's data folder (`DATA_FOLDER` in
 * crates/app/src/main.rs), which uninstalling must not remove. Both the id
 * and the title are the app's name, Valet (#23).
 */
export const PACKAGE = {
  id: "azezsan.valet",
  title: "Valet",
  authors: "azezsan",
  mainExe: "valet.exe",
  // Velopack's default for Windows. The installed app looks for
  // `releases.<channel>.json`, so this never changes either.
  channel: "win",
} as const;

/**
 * What was packed, in a file beside the packages: the version, and the
 * release the small update package was made against, if there was one.
 */
export type Packed = { version: string; previous: string | null };
export const PACKED_NOTE = "packed.json";

/** Where `pack` leaves a release's files and `publish` takes them from. */
export function assetsFolder(): string {
  const repo = fileURLToPath(new URL("..", import.meta.url));
  return join(process.env.CARGO_TARGET_DIR ?? join(repo, "target"), "app-package", "assets");
}

export function readPacked(assets: string): Packed {
  return JSON.parse(readFileSync(join(assets, PACKED_NOTE), "utf8")) as Packed;
}

/** The file the installed app reads to learn which packages exist. */
const RELEASE_FEED = `releases.${PACKAGE.channel}.json`;

/**
 * The folder FFmpeg's libraries are taken from: `bin` inside `FFMPEG_DIR`,
 * the variable the FFmpeg bindings are built against and where the pinned
 * FFmpeg build keeps its DLLs. This is the one place that decides it.
 */
export function ffmpegLibraries(env: NodeJS.ProcessEnv): string | undefined {
  return env.FFMPEG_DIR ? join(env.FFMPEG_DIR, "bin") : undefined;
}

/** What FFmpeg's licence is called in the package, beside the app's own. */
const FFMPEG_LICENCE = "LICENSE-FFmpeg.txt";

/** The recorder process's exe, which the app starts from its own folder. */
const RECORDER_EXE = "recorder-process.exe";
/**
 * The list the recorder process's build script writes beside its exe: every
 * file of the OBS runtime it placed there, one path a line
 * (`PLACED_LIST` in crates/recorder/src/obs_runtime.rs).
 */
const OBS_RUNTIME_LIST = "obs-runtime.txt";

/**
 * Fills the folder `into` with exactly what is installed: the app, the
 * licence, the notices, every library in the folder `ffmpeg` beside the
 * app, where Windows looks for them, with the FFmpeg build's licence, and from the folder `recorder` the
 * recorder process with the OBS runtime, laid out as it was built. Returns
 * the file names.
 */
export function stage(from: {
  repo: string;
  exe: string;
  ffmpeg: string | undefined;
  recorder: string;
  into: string;
}): string[] {
  if (!existsSync(from.exe)) {
    throw new Error(`${from.exe} does not exist; build ${PACKAGE.mainExe} for release first`);
  }
  const files: [name: string, source: string][] = [
    [PACKAGE.mainExe, from.exe],
    ["LICENSE", join(from.repo, "LICENSE")],
    ["THIRD-PARTY-NOTICES.md", join(from.repo, "THIRD-PARTY-NOTICES.md")],
  ];
  if (from.ffmpeg !== undefined) {
    const libraries = existsSync(from.ffmpeg)
      ? readdirSync(from.ffmpeg).filter((name) => name.toLowerCase().endsWith(".dll"))
      : [];
    if (!libraries.length) throw new Error(`no FFmpeg libraries (*.dll) in ${from.ffmpeg}`);
    for (const name of libraries) files.push([name, join(from.ffmpeg, name)]);
    // The build's licence, which must ship with its libraries
    // (docs/apis/ffmpeg.md), sits beside the bin folder.
    const licence = join(from.ffmpeg, "..", "LICENSE.txt");
    if (!existsSync(licence)) throw new Error(`FFmpeg's ${licence} does not exist`);
    files.push([FFMPEG_LICENCE, licence]);
  }
  const list = join(from.recorder, OBS_RUNTIME_LIST);
  if (!existsSync(join(from.recorder, RECORDER_EXE)) || !existsSync(list)) {
    throw new Error(
      `${from.recorder} has no ${RECORDER_EXE} with its ${OBS_RUNTIME_LIST}; build recorder-process for release first`,
    );
  }
  const runtime = readFileSync(list, "utf8").split("\n").filter(Boolean);
  if (!runtime.length) throw new Error(`${list} lists no file of the OBS runtime`);
  for (const name of [RECORDER_EXE, ...runtime]) files.push([name, join(from.recorder, name)]);
  rmSync(from.into, { recursive: true, force: true });
  for (const [name, source] of files) {
    mkdirSync(join(from.into, name, ".."), { recursive: true });
    copyFileSync(source, join(from.into, name));
  }
  return files.map(([name]) => name);
}

/** The packer's version: that of the `velopack` crate, which the app pins exactly. */
export function vpkVersion(appCargoToml: string): string {
  const version = /^velopack\s*=\s*"=([^"]+)"/m.exec(appCargoToml)?.[1];
  if (!version) throw new Error("crates/app/Cargo.toml does not pin velopack to an exact version");
  return version;
}

const ICON = fileURLToPath(new URL("../crates/app/assets/valet.ico", import.meta.url));

/** The arguments for `vpk`: pack the folder `files` as `version` into the folder `releases`. */
export function vpkPackArgs(version: string, files: string, releases: string): string[] {
  return [
    "pack",
    ...["--packId", PACKAGE.id],
    ...["--packVersion", version],
    ...["--packDir", files],
    ...["--mainExe", PACKAGE.mainExe],
    ...["--packTitle", PACKAGE.title],
    ...["--packAuthors", PACKAGE.authors],
    // On the Setup and in Windows's list of apps.
    ...["--icon", ICON],
    ...["--channel", PACKAGE.channel],
    // Without it the packer assumes a 32-bit app.
    ...["--runtime", "win-x64"],
    ...["--outputDir", releases],
    // Its version is pinned, and asking NuGet for a newer one can take a minute.
    "--skip-updates",
  ];
}

/**
 * Which of the files in the packer's output folder go on the release: all it
 * made, less the files of the previous release that were put there to make
 * the small update package from, and less two files nothing reads.
 */
export function assetsToPublish(packed: string[], previous: string[]): string[] {
  const unread = ["RELEASES", `assets.${PACKAGE.channel}.json`];
  return packed
    .filter((name) => name === RELEASE_FEED || !previous.includes(name))
    .filter((name) => !unread.includes(name))
    .sort();
}

function fail(message: string): never {
  console.error(`✗ ${message}`);
  process.exit(1);
}

function run(command: string, ...args: string[]): void {
  console.log(`$ ${command} ${args.join(" ")}`);
  const result = spawnSync(command, args, { stdio: "inherit" });
  if (result.error) fail(`could not run ${command}: ${result.error.message}`);
  if (result.status !== 0) process.exit(result.status ?? 1);
}

function read(command: string, ...args: string[]): string {
  return execFileSync(command, args, { encoding: "utf8" }).trim();
}

/** A release, as GitHub's API describes it. */
export type Release = { tag_name: string; draft: boolean; assets: { name: string }[] };

/**
 * The release a package of `version` updates copies from: the new app's
 * highest one below it. One whose packages were deleted, which is how a bad
 * release is withdrawn, is passed over.
 */
export function previousRelease(releases: Release[], version: string): string | undefined {
  const tags = releases
    .filter((r) => !r.draft && r.assets.some(({ name }) => name.endsWith("-full.nupkg")))
    .filter((r) => r.assets.some(({ name }) => name === RELEASE_FEED))
    .map((r) => r.tag_name);
  return latestAppTag(tags, version);
}

/** The same, of what is on GitHub now. */
export function publishedBefore(version: string): string | undefined {
  // Only what is needed: whole, a hundred releases are more than Node reads
  // from a program unless told otherwise.
  const needed = "[.[] | {tag_name, draft, assets: [.assets[] | {name}]}]";
  const list = ["api", "repos/{owner}/{repo}/releases?per_page=100", "--jq", needed];
  return previousRelease(JSON.parse(read("gh", ...list)) as Release[], version);
}

/** Puts the full package of the release `tag` into `previous`. */
function downloadPrevious(tag: string, previous: string): void {
  run(
    "gh",
    "release",
    "download",
    tag,
    "--dir",
    previous,
    "--pattern",
    "*-full.nupkg",
    "--pattern",
    RELEASE_FEED,
  );
}

if (import.meta.main) {
  const repo = fileURLToPath(new URL("..", import.meta.url));
  const target = process.env.CARGO_TARGET_DIR ?? join(repo, "target");
  const out = join(target, "app-package");
  const files = join(out, "files");
  const previous = join(out, "previous");
  const releases = join(out, "releases");
  const assets = assetsFolder();
  const [command, ...args] = process.argv.slice(2);
  const cargoToml = readFileSync(join(repo, "Cargo.toml"), "utf8");

  if (command === "vpk-version") {
    console.log(vpkVersion(readFileSync(join(repo, "crates/app/Cargo.toml"), "utf8")));
  } else if (command === "pack") {
    const version = workspaceVersion(cargoToml);
    if (!version) fail("Cargo.toml has no version in [workspace.package]");
    const ffmpeg = args.includes("--no-ffmpeg") ? undefined : ffmpegLibraries(process.env);
    if (!ffmpeg && !args.includes("--no-ffmpeg")) {
      fail("FFMPEG_DIR is not set, so FFmpeg's libraries cannot be packed");
    }
    rmSync(out, { recursive: true, force: true });
    let staged: string[];
    try {
      const built = join(target, "release");
      staged = stage({
        repo,
        exe: join(built, PACKAGE.mainExe),
        ffmpeg,
        recorder: built,
        into: files,
      });
    } catch (e) {
      fail(e instanceof Error ? e.message : String(e));
    }
    console.log(`staged ${staged.length} files`);
    mkdirSync(previous, { recursive: true });
    mkdirSync(releases, { recursive: true });
    const previousTag = args.includes("--no-previous") ? undefined : publishedBefore(version);
    if (previousTag) downloadPrevious(previousTag, previous);
    else console.log("no earlier release to pack against: no small update package is made");
    for (const name of readdirSync(previous))
      copyFileSync(join(previous, name), join(releases, name));
    run("vpk", ...vpkPackArgs(version, files, releases));
    const made = assetsToPublish(readdirSync(releases), readdirSync(previous));
    mkdirSync(assets);
    for (const name of made) renameSync(join(releases, name), join(assets, name));
    const packed: Packed = { version, previous: previousTag ?? null };
    writeFileSync(join(assets, PACKED_NOTE), JSON.stringify(packed));
    console.log(`✓ packed ${made.join(", ")}`);
  } else if (command === "publish") {
    const tag = args[0] ?? fail("usage: node scripts/app-package.ts publish <tag>");
    const check = checkAppReleaseTag(tag, cargoToml);
    if (!check.ok) fail(check.error);
    const packed = readPacked(assets);
    if (packed.version !== check.version) {
      fail(`the packages are of version ${packed.version}, not of ${tag}`);
    }
    const names = readdirSync(assets).filter((name) => name !== PACKED_NOTE);
    // A pre-release, always: the Tauri app's updater reads the latest full
    // release, and must never be handed this one.
    run(
      "gh",
      ...["release", "create", tag, "--verify-tag", "--prerelease", "--latest=false"],
      ...["--title", `${PACKAGE.title} ${check.version}`, "--generate-notes"],
      ...names.map((name) => join(assets, name)),
    );
  } else {
    fail(
      "usage: node scripts/app-package.ts pack [--no-ffmpeg] [--no-previous] | publish <tag> | vpk-version",
    );
  }
}
