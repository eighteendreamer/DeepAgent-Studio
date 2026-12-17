const strips = 40;
const compression = 0.35;
const clamp = (n: number) => Math.min(1, Math.max(0, n));

export function stripFrame(card: DOMRect, channel: DOMRect, index: number, progress: number) {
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
  const height = card.height / strips;
  const template = panel.cloneNode(true) as HTMLElement;
  template.removeAttribute("data-feedback-dialog");
  template.removeAttribute("role");
  template.removeAttribute("aria-modal");
  template.removeAttribute("id");
  template.querySelectorAll("[id]").forEach(el => el.removeAttribute("id"));
  template.querySelectorAll("[data-diagnostic-raw] pre").forEach(el => {
    // Avoid laying out a multi-megabyte diagnostic report in every strip.
    if (el.textContent && el.textContent.length > 2048) el.textContent = el.textContent.slice(0, 2048);
  });
  const scrollers = "form, textarea, [data-diagnostic-preview]";
  const offsets = Array.from(panel.querySelectorAll(scrollers), el => el.scrollTop);
  Object.assign(template.style, {
    position: "absolute", left: "0",
    width: `${card.width}px`, height: `${card.height}px`, boxShadow: "none",
    transform: "none",
  });
  const pieces = Array.from({ length: strips }, (_, i) => {
    const el = document.createElement("div");
    const copy = template.cloneNode(true) as HTMLElement;
    const offset = i * height - 0.5;
    Object.assign(el.style, {
      position: "absolute", overflow: "hidden", willChange: "transform, opacity",
      left: `${card.left}px`, top: `${card.top + offset}px`,
      width: `${card.width}px`, height: `${height + 1}px`,
    });
    copy.style.top = `${-offset}px`;
    el.append(copy);
    return el;
  });
  layer.replaceChildren(...pieces);
  for (const el of pieces) {
    el.querySelectorAll(scrollers).forEach((node, i) => { node.scrollTop = offsets[i]; });
  }
  return (progress: number) => {
    pieces.forEach((el, i) => {
      const frame = stripFrame(card, channel, i, progress);
      // A projective transform maps the two horizontal edges to their respective
      // widths. Neighbouring strips share an edge even in the steepest taper.
      const a = Math.max(frame.topWidth, 0.01);
      const b = Math.max(frame.bottomWidth, 0.01);
      const sx = 2 * a * b / (a + b);
      const perspective = 2 * (a - b) / ((a + b) * height);
      const offset = frame.height * perspective * height ** 2 / 4;
      el.style.transform = `translate(${frame.x}px,${frame.y}px) matrix3d(${sx},0,0,0,0,${frame.height},0,${perspective},0,0,1,0,0,${offset},0,1)`;
      el.style.opacity = String(frame.opacity);
    });
  };
}
