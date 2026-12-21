export const tabDropSlot = (centers: number[], x: number) =>
  centers.filter((center) => center < x).length;

export const moveTab = (order: number[], id: number, slot: number) => {
  const from = order.indexOf(id);
  if (from < 0) return order;
  const bounded = Math.max(0, Math.min(order.length, slot));
  const to = bounded > from ? bounded - 1 : bounded;
  if (to === from) return order;
  const next = order.filter((value) => value !== id);
  next.splice(to, 0, id);
  return next;
};

export function pinnedFirst(order: number[], pinned: ReadonlySet<number>) {
  if (!pinned.size) return order;
  return [
    ...order.filter((id) => pinned.has(id)),
    ...order.filter((id) => !pinned.has(id)),
  ];
}
