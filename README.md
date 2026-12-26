# whosonit

A small widget for Windows and Mac (beta) that floats on top of your other windows and shows what your coding agents are doing. It works with Claude Code, Codex and GitHub Copilot, also while their windows are minimized.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/pill-dark.png">
  <img src="docs/pill-light.png" width="309" alt="The closed widget: two agents need input, one has an error and three are working">
</picture>

Click the pill to see each agent:

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/widget-dark.png">
  <img src="docs/widget-light.png" width="424" alt="The open widget: a list of agents, grouped by Needs input, Error, Working and Recently finished">
</picture>

- See which agents need you, which ones ran into an error and which are still working.
- See what each agent is doing and for how long, with its subagents underneath.
- See which step it is on, such as **Step 5/9**, if it keeps a to-do list.
- Click an agent to go to it.
- Get a notification when an agent needs you.

whosonit only reads files on your computer. It never controls your agents and does not send your data anywhere.

## Install

You need Windows 10 or 11, or macOS 12 or later. whosonit is made and tested on Windows 11. The Mac version is a beta: it has only been tested with made-up Claude Code agents, not yet with Codex or Copilot.

### Windows: with the installer

1. Download the `.exe` file from the [Releases page](https://github.com/semihcetinguney/whosonit/releases/latest).
2. Open it and follow the steps.

Windows may say that it protected your PC, because whosonit is not signed with a paid certificate. Check that you downloaded the file from this repository. Then choose **More info** and **Run anyway**.

The installer needs no administrator rights. It only goes online if your PC doesn't have WebView2, the part of Windows that draws the widget. It then gets WebView2 from Microsoft.

### Windows: without installing

Download `whosonit.exe` from the [Releases page](https://github.com/semihcetinguney/whosonit/releases/latest), put it in a folder where it can stay, and open it. Windows may show the same warning as for the installer.

If you move the file later, turn **Start with Windows** off and on again. To update, quit whosonit and replace the file with the new one.

This needs WebView2, which is part of Windows 11. If whosonit doesn't start on Windows 10, use the installer instead.

### Mac (beta)

1. Download the `.dmg` file from the [Releases page](https://github.com/semihcetinguney/whosonit/releases/latest). It works on Apple silicon and Intel.
2. Open it and drag whosonit to **Applications**.
3. Open whosonit. macOS says that it could not verify the app, because it is not signed with a paid Apple certificate. Check that you downloaded it from this repository. Then choose **Done**, not **Move to Trash**. Open **System Settings**, go to **Privacy & Security**, scroll down and choose **Open Anyway**.

### With npm

This needs [Node.js](https://nodejs.org).

```powershell
npm install -g whosonit
whosonit
```

The app itself is inside the package, so nothing else is downloaded. You can close the terminal after starting it. Don't use `npx` if you want whosonit to start together with your computer, because `npx` only keeps a temporary copy.

### New versions

whosonit doesn't go online, so it can't tell you about a new version. To hear about one, choose **Watch**, **Custom** and then **Releases** at the top of [its GitHub page](https://github.com/semihcetinguney/whosonit).

### Start it

The widget appears in the top right corner of your main screen. On a Mac it has an icon in the menu bar, and none in the Dock. There is nothing to set up: agents show up as soon as they start working.

To start whosonit together with your computer, turn on **Start with Windows** in its settings, or **Start when you log in** on a Mac. This is off by default.

## Supported tools

| Tool | Where it runs | What a click does |
| --- | --- | --- |
| Claude Code | Code tab of the Claude app | Brings the Claude app to the front, but does not open the exact chat |
| Claude Code | Terminal | Brings the terminal to the front |
| Codex | App | Opens the chat |
| Codex | Terminal (CLI) | Brings the terminal to the front |
| GitHub Copilot | App | Opens the session |
| GitHub Copilot | Terminal (CLI) | Brings the terminal to the front |

You don't need all of them. whosonit shows the ones you use.

These don't show up: regular Claude chats, cloud sessions, editor extensions, and agents inside WSL or on another computer. Threads in a Claude project only show up when they run on your computer, not in the cloud. That is because whosonit only reads files on your computer: it doesn't go online or use your sign-in.

## Use the widget

- **Open or close the list:** click the pill. Drag it to move it.
- **Show one status:** click its icon at the top of the open list. Click it again to show all.
- **Remove an error:** point at it and click the cross. It comes back if something new goes wrong. Errors also disappear by themselves after an hour.
- **Hide the widget:** click the line in the top right corner of the open list.
- **Show or hide it from anywhere:** press Alt+Shift+W (Option+Shift+W on a Mac), or click the whosonit icon next to the clock or in the menu bar.
- **Quit:** right-click that icon and choose **Quit whosonit**.

To try the widget without real agents, right-click the icon and choose **Made-up agents**.

The widget follows the light or dark setting of your computer.

## Settings

Open the list and click the settings button in the top right corner.

| Setting | Default | What it does |
| --- | --- | --- |
| Tools | All on | Turn off a tool that you don't want to see. Its files are then not read at all. |
| Notify me when an agent needs me | On | Shows a notification when an agent needs input or has an error, also while the widget is hidden. Click it to go to the agent. |
| Play a sound with it | Off | Plays the notification sound of your computer. |
| Show recently finished | On | Shows the last agents that finished, with the first line of their answer. |
| How many to show | 3 | The number of finished agents, from 1 to 10. |
| Shortcut to show or hide | Alt+Shift+W | Click the keys to choose others. Press Backspace while choosing to turn it off. |
| Start with Windows, or Start when you log in | Off | Starts whosonit when you sign in. |

## Privacy

whosonit has no account, no analytics and no network code of its own. What it reads stays on your computer.

**What it reads.** Only these files, which your tools already keep in your user folder:

| Tool | Files |
| --- | --- |
| Claude Code | In `.claude`: the `.json` status files in `sessions` and the chat files in `projects` |
| Codex | In `.codex`: the chat files in `sessions` and the titles in `session_index.jsonl` |
| GitHub Copilot | In `.copilot\session-state`: `events.jsonl` and `workspace.yaml` of each session, and the names of its lock files |

These files hold your chats. whosonit takes out only what the widget shows, such as the title, the current action and the first line of the last answer. It never opens files with sign-in data and never changes any file of these tools.

It also looks at which programs and windows are open, to tell whether an agent is still running and to bring its window to the front.

**What you see.** The widget never shows a full command, because that can contain passwords. It shows a short description instead, such as "Running npm test". That description, a question or an approval request can be text that the agent wrote itself. Notifications show the name of the agent, its tool and that it needs you, but not what it asks, because they can show up on your lock screen.

**What it saves.** Your settings, the position of the widget, and the ids of errors that you removed. On Windows these are in `%APPDATA%\dev.whosonit.widget`. The widget is drawn by WebView2, a part of Windows that Microsoft keeps up to date. It keeps its own files in `%LOCALAPPDATA%\dev.whosonit.widget`. For notifications, whosonit adds its name and icon to the Windows registry.

On a Mac these are in `~/Library/Application Support/dev.whosonit.widget`. The widget is drawn by WebKit, a part of macOS, which keeps its files in `~/Library/Caches` and `~/Library/WebKit`.

## Good to know

- **"May need approval" in Codex is a guess.** Codex does not record approvals. The text appears when a command asks to run outside the sandbox, and stays until that command ends, even if you already approved it.
- **Not every agent has a step number.** It comes from the agent's own to-do list, and many agents don't make one. Newer Claude models only keep one in the threads of a Claude project. The number also goes away when every step is done, or when whosonit can't read the list with certainty.
- **A click can bring the wrong terminal to the front** if you have several terminal windows open.
- **Names can differ.** An agent has the title that its own tool gave it. Without one, whosonit uses one of your first messages. A Claude thread in a project can have another name than in the project itself.
- **An update of a tool can break its part.** whosonit depends on files that these tools can change at any time. The other tools then keep working. I fix this when I can, but I can't promise how fast.

## If something doesn't work

- **An agent is missing:** check that its tool is on in the settings. Agents that you stopped yourself are not shown. If you moved the folder of a tool with `CLAUDE_CONFIG_DIR`, `CODEX_HOME` or `COPILOT_HOME`, set that variable for your whole Windows account, not only in one terminal. The Mac app can't see variables from your terminal settings.
- **The widget is gone:** press Alt+Shift+W, click its icon next to the clock, or start whosonit again.
- **The shortcut does nothing:** another app may already use it. The settings then say so, and you can choose other keys.
- **There are no notifications:** check that notifications are on in the settings of whosonit and of your computer, and that Do not disturb is off. On a Mac, whosonit asks for permission the first time an agent needs you.

Still not working? [Report it](https://github.com/semihcetinguney/whosonit/issues/new/choose). Reports are public, so don't paste chats or session files.

## Uninstall

If you used the Windows installer, remove whosonit in the Windows settings under **Apps**. You can choose there to delete your settings too.

If you used npm, `whosonit.exe` or a Mac:

1. Turn off **Start with Windows** or **Start when you log in** in the settings, if you turned it on.
2. Right-click the whosonit icon next to the clock or in the menu bar and choose **Quit whosonit**. Otherwise not all files can be removed.
3. Run `npm uninstall -g whosonit`, or delete `whosonit.exe` or the Mac app.

To remove your settings too, delete the folders under [Privacy](#privacy). On Windows those are `%APPDATA%\dev.whosonit.widget` and `%LOCALAPPDATA%\dev.whosonit.widget`. The name and icon for notifications are in the registry, under `HKEY_CURRENT_USER\Software\Classes\AppUserModelId\dev.whosonit.widget`.

## Build it yourself

You need [Node.js](https://nodejs.org) 22.12 or later and the latest stable [Rust](https://rustup.rs). On Windows you also need the "Desktop development with C++" part of Microsoft's [C++ build tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/), and on a Mac the command line tools of Xcode (`xcode-select --install`).

Download the code and run this in its folder on Windows:

```powershell
npm install
npm run app:build
.\src-tauri\target\release\whosonit-app.exe
```

`npm run app:dev` starts a version that reloads when you change the code.

On a Mac, run `npm install` and then `npx tauri build --bundles app`. The app is then in `src-tauri/target/release/bundle/macos/`.

`npm run release` makes the downloads for the system that you run it on, and puts them in `release/`. The npm package holds both apps, so GitHub makes that one: see `.github/workflows/release.yml`.

Run the tests with:

```powershell
npm test
cargo test --manifest-path src-tauri/Cargo.toml
```

whosonit is made with [Tauri](https://tauri.app), TypeScript and Rust.

| Part | Where |
| --- | --- |
| The widget itself | `src/` |
| One reader per tool | `src-tauri/src/readers/` |
| Which agents are shown | `src-tauri/src/rules.rs` |
| When you get a notification | `src-tauri/src/alerts.rs` |
| Settings and removed errors | `src-tauri/src/settings.rs` |
| Position and size | `src-tauri/src/window.rs`, `src-tauri/src/geometry.rs` |
| Code that differs per operating system | `src-tauri/src/platform/` |
| Windows installer | `src-tauri/installer/` and `src-tauri/tauri.conf.json` |
| npm package | `npm/` |
| Making the downloads | `scripts/` and `.github/workflows/release.yml` |

Never put real session data in tests or screenshots. The made-up agents are there for that.

## Contribute

Small fixes are welcome as a pull request. For a bigger change, please [open an issue](https://github.com/semihcetinguney/whosonit/issues) first.

## License

[MIT](LICENSE)

whosonit is an independent project. It is not made or endorsed by Anthropic, OpenAI or GitHub.
