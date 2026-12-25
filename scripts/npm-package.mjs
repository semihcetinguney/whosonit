// Makes the npm package from the app that `tauri build` made. The app is inside the package, so installing it downloads nothing else.
import { execSync } from "node:child_process";
import { copyFileSync, readFileSync } from "node:fs";

const root = new URL("../", import.meta.url);
const path = (name) => new URL(name, root);
const version = (name) => JSON.parse(readFileSync(path(name), "utf8")).version;

const versions = ["package.json", "npm/package.json", "src-tauri/tauri.conf.json"].map((name) => [name, version(name)]);
if (new Set(versions.map(([, v]) => v)).size > 1) {
  throw new Error(`The versions differ: ${versions.map(([name, v]) => `${name} ${v}`).join(", ")}`);
}

copyFileSync(path("src-tauri/target/release/whosonit-app.exe"), path("npm/whosonit-app.exe"));
for (const name of ["README.md", "LICENSE"]) copyFileSync(path(name), path(`npm/${name}`));
execSync("npm pack", { cwd: path("npm/"), stdio: "inherit" });
