// All coordinates are logical pixels relative to the monitor work area.
export type Rect = { x: number; y: number; width: number; height: number };
export const rowHeight = 32;
const inset = 6;
const gap = 4;
const shadow = 10;
const divider = 11;
const heading = 28;

export function popupLayout(area: Rect, count: number, expanded: boolean) {
  const recent = Math.min(3, count);
  const leftward = area.x > area.width / 2;
  const room = area.width - 2 * shadow;
  const width = count ? Math.min(308, Math.floor((room - gap) / 2)) : Math.min(208, room);
  const height = Math.min(area.height - 2 * shadow, 2 * inset + 3 * rowHeight + divider
    + (count ? heading + (recent + 1) * rowHeight + divider : 0));
  // Reserve space on the chosen side even when the taskbar icon sits near the centre.
  const reserve = count ? Math.min(232, room - width - gap) + gap : 0;
  const x = leftward
    ? Math.max(shadow + reserve, Math.min(area.width - shadow - width, area.x - width))
    : Math.max(shadow, Math.min(area.width - shadow - width - reserve, area.x));
  const y = Math.max(shadow, Math.min(area.height - shadow - height, area.y > area.height / 2 ? area.y - height : area.y));
  const main = { x, y, width, height };
  let history: Rect | null = null;
  if (expanded && count) {
    const available = (leftward ? x : area.width - x - width) - shadow - gap;
    const sideWidth = Math.min(548, available);
    const sideHeight = Math.min(440, area.height - 2 * shadow, count * rowHeight + 2 * inset);
    const moreY = y + heading + recent * rowHeight;
    history = {
      x: leftward ? x - gap - sideWidth : x + width + gap,
      y: Math.min(moreY, area.height - shadow - sideHeight),
      width: sideWidth, height: sideHeight,
    };
  }
  const left = Math.min(x, history?.x ?? x) - shadow;
  const top = Math.min(y, history?.y ?? y) - shadow;
  const right = Math.max(x + width, history ? history.x + history.width : 0) + shadow;
  const bottom = Math.max(y + height, history ? history.y + history.height : 0) + shadow;
  const local = (r: Rect) => ({ ...r, x: r.x - left, y: r.y - top });
  return { left, top, width: right - left, height: bottom - top, main: local(main),
    history: history && local(history), leftward };
}
