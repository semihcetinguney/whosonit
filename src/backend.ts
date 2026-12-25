import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import type { Agent, Settings } from "./model";

/** The side of the widget that stays in place when its width changes. */
export type Side = "left" | "right";

export const backend = {
  getAgents: () => invoke<Agent[]>("get_agents"),
  onAgents: (handler: (agents: Agent[]) => void) => listen<Agent[]>("agents", (e) => handler(e.payload)),
  setSize: (width: number, height: number) => invoke<Side>("set_size", { width, height }),
  startDrag: () => getCurrentWindow().startDragging(),
  dragEnded: () => invoke<Side>("drag_ended"),
  openAgent: (id: string) => invoke<"yes" | "not_found" | "closed" | "made_up">("open_agent", { id }),
  /** Removes it until its status changes again. */
  dismissAgent: (id: string, since: number) => invoke<void>("dismiss_agent", { id, since }),
  getSettings: () => invoke<Settings>("get_settings"),
  /** Fails if another app already uses a new shortcut. Nothing changes then. */
  setSettings: (settings: Settings) => invoke<Settings>("set_settings", { settings }),
  shortcutWorks: () => invoke<boolean>("shortcut_works"),
  hide: () => invoke<void>("hide_widget"),
  getAutostart: () => invoke<boolean>("get_autostart"),
  setAutostart: (enabled: boolean) => invoke<boolean>("set_autostart", { enabled }),
};
