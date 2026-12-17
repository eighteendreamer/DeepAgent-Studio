import { drawDom } from "../liquid-glass/dom-snapshot";

const compression = 0.35;
const clamp = (n: number) => Math.min(1, Math.max(0, n));

export function stripFrame(card: DOMRect, channel: DOMRect, index: number, progress: number, strips = 40) {
  const mouth = channel.top + channel.height * 130 / 160;
  const depth = mouth - channel.top;
  const distance = card.bottom - mouth + depth / compression + 2;
  const ease = progress < 0.5 ? 4 * progress ** 3 : 1 - 4 * (1 - progress) ** 3;
  const height = card.height / strips;
  const center = card.top + (index + 0.5) * height;
  const y = center - ease * distance;
  // Compress both edges so the strip crossing the mouth stays attached to its neighbours.
  const mapY = (v: number) => v < mouth ? mouth - (mouth - v) * compression : v;
  const top = mapY(y - height / 2);
  const bottom = mapY(y + height / 2);
  const radius = clamp((mapY(y) - channel.top) / depth);
  const neck = Math.min(0.5, 240 / card.width);
  const taper = Math.max(40, card.top - mouth - 4);
  const spread = (v: number) => {
    const t = clamp((v - mouth) / taper);
    return t * t * (3 - 2 * t);
  };
  const widthAt = (v: number) => neck * clamp((v - channel.top) / depth) + (1 - neck) * spread(v);
  const dx = channel.left + channel.width / 2 - (card.left + card.width / 2);
  return {
    x: dx * (1 - spread(y)),
    y: (top + bottom) / 2 - center,
    topWidth: widthAt(top),
    bottomWidth: widthAt(bottom),
    height: (bottom - top) / height,
    opacity: radius ** 0.6,
  };
}

export function paperStrips(panel: HTMLElement, layer: HTMLElement, channel: DOMRect) {
  const card = panel.getBoundingClientRect();
  const strips = Math.ceil(card.height / 2);
  const height = card.height / strips;
  // Rasterize the visible form once. The strips never contain live controls or diagnostic JSON.
  const scale = Math.min(window.devicePixelRatio, 2);
  const sheet = document.createElement("canvas");
  sheet.width = Math.ceil(card.width * scale);
  sheet.height = Math.ceil(card.height * scale);
  const ctx = sheet.getContext("2d")!;
  ctx.scale(scale, scale);
  drawDom(ctx, panel, {
    origin: card, region: card,
    skip: el => el.matches("[data-diagnostic-raw] pre, textarea"),
  });
  // Native input values aren't text nodes.
  const viewport = panel.querySelector("form")!.getBoundingClientRect();
  ctx.beginPath();
  ctx.rect(viewport.left - card.left, viewport.top - card.top, viewport.width, viewport.height);
  ctx.clip();
  for (const field of panel.querySelectorAll<HTMLInputElement | HTMLTextAreaElement>("textarea, input[type=email]")) {
    const rect = field.getBoundingClientRect();
    const style = getComputedStyle(field);
    const x = rect.left - card.left + parseFloat(style.paddingLeft);
    const y = rect.top - card.top + parseFloat(style.paddingTop);
    const line = parseFloat(style.lineHeight) || 20;
    ctx.save();
    ctx.beginPath();
    const width = rect.width - parseFloat(style.paddingLeft) - parseFloat(style.paddingRight);
    ctx.rect(x, y, width, rect.height - parseFloat(style.paddingTop) - parseFloat(style.paddingBottom));
    ctx.clip();
    ctx.font = `${style.fontSize} ${style.fontFamily}`;
    ctx.fillStyle = style.color;
    ctx.globalAlpha = field.value ? 1 : 0.5;
    ctx.textBaseline = "middle";
    let left = x - field.scrollLeft, top = y + line / 2 - field.scrollTop;
    for (const char of field.value || field.placeholder) {
      const advance = ctx.measureText(char).width;
      if (char === "\n" || left + advance > x + width) {
        left = x;
        top += line;
      }
      if (char !== "\n") {
        ctx.fillText(char, left, top);
        left += advance;
      }
    }
    ctx.restore();
  }
  const canvas = document.createElement("canvas");
  canvas.width = sheet.width;
  canvas.height = Math.ceil(card.bottom * scale);
  Object.assign(canvas.style, {
    position: "absolute", left: `${card.left}px`, top: "0",
    width: `${card.width}px`, height: `${card.bottom}px`,
  });
  const output = canvas.getContext("2d")!;
  layer.replaceChildren(canvas);
  return (progress: number) => {
    output.clearRect(0, 0, canvas.width, canvas.height);
    for (let i = 0; i < strips; i++) {
      const frame = stripFrame(card, channel, i, progress, strips);
      const center = card.top + (i + 0.5) * height + frame.y;
      const top = Math.round((center - frame.height * height / 2) * scale);
      const bottom = Math.round((center + frame.height * height / 2) * scale);
      if (bottom <= 0 || bottom === top || !frame.opacity) continue;
      const width = sheet.width * (frame.topWidth + frame.bottomWidth) / 2;
      output.globalAlpha = frame.opacity;
      output.drawImage(sheet, 0, i * height * scale, sheet.width, height * scale,
        (sheet.width - width) / 2 + frame.x * scale, top, width, bottom - top);
    }
  };
}
