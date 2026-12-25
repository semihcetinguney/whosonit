// Puts everything to publish in release/, from the app and installer that `tauri build` made:
// - whosonit.exe: the app itself, to run without installing. The same name in every version, so that a new one can replace it.
// - the installer
// - the npm package, with the app inside, so installing it downloads nothing else
import { execSync } from "node:child_process";
import { copyFileSync, mkdirSync, readFileSync, rmSync } from "node:fs";
import { fileURLToPath } from "node:url";

const root = new URL("../", import.meta.url);
const path = (name) => new URL(name, root);
const readVersion = (name) => JSON.parse(readFileSync(path(name), "utf8")).version;

const versions = ["package.json", "npm/package.json", "src-tauri/tauri.conf.json"].map((name) => [name, readVersion(name)]);
if (new Set(versions.map(([, v]) => v)).size > 1) {
  throw new Error(`The versions differ: ${versions.map(([name, v]) => `${name} ${v}`).join(", ")}`);
}

const app = path("src-tauri/target/release/whosonit-app.exe");
const installer = `whosonit_${versions[0][1]}_x64-setup.exe`;

rmSync(path("release/"), { recursive: true, force: true });
mkdirSync(path("release/"));
copyFileSync(app, path("release/whosonit.exe"));
copyFileSync(path(`src-tauri/target/release/bundle/nsis/${installer}`), path(`release/${installer}`));

copyFileSync(app, path("npm/whosonit-app.exe"));
for (const name of ["README.md", "LICENSE"]) copyFileSync(path(name), path(`npm/${name}`));
execSync(`npm pack --pack-destination "${fileURLToPath(path("release"))}"`, { cwd: path("npm/"), stdio: "inherit" });
