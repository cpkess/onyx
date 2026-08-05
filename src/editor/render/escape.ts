// HTML escaping for the hand-built markup in the render pipeline.
//
// Dataview results, linked references, and primitives assemble HTML as strings
// and assign it via `innerHTML`, so every interpolated value has to be escaped
// at the point it goes in. These were previously duplicated (and subtly
// different) across three modules; keep one copy so a fix lands everywhere.

/** Escape for text content: `&`, `<`, `>`. */
export function escapeHtml(s: string): string {
  return s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;");
}

/** Escape for a double-quoted attribute value: `&`, `<`, `>`, `"`, `'`. */
export function escapeAttr(s: string): string {
  return escapeHtml(s).replace(/"/g, "&quot;").replace(/'/g, "&#39;");
}
