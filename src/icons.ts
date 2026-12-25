import type { Status } from "./model";

const NS = "http://www.w3.org/2000/svg";
const CIRCLE = "M8 1a7 7 0 1 1 0 14A7 7 0 0 1 8 1Z";

const STATUS_ICONS: Record<Status, { shape: string; glyph: string }> = {
  needs_input: { shape: CIRCLE, glyph: "M6 6.2a2 2 0 1 1 2.9 1.8c-.6.3-.9.7-.9 1.3M8 11.8v.1" },
  error: { shape: "M5.2 1h5.6L15 5.2v5.6L10.8 15H5.2L1 10.8V5.2Z", glyph: "M8 4.5v4M8 11.4v.1" },
  working: { shape: "M8 2a6 6 0 1 1 0 12A6 6 0 0 1 8 2Z", glyph: "M8 2a6 6 0 0 1 0 12" },
  done: { shape: "M8 1.8a6.2 6.2 0 1 1 0 12.4A6.2 6.2 0 0 1 8 1.8Z", glyph: "M5.3 8.2l1.9 1.9 3.5-3.9" },
};

function svg(size: number, className: string, paths: { d: string; className?: string }[]): SVGSVGElement {
  const el = document.createElementNS(NS, "svg");
  el.setAttribute("width", String(size));
  el.setAttribute("height", String(size));
  el.setAttribute("viewBox", `0 0 ${size} ${size}`);
  el.setAttribute("fill", "none");
  el.setAttribute("aria-hidden", "true");
  el.setAttribute("class", className);
  for (const { d, className: c } of paths) {
    const path = document.createElementNS(NS, "path");
    path.setAttribute("d", d);
    if (c) path.setAttribute("class", c);
    el.append(path);
  }
  return el;
}

export const statusIcon = (status: Status) =>
  svg(16, `icon icon-${status}`, [
    { d: STATUS_ICONS[status].shape, className: "shape" },
    { d: STATUS_ICONS[status].glyph, className: "glyph" },
  ]);

export const chevron = (open: boolean) =>
  svg(12, "line-icon chevron", [{ d: open ? "M2 8l4-4 4 4" : "M2 4l4 4 4-4" }]);

export const minimizeIcon = () => svg(16, "line-icon", [{ d: "M3 8h10" }]);

export const closeIcon = () => svg(12, "line-icon", [{ d: "M2.5 2.5l7 7M9.5 2.5l-7 7" }]);

export const settingsIcon = () =>
  svg(16, "line-icon", [
    { d: "M1.5 4.5h7M12.5 4.5h2M1.5 11.5h2M7.5 11.5h7" },
    { d: "M10.5 2.5a2 2 0 1 1 0 4a2 2 0 0 1 0-4Z" },
    { d: "M5.5 9.5a2 2 0 1 1 0 4a2 2 0 0 1 0-4Z" },
  ]);
