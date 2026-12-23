export function rdpBounds(
  rect: Pick<DOMRect, "left" | "top" | "right" | "bottom">,
  scale: number,
): [number, number, number, number] {
  const x = Math.round(rect.left * scale);
  const y = Math.round(rect.top * scale);
  return [
    x,
    y,
    Math.round(rect.right * scale) - x,
    Math.round(rect.bottom * scale) - y,
  ];
}

type Edges = Pick<DOMRect, "left" | "top" | "right" | "bottom">;

export function rdpMenuCutout(
  pane: Edges,
  menu: Edges,
  scale: number,
): [number, number, number, number] | null {
  const [x, y, w, h] = rdpBounds(pane, scale);
  if (
    menu.right <= pane.left ||
    menu.left >= pane.right ||
    menu.bottom <= pane.top ||
    menu.top >= pane.bottom ||
    menu.left >= menu.right ||
    menu.top >= menu.bottom
  )
    return null;
  const left = Math.max(0, Math.floor(menu.left * scale) - x);
  const top = Math.max(0, Math.floor(menu.top * scale) - y);
  const right = Math.min(w, Math.ceil(menu.right * scale) - x);
  const bottom = Math.min(h, Math.ceil(menu.bottom * scale) - y);
  return right > left && bottom > top ? [left, top, right, bottom] : null;
}
