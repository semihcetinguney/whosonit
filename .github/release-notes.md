The widget now shows which step of its to-do list an agent is on, such as **Step 5/9**.

- The number is next to the running time, also when an agent needs you or has an error.
- It comes from the agent's own to-do list. Many agents don't make one, and then there is no number. Newer Claude models only keep one in the threads of a Claude project.
- It works with Claude Code, Codex and GitHub Copilot. For Codex and Copilot it has only been tested with made-up agents.

To update, quit whosonit from its tray or menu bar icon and install the new version over the old one. With npm: `npm install -g whosonit@latest`.

| Download | For |
| --- | --- |
| `whosonit_1.2.0_x64-setup.exe` | Windows 10 and 11, with an installer |
| `whosonit.exe` | Windows, to run without installing |
| `whosonit_1.2.0_universal.dmg` | macOS 12 or later (beta), on Apple silicon and Intel |

With npm: `npm install -g whosonit`, then `whosonit`. The `.tgz` file is that same package.

Windows and macOS show a warning the first time, because whosonit is not signed with a paid certificate. The [README](https://github.com/semihcetinguney/whosonit#install) explains how to open it.

The Mac version is a beta. It has only been tested with made-up Claude Code agents, not yet with Codex or Copilot. Please [report it](https://github.com/semihcetinguney/whosonit/issues/new/choose) if something doesn't work.

whosonit is an independent project. It is not made or endorsed by Anthropic, OpenAI or GitHub.
