import logoUrl from "../src-tauri/icons/logo-small.svg?no-inline";
import { type Side, backend } from "./backend";
import { chevron, closeIcon, minimizeIcon, settingsIcon, statusIcon } from "./icons";
import {
  type Agent,
  MAX_FINISHED,
  SOURCE_NAMES,
  STATUS_NAMES,
  type Settings,
  type Status,
  type Subagent,
  TOOL_NAMES,
  type Tool,
  activeFilter,
  emptyText,
  groupByStatus,
  openHint,
  pillLabel,
  shortcutOf,
  summary,
  systemWords,
  timeText,
} from "./model";

const DRAG_THRESHOLD = 5;
const NOTICE_MS = 4000;
const MAC = navigator.userAgent.includes("Macintosh");
const WORDS = systemWords(MAC);

const widget = document.getElementById("widget")!;
const state = {
  agents: [] as Agent[],
  open: false,
  settingsOpen: false,
  settings: null as Settings | null,
  shortcutWorks: true,
  /** Waiting for the keys of a new shortcut. */
  recording: false,
  autostart: false,
  notice: "",
  filter: null as Status | null,
};

function h<K extends keyof HTMLElementTagNameMap>(
  tag: K,
  props: { class?: string; text?: string; attrs?: Record<string, string> } = {},
  ...children: (Node | null)[]
): HTMLElementTagNameMap[K] {
  const el = document.createElement(tag);
  if (props.class) el.className = props.class;
  if (props.text !== undefined) el.textContent = props.text;
  for (const [k, v] of Object.entries(props.attrs ?? {})) el.setAttribute(k, v);
  el.append(...children.filter((c) => c !== null));
  return el;
}

// Made once, so that it doesn't flicker when the bar is drawn again.
const logo = h("img", {
  class: "logo",
  // Without draggable=false the browser drags the picture instead of the widget.
  attrs: { src: logoUrl, width: "20", height: "20", alt: "", title: "whosonit", draggable: "false" },
});

// Running times are updated in place every second, without rebuilding the list.
let clocks: { el: HTMLElement; item: Subagent }[] = [];

function clock(item: Subagent): HTMLElement {
  const el = h("span", { class: "time", text: timeText(item, Date.now()) });
  clocks.push({ el, item });
  return el;
}

function stepText({ step }: Subagent): HTMLElement | null {
  return step && h("span", { class: "step", text: `Step ${step.number}/${step.total}` });
}

function tick() {
  const now = Date.now();
  for (const { el, item } of clocks) {
    const text = timeText(item, now);
    if (el.textContent !== text) el.textContent = text;
  }
}

function renderBar(): HTMLElement {
  const groups = groupByStatus(state.agents);
  const bar = h("button", {
    class: "bar",
    attrs: {
      type: "button",
      "data-key": "bar",
      "aria-expanded": String(state.open),
      "aria-label": `${summary(groups)}. ${state.open ? "Close" : "Open"} the list`,
    },
  });
  const counts = groups.map((g) => {
    const content = [statusIcon(g.status), h("span", { text: pillLabel(g.status, g.agents.length) })];
    const look = `count count-${g.status}`;
    return state.open ? renderFilter(g.status, look, content) : h("span", { class: look }, ...content);
  });
  // In the pill the counts are part of the button that opens it. In the open list they are filters next to it.
  if (!state.open) bar.append(logo, ...counts);
  if (groups.length === 0) bar.append(h("span", { class: "none", text: "No agents running" }));
  bar.append(chevron(state.open));
  bar.addEventListener("click", () => setOpen(!state.open));

  // In the pill a click on the logo reaches the button around it. In the open list the logo is next to it.
  logo.onclick = state.open ? () => setOpen(false) : null;

  if (!state.open) {
    const top = h("div", { class: "top" }, bar);
    top.addEventListener("pointerdown", trackDrag);
    return top;
  }

  const gear = h(
    "button",
    {
      class: "gear",
      attrs: { type: "button", "data-key": "gear", "aria-label": "Settings", "aria-expanded": String(state.settingsOpen) },
    },
    settingsIcon(),
  );
  gear.addEventListener("click", () => {
    state.settingsOpen = !state.settingsOpen;
    state.recording = false;
    render();
  });
  const minimize = h(
    "button",
    {
      class: "gear",
      attrs: { type: "button", "data-key": "minimize", title: WORDS.minimize, "aria-label": WORDS.minimize },
    },
    minimizeIcon(),
  );
  // Comes back as the pill, from the tray icon or by starting whosonit again.
  minimize.addEventListener("click", async () => {
    await backend.hide();
    setOpen(false);
  });
  const top = h("div", { class: "top" }, logo, ...counts, bar, gear, minimize);
  top.addEventListener("pointerdown", trackDrag);
  return top;
}

function renderFilter(status: Status, look: string, content: Node[]): HTMLElement {
  const active = state.filter === status;
  const hint = active ? "Show all agents" : `Show only: ${STATUS_NAMES[status]}`;
  const button = h(
    "button",
    {
      class: `${look} filter`,
      attrs: { type: "button", title: hint, "data-key": `filter:${status}`, "aria-pressed": String(active) },
    },
    ...content,
  );
  button.addEventListener("click", () => {
    state.filter = active ? null : status;
    render();
    widget.querySelector(".list")?.scrollTo(0, 0);
  });
  return button;
}

function renderSwitch(key: string, label: string, on: boolean, change: (on: boolean) => void): HTMLElement {
  const toggle = h(
    "button",
    { class: "setting", attrs: { type: "button", role: "switch", "data-key": key, "aria-checked": String(on) } },
    h("span", { text: label }),
    h("span", { class: "setting-value" }, h("span", { text: on ? "On" : "Off" }), h("span", { class: "switch" }, h("span"))),
  );
  toggle.addEventListener("click", () => change(!on));
  return toggle;
}

// One at a time, so that quick clicks are saved in the order they were made.
let saving: Promise<void> = Promise.resolve();

function saveSettings(change: Partial<Settings>, problem = "Could not save this setting.") {
  if (!state.settings) return;
  // Shown at once, so that quick clicks build on each other.
  const settings = { ...state.settings, ...change };
  state.settings = settings;
  render();
  saving = saving.then(async () => {
    try {
      await backend.setSettings(settings);
      state.shortcutWorks = await backend.shortcutWorks();
      state.agents = await backend.getAgents();
      render();
    } catch {
      state.settings = await backend.getSettings();
      showNotice(problem);
    }
  });
}

function renderFinished(settings: Settings): HTMLElement {
  const step = (by: number, label: string, text: string) => {
    const count = settings.finished + by;
    const button = h("button", { class: "small", text, attrs: { type: "button", "data-key": `finished:${by}`, "aria-label": label } });
    button.disabled = count < 1 || count > MAX_FINISHED;
    button.addEventListener("click", () => saveSettings({ finished: count }));
    return button;
  };
  return h(
    "div",
    { class: "setting" },
    h("span", { text: "How many to show" }),
    h(
      "span",
      { class: "setting-value" },
      step(-1, "Show one less", "\u2212"),
      h("span", { class: "number", text: String(settings.finished), attrs: { role: "status" } }),
      step(1, "Show one more", "+"),
    ),
  );
}

function renderShortcut(settings: Settings): HTMLElement {
  const text = state.recording ? "Press the keys\u2026" : (settings.shortcut?.replace("Alt", MAC ? "Option" : "Alt") ?? "Off");
  const button = h("button", {
    class: "small keys",
    text,
    attrs: { type: "button", "data-key": "shortcut", "aria-label": `Shortcut to show or hide: ${text}. Click to change` },
  });
  button.addEventListener("click", () => {
    state.recording = !state.recording;
    render();
  });
  const row = h("div", { class: "setting" }, h("span", { text: "Shortcut to show or hide" }), h("span", { class: "setting-value" }, button));
  const hint = state.recording
    ? `Use two of ${WORDS.modifiers} with a letter, number or F key. Backspace turns it off, Esc cancels.`
    : settings.shortcut && !state.shortcutWorks
      ? "Another app already uses these keys. Click them to choose others."
      : "";
  return h("div", {}, row, hint ? h("p", { class: "hint", text: hint }) : null);
}

function recordShortcut(e: KeyboardEvent) {
  // Tab still moves on, for people who only use the keyboard.
  if (e.key === "Tab") {
    state.recording = false;
    render();
    return;
  }
  e.preventDefault();
  if (e.repeat) return;
  const plain = !e.ctrlKey && !e.altKey && !e.shiftKey && !e.metaKey;
  const off = plain && (e.key === "Backspace" || e.key === "Delete");
  const shortcut = shortcutOf(e, MAC);
  if (e.key !== "Escape" && !off && !shortcut) return;
  state.recording = false;
  if (off || shortcut) saveSettings({ shortcut }, "Another app already uses these keys.");
  else render();
}

function renderSettings(settings: Settings): HTMLElement {
  const tools = (Object.keys(TOOL_NAMES) as Tool[]).map((tool) =>
    renderSwitch(`tool:${tool}`, TOOL_NAMES[tool], !settings.hiddenTools.includes(tool), (on) => {
      const others = settings.hiddenTools.filter((t) => t !== tool);
      saveSettings({ hiddenTools: on ? others : [...others, tool] });
    }),
  );
  const autostart = renderSwitch("autostart", WORDS.autostart, state.autostart, async (on) => {
    try {
      state.autostart = await backend.setAutostart(on);
      render();
    } catch {
      showNotice(`${WORDS.system} did not allow this change.`);
    }
  });
  return h(
    "div",
    { class: "settings" },
    h("div", { class: "settings-name", text: "Tools" }),
    ...tools,
    h("div", { class: "settings-name", text: "Alerts" }),
    renderSwitch("alerts", "Notify me when an agent needs me", settings.alerts, (alerts) => saveSettings({ alerts })),
    settings.alerts ? renderSwitch("sound", "Play a sound with it", settings.sound, (sound) => saveSettings({ sound })) : null,
    h("div", { class: "settings-name", text: "Widget" }),
    renderSwitch("showFinished", "Show recently finished", settings.showFinished, (showFinished) => saveSettings({ showFinished })),
    settings.showFinished ? renderFinished(settings) : null,
    renderShortcut(settings),
    autostart,
  );
}

function renderSubagent(sub: Subagent): HTMLElement {
  return h(
    "div",
    { class: "sub" },
    statusIcon(sub.status),
    h(
      "div",
      { class: "text" },
      h("div", { class: "line" }, h("span", { class: "title", text: sub.title }), stepText(sub), clock(sub)),
      h("div", { class: "action", text: sub.action }),
    ),
  );
}

function renderDismiss(agent: Agent): HTMLElement {
  const button = h(
    "button",
    {
      class: "dismiss",
      attrs: { type: "button", title: "Remove from the list", "data-key": `dismiss:${agent.id}`, "aria-label": `Remove ${agent.title} from the list` },
    },
    closeIcon(),
  );
  button.addEventListener("click", async () => {
    try {
      await backend.dismissAgent(agent.id, agent.statusSince);
      state.agents = await backend.getAgents();
      render();
    } catch {
      showNotice("Could not remove this agent.");
    }
  });
  return button;
}

function renderAgent(agent: Agent): HTMLElement {
  const hint = openHint(agent.source);
  const row = h(
    "button",
    { class: "row", attrs: { type: "button", title: hint, "data-key": `agent:${agent.id}` } },
    statusIcon(agent.status),
    h(
      "div",
      { class: "text" },
      h("div", { class: "line" }, h("span", { class: "title", text: agent.title }), stepText(agent), clock(agent)),
      h("div", { class: "line detail" }, h("span", { class: "action", text: agent.action }), h("span", { text: SOURCE_NAMES[agent.source] })),
    ),
  );
  row.addEventListener("click", async () => {
    const opened = await backend.openAgent(agent.id);
    if (opened === "made_up") showNotice(`Made-up agent. A real one ${hint.charAt(0).toLowerCase()}${hint.slice(1)}.`);
    if (opened === "closed") showNotice("This session is closed.");
    if (opened === "not_found") showNotice("Could not find the window of this agent.");
  });
  return h(
    "div",
    { class: `agent agent-${agent.status}` },
    row,
    agent.status === "error" ? renderDismiss(agent) : null,
    ...agent.subagents.map(renderSubagent),
  );
}

function renderList(): HTMLElement {
  const list = h("div", { class: "list" });
  if (state.settingsOpen && state.settings) list.append(renderSettings(state.settings));
  if (state.agents.length === 0 && state.settings) {
    list.append(h("p", { class: "empty", text: emptyText(state.settings) }));
  }
  const group = (status: Status, agents: Agent[]) =>
    list.append(h("div", { class: `group group-${status}` }, h("div", { class: "group-name", text: STATUS_NAMES[status] }), ...agents.map(renderAgent)));
  for (const g of groupByStatus(state.agents)) {
    if (!state.filter || g.status === state.filter) group(g.status, g.agents);
  }
  const done = state.agents.filter((a) => a.status === "done");
  if (done.length > 0 && !state.filter) group("done", done);
  return list;
}

function render() {
  const focused = (document.activeElement as HTMLElement | null)?.dataset.key;
  const scroll = widget.querySelector(".list")?.scrollTop ?? 0;
  clocks = [];
  state.filter = activeFilter(groupByStatus(state.agents), state.filter);
  // Leaves room for the bar, a notice and the shadow on small screens.
  widget.style.setProperty("--max-list", `${screen.availHeight - 120}px`);
  widget.classList.toggle("open", state.open);
  widget.replaceChildren(renderBar());
  if (state.open) {
    const list = renderList();
    widget.append(list);
    if (state.notice) widget.append(h("div", { class: "notice", text: state.notice, attrs: { role: "status" } }));
    list.scrollTop = scroll;
  }
  if (focused) widget.querySelector<HTMLElement>(`[data-key="${CSS.escape(focused)}"]`)?.focus({ preventScroll: true });
}

function setOpen(open: boolean) {
  state.open = open;
  state.filter = null;
  state.settingsOpen = false;
  state.recording = false;
  state.notice = "";
  render();
}

let noticeTimer = 0;
function showNotice(text: string) {
  clearTimeout(noticeTimer);
  state.notice = text;
  render();
  noticeTimer = window.setTimeout(() => {
    state.notice = "";
    render();
  }, NOTICE_MS);
}

function setSide(side: Side) {
  document.body.classList.toggle("side-right", side === "right");
}

// A press that moves becomes a window drag. Windows then takes over the mouse,
// so the press never turns into a click. The first mouse event without a pressed
// button tells us that the drag is over.
let dragging = false;

function trackDrag(down: PointerEvent) {
  if (down.button !== 0) return;
  const stop = () => {
    removeEventListener("pointermove", move);
    removeEventListener("pointerup", stop);
    removeEventListener("pointercancel", stop);
  };
  const move = (e: PointerEvent) => {
    if (Math.hypot(e.screenX - down.screenX, e.screenY - down.screenY) < DRAG_THRESHOLD) return;
    stop();
    dragging = true;
    void backend.startDrag();
  };
  addEventListener("pointermove", move);
  addEventListener("pointerup", stop);
  addEventListener("pointercancel", stop);
}

async function endDrag(e: PointerEvent) {
  if (!dragging || e.buttons !== 0) return;
  dragging = false;
  setSide(await backend.dragEnded());
}

/** macOS focuses the first button when the widget becomes active. That looks as if someone selected it. */
function ignoreFocusByMac() {
  let used = false;
  const use = () => (used = true);
  addEventListener("keydown", use, true);
  addEventListener("pointerdown", use, true);
  addEventListener("blur", () => (used = false));
  addEventListener("focusin", (e) => {
    if (!used) (e.target as HTMLElement).blur();
  });
}

async function start() {
  if (MAC) ignoreFocusByMac();
  addEventListener("pointermove", endDrag);
  addEventListener("pointerover", endDrag);
  addEventListener("contextmenu", (e) => e.preventDefault());
  addEventListener("keydown", (e) => {
    if (state.recording) recordShortcut(e);
    else if (e.key === "Escape" && state.open) setOpen(false);
  });
  // Clicking somewhere else also ends it.
  addEventListener("blur", () => {
    if (!state.recording) return;
    state.recording = false;
    render();
  });

  new ResizeObserver(async () => {
    const { width, height } = widget.getBoundingClientRect();
    setSide(await backend.setSize(Math.ceil(width), Math.ceil(height)));
  }).observe(widget);

  render();
  setInterval(tick, 1000);

  const update = (agents: Agent[]) => {
    state.agents = agents;
    render();
  };
  await backend.onAgents(update);
  update(await backend.getAgents());
  state.settings = await backend.getSettings();
  state.shortcutWorks = await backend.shortcutWorks();
  state.autostart = await backend.getAutostart();
  render();
}

void start();
