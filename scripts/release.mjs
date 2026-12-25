// Builds the downloads for the system this runs on and puts them in release/. Also puts the app in npm/, for npm-package.mjs.
// - Windows: whosonit.exe, to run without installing, and the installer. The .exe has the same name in every version, so that a new one can replace it.
// - Mac: a .dmg for Apple silicon and Intel.
import { execSync } from "node:child_process";
import { copyFileSync, cpSync, mkdirSync, readFileSync, rmSync } from "node:fs";

const root = new URL("../", import.meta.url);
const path = (name) => new URL(name, root);
const readVersion = (name) => JSON.parse(readFileSync(path(name), "utf8")).version;

const versions = ["package.json", "npm/package.json", "src-tauri/tauri.conf.json"].map((name) => [name, readVersion(name)]);
if (new Set(versions.map(([, v]) => v)).size > 1) {
  throw new Error(`The versions differ: ${versions.map(([name, v]) => `${name} ${v}`).join(", ")}`);
}
const version = versions[0][1];
const run = (command) => execSync(command, { cwd: root, stdio: "inherit" });

rmSync(path("release/"), { recursive: true, force: true });
mkdirSync(path("release/"));

if (process.platform === "win32") {
  run("npx tauri build --bundles nsis");
  const built = "src-tauri/target/release";
  const installer = `whosonit_${version}_x64-setup.exe`;
  copyFileSync(path(`${built}/whosonit-app.exe`), path("release/whosonit.exe"));
  copyFileSync(path(`${built}/bundle/nsis/${installer}`), path(`release/${installer}`));
  copyFileSync(path(`${built}/whosonit-app.exe`), path("npm/whosonit-app.exe"));
} else if (process.platform === "darwin") {
  run("npx tauri build --target universal-apple-darwin --bundles app,dmg");
  const built = "src-tauri/target/universal-apple-darwin/release/bundle";
  const dmg = `whosonit_${version}_universal.dmg`;
  copyFileSync(path(`${built}/dmg/${dmg}`), path(`release/${dmg}`));
  rmSync(path("npm/whosonit.app"), { recursive: true, force: true });
  cpSync(path(`${built}/macos/whosonit.app`), path("npm/whosonit.app"), { recursive: true });
} else {
  throw new Error("whosonit only has downloads for Windows and Mac.");
}
