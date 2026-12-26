import { describe, expect, it } from "vitest";
import { type Agent, type Settings, type Status, activeFilter, emptyText, formatAge, formatDuration, groupByStatus, pillLabel, shortcutOf, summary, timeText } from "../model";

const agent = (id: string, status: Status): Agent => ({
  id,
  status,
  title: id,
  action: "",
  step: null,
  source: "codex_app",
  startedAt: 0,
  statusSince: 0,
  subagents: [],
});

describe("formatDuration", () => {
  it("shows minutes, and hours only when needed", () => {
    expect(formatDuration(0)).toBe("0:00");
    expect(formatDuration(761_000)).toBe("12:41");
    expect(formatDuration(3_599_000)).toBe("59:59");
    expect(formatDuration(3_661_000)).toBe("1:01:01");
  });
  it("never goes below zero", () => {
    expect(formatDuration(-5000)).toBe("0:00");
  });
});

describe("timeText", () => {
  it("shows the age of an error and the running time of the rest", () => {
    const now = 600_000;
    expect(timeText({ ...agent("a", "error"), statusSince: now - 360_000 }, now)).toBe("6 min ago");
    expect(timeText({ ...agent("a", "error"), statusSince: now - 5_000 }, now)).toBe("just now");
    expect(timeText(agent("a", "working"), now)).toBe("10:00");
  });
});

describe("formatAge", () => {
  it("uses the largest unit that fits", () => {
    const hour = 3_600_000;
    expect([59_000, 60_000, hour - 1, hour, 23 * hour, 24 * hour, 72 * hour].map(formatAge)).toEqual([
      "just now", "1 min ago", "59 min ago", "1 h ago", "23 h ago", "1 day ago", "3 days ago",
    ]);
  });
});

describe("groups", () => {
  const groups = groupByStatus([agent("w", "working"), agent("e", "error"), agent("n1", "needs_input"), agent("n2", "needs_input")]);
  it("orders by urgency and leaves out empty groups", () => {
    expect(groups.map((g) => g.status)).toEqual(["needs_input", "error", "working"]);
    expect(groupByStatus([agent("w", "working")])).toHaveLength(1);
  });
  it("does not count finished agents", () => {
    expect(groupByStatus([agent("d", "done")])).toEqual([]);
    expect(timeText(agent("d", "done"), 7_200_000)).toBe("2 h ago");
  });
  it("ends a filter when its last agent is gone", () => {
    expect(activeFilter(groups, "error")).toBe("error");
    expect(activeFilter(groupByStatus([agent("w", "working")]), "error")).toBeNull();
    expect(activeFilter(groups, null)).toBeNull();
  });
  it("describes the counts", () => {
    expect(summary(groups)).toBe("2 Needs input, 1 Error, 1 Working");
    expect(summary([])).toBe("No agents running");
    expect(pillLabel("needs_input", 1)).toBe("1 needs input");
    expect(pillLabel("needs_input", 2)).toBe("2 need input");
    expect(pillLabel("working", 2)).toBe("2");
  });
});

describe("shortcutOf", () => {
  const press = (keyCode: number, ...keys: ("ctrlKey" | "altKey" | "shiftKey" | "metaKey")[]) =>
    shortcutOf({ keyCode, ctrlKey: false, altKey: false, shiftKey: false, metaKey: false, ...Object.fromEntries(keys.map((k) => [k, true])) });
  it("writes the keys in a fixed order", () => {
    expect(press(87, "shiftKey", "altKey")).toBe("Alt+Shift+W");
    expect(press(49, "ctrlKey", "metaKey")).toBe("Ctrl+Win+1");
    expect(shortcutOf({ keyCode: 49, ctrlKey: true, altKey: false, shiftKey: false, metaKey: true }, true)).toBe("Ctrl+Cmd+1");
    expect(press(120, "ctrlKey", "altKey")).toBe("Ctrl+Alt+F9");
    expect(press(32, "ctrlKey", "shiftKey")).toBe("Ctrl+Shift+Space");
  });
  it("waits for two modifiers and a key", () => {
    expect(press(67, "ctrlKey")).toBeNull();
    expect(press(18, "altKey", "shiftKey")).toBeNull();
    expect(press(123, "altKey", "shiftKey")).toBeNull();
  });
});

describe("emptyText", () => {
  const settings: Settings = { hiddenTools: [], showFinished: true, finished: 3, alerts: true, sound: false, shortcut: null };
  it("names only the tools that are on", () => {
    expect(emptyText(settings)).toBe("Agents from Claude Code, Codex and GitHub Copilot show up here when they start.");
    expect(emptyText({ ...settings, hiddenTools: ["codex", "copilot"] })).toBe("Agents from Claude Code show up here when they start.");
    expect(emptyText({ ...settings, hiddenTools: ["claude_code", "codex", "copilot"] })).toBe("All tools are turned off in the settings.");
  });
});
