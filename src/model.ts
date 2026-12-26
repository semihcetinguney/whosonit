// Mirrors src-tauri/src/model.rs.

export type Status = "needs_input" | "error" | "working" | "done";

export type Source =
  | "claude_code_tab"
  | "claude_code_terminal"
  | "codex_app"
  | "codex_cli"
  | "copilot_app"
  | "copilot_cli";

export interface Subagent {
  id: string;
  title: string;
  action: string;
  /** Null if the agent keeps no to-do list, or does not record it. */
  step: { number: number; total: number } | null;
  status: Status;
  startedAt: number;
  statusSince: number;
}

export interface Agent extends Subagent {
  source: Source;
  subagents: Subagent[];
}

/** The active ones, most urgent first. Finished agents are listed separately. */
export const STATUS_ORDER: Status[] = ["needs_input", "error", "working"];

export const STATUS_NAMES: Record<Status, string> = {
  needs_input: "Needs input",
  error: "Error",
  working: "Working",
  done: "Recently finished",
};

export const SOURCE_NAMES: Record<Source, string> = {
  claude_code_tab: "Claude Code tab",
  claude_code_terminal: "Claude Code terminal",
  codex_app: "Codex app",
  codex_cli: "Codex CLI",
  copilot_app: "Copilot app",
  copilot_cli: "Copilot CLI",
};

export function openHint(source: Source): string {
  switch (source) {
    case "codex_app":
      return "Opens this chat in the Codex app";
    case "copilot_app":
      return "Opens this session in the Copilot app";
    case "claude_code_tab":
      return "Brings the Claude app to the front";
    default:
      return "Brings the terminal window to the front";
  }
}

export function formatDuration(ms: number): string {
  const s = Math.max(0, Math.floor(ms / 1000));
  const pad = (n: number) => String(n).padStart(2, "0");
  const minutes = Math.floor(s / 60);
  return s >= 3600
    ? `${Math.floor(s / 3600)}:${pad(minutes % 60)}:${pad(s % 60)}`
    : `${minutes}:${pad(s % 60)}`;
}

export function formatAge(ms: number): string {
  const minutes = Math.floor(Math.max(0, ms) / 60_000);
  if (minutes < 1) return "just now";
  if (minutes < 60) return `${minutes} min ago`;
  const hours = Math.floor(minutes / 60);
  if (hours < 24) return `${hours} h ago`;
  const days = Math.floor(hours / 24);
  return days === 1 ? "1 day ago" : `${days} days ago`;
}

/** Errors and finished agents say how long ago that was. The rest shows its running time. */
export function timeText(item: Subagent, now: number): string {
  return item.status === "error" || item.status === "done"
    ? formatAge(now - item.statusSince)
    : formatDuration(now - item.startedAt);
}

export interface Group {
  status: Status;
  agents: Agent[];
}

export function groupByStatus(agents: Agent[]): Group[] {
  return STATUS_ORDER.map((status) => ({
    status,
    agents: agents.filter((a) => a.status === status),
  })).filter((g) => g.agents.length > 0);
}

/** The filter to use for these groups. It ends when no agent with that status is left. */
export function activeFilter(groups: Group[], filter: Status | null): Status | null {
  return groups.some((g) => g.status === filter) ? filter : null;
}

export function pillLabel(status: Status, count: number): string {
  if (status !== "needs_input") return String(count);
  return count === 1 ? "1 needs input" : `${count} need input`;
}

export function summary(groups: Group[]): string {
  if (groups.length === 0) return "No agents running";
  return groups.map((g) => `${g.agents.length} ${STATUS_NAMES[g.status]}`).join(", ");
}

export type Tool = "claude_code" | "codex" | "copilot";

export const TOOL_NAMES: Record<Tool, string> = {
  claude_code: "Claude Code",
  codex: "Codex",
  copilot: "GitHub Copilot",
};

/** Mirrors src-tauri/src/settings.rs. */
export interface Settings {
  hiddenTools: Tool[];
  showFinished: boolean;
  finished: number;
  alerts: boolean;
  sound: boolean;
  shortcut: string | null;
}

export const MAX_FINISHED = 10;

export function emptyText(settings: Settings): string {
  const names = (Object.keys(TOOL_NAMES) as Tool[]).filter((t) => !settings.hiddenTools.includes(t)).map((t) => TOOL_NAMES[t]);
  if (names.length === 0) return "All tools are turned off in the settings.";
  const last = names.pop();
  return `Agents from ${names.length > 0 ? `${names.join(", ")} and ` : ""}${last} show up here when they start.`;
}

/** What things are called on each system. */
export function systemWords(mac: boolean) {
  return mac
    ? { system: "macOS", autostart: "Start when you log in", minimize: "Hide to the menu bar", modifiers: "Ctrl, Option, Shift and Cmd" }
    : { system: "Windows", autostart: "Start with Windows", minimize: "Minimize to the tray", modifiers: "Ctrl, Alt, Shift and Win" };
}

type KeyPress = Pick<KeyboardEvent, "keyCode" | "ctrlKey" | "altKey" | "shiftKey" | "metaKey">;

/**
 * The shortcut for a key press, such as "Alt+Shift+W". Null while it is not complete.
 * It needs two of Ctrl, Alt, Shift and Win (Cmd on a Mac), so that it can't block normal typing or copying.
 */
export function shortcutOf(e: KeyPress, mac = false): string | null {
  const modifiers = [e.ctrlKey && "Ctrl", e.altKey && "Alt", e.shiftKey && "Shift", e.metaKey && (mac ? "Cmd" : "Win")].filter((m) => m !== false);
  // Windows registers shortcuts by this number. `code` is the place on the keyboard, which differs per layout.
  const n = e.keyCode;
  const isLetterOrDigit = (n >= 65 && n <= 90) || (n >= 48 && n <= 57);
  // F12 is reserved by Windows.
  const key = isLetterOrDigit ? String.fromCharCode(n) : n >= 112 && n <= 122 ? `F${n - 111}` : n === 32 ? "Space" : null;
  return key && modifiers.length >= 2 ? [...modifiers, key].join("+") : null;
}
