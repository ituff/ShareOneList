// Run from the checkout root. The tag job verifies the same names that the
// six read-only builds staged, before granting the release action any assets.
import { execFileSync } from "node:child_process";
import {
  copyFileSync,
  cpSync,
  chmodSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  readdirSync,
  statSync,
  symlinkSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

const read = (path) => readFileSync(path, "utf8");
const app = "tauri-app/src-tauri";
const version = JSON.parse(read(`${app}/tauri.conf.json`)).version;
const [target, label] = process.argv.slice(2);
const output = resolve("packages");
const execute = (command, ...args) =>
  execFileSync(command, args, { encoding: "utf8" }).trim();

function packages(v) {
  return {
    "windows-x64": [
      `ShareOneList_${v}_x64-setup.exe`,
      `ShareOneList_${v}_x64.msi`,
      `ShareOneList-v${v}-x64.zip`,
    ],
    "windows-arm64": [
      `ShareOneList_${v}_arm64-setup.exe`,
      `ShareOneList_${v}_arm64.msi`,
      `ShareOneList-v${v}-arm64.zip`,
    ],
    "macos-aarch64": [`ShareOneList_${v}_aarch64.dmg`],
    "macos-x64": [`ShareOneList_${v}_x64.dmg`],
    "linux-x64": [
      `ShareOneList_${v}_amd64.deb`,
      `ShareOneList-${v}-1.x86_64.rpm`,
    ],
    "linux-arm64": [
      `ShareOneList_${v}_arm64.deb`,
      `ShareOneList-${v}-1.aarch64.rpm`,
    ],
  };
}

function verify(names) {
  const actual = readdirSync(output);
  if (actual.length !== names.length)
    throw new Error(`Unexpected release contents: ${actual}`);
  for (const name of names) {
    const file = statSync(join(output, name));
    if (!file.isFile() || file.size === 0)
      throw new Error(`Invalid package: ${name}`);
  }
}

function releaseNotes() {
  const tag = process.env.GITHUB_REF_NAME;
  const match = /^v(\d+\.\d+\.\d+)(?:-[a-zA-Z0-9.]+)?$/.exec(tag);
  if (
    !match ||
    [
      version,
      JSON.parse(read("tauri-app/package.json")).version,
      read("tauri-app/Cargo.toml").match(/^version = "([^"]+)"/m)?.[1],
      read(`${app}/Cargo.toml`).match(/^version = "([^"]+)"/m)?.[1],
    ].some((v) => v !== match[1])
  ) {
    throw new Error(`Tag ${tag} does not match the app version`);
  }
  const section = read("CHANGELOG.md")
    .split(/^## /m)
    .slice(1)
    .find((part) => part.split(/[\s(]/, 1)[0] === tag);
  const notes = section?.split(/\r?\n/).slice(1).join("\n").trim();
  if (!notes) throw new Error(`Missing CHANGELOG section for ${tag}`);
  writeFileSync("release-notes.md", notes + "\n");
  return tag.slice(1);
}

function stage() {
  const names = packages(version)[label];
  if (!names) throw new Error(`Unknown platform: ${label}`);
  const [first, second, third] = names.map((name) => join(output, name));
  const release = resolve(app, "target", target, "release");
  const bundle = join(release, "bundle");
  const arm = target.startsWith("aarch64-");
  if (arm === label.endsWith("x64"))
    throw new Error("Architecture label mismatch");
  mkdirSync(output);

  function copyBundle(dir, extension, destination) {
    const folder = join(bundle, dir);
    const matches = readdirSync(folder).filter((name) =>
      name.endsWith(extension),
    );
    if (matches.length !== 1)
      throw new Error(`Expected one ${extension} in ${folder}`);
    copyFileSync(join(folder, matches[0]), destination);
  }

  if (label.startsWith("windows-")) {
    copyBundle("nsis", ".exe", first);
    copyBundle("msi", ".msi", second);
    const exe = join(release, "ShareOneList.exe");
    const pe = readFileSync(exe);
    if (
      pe.readUInt16LE(pe.readUInt32LE(0x3c) + 4) !== (arm ? 0xaa64 : 0x8664)
    ) {
      throw new Error("Unexpected Windows machine type");
    }
    execFileSync(
      "pwsh",
      [
        "-NoProfile",
        "-Command",
        "Compress-Archive -LiteralPath $env:SOL_EXE -DestinationPath $env:SOL_ZIP -ErrorAction Stop",
      ],
      { env: { ...process.env, SOL_EXE: exe, SOL_ZIP: third } },
    );
  } else if (label.startsWith("macos-")) {
    const source = join(bundle, "macos", "ShareOneList.app");
    execute(
      "lipo",
      "-verify_arch",
      arm ? "arm64" : "x86_64",
      join(source, "Contents/MacOS/ShareOneList"),
    );
    // Build from a directory so the CI runner never needs to mount a DMG.
    const staging = mkdtempSync(join(tmpdir(), "ShareOneList-dmg-"));
    execute("ditto", source, join(staging, "ShareOneList.app"));
    symlinkSync("/Applications", join(staging, "Applications"));
    const helpers = join(staging, "ShareOneList");
    mkdirSync(helpers);
    for (const name of [
      "fix-macos-gatekeeper.command",
      "README-首次启动必读-macOS.txt",
    ]) {
      cpSync(join("scripts", name), join(helpers, name));
    }
    chmodSync(join(helpers, "fix-macos-gatekeeper.command"), 0o755);
    execute(
      "hdiutil",
      "create",
      "-volname",
      "ShareOneList",
      "-srcfolder",
      staging,
      "-format",
      "UDZO",
      "-o",
      first,
    );
    execute("hdiutil", "verify", first);
  } else {
    copyBundle("deb", ".deb", first);
    copyBundle("rpm", ".rpm", second);
    if (
      execute("dpkg-deb", "-f", first, "Architecture") !==
        (arm ? "arm64" : "amd64") ||
      execute("rpm", "-qp", "--queryformat", "%{ARCH}", second) !==
        (arm ? "aarch64" : "x86_64")
    ) {
      throw new Error("Unexpected Linux package architecture");
    }
  }
  verify(names);
}

if (target === "--notes" || target === "--verify") {
  const taggedVersion = releaseNotes();
  if (target === "--verify")
    verify(Object.values(packages(taggedVersion)).flat());
} else {
  stage();
}
