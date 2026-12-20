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
