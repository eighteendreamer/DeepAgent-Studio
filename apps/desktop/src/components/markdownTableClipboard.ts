// Clipboard destinations do not have this app's CSS. Export only table content
// and resolved presentation properties, never class names or executable markup.
const STYLE_PROPERTIES = [
  "font-family", "font-size", "font-weight", "font-style", "line-height", "color",
  "background-color", "text-align", "text-decoration", "vertical-align",
  "padding-top", "padding-right", "padding-bottom", "padding-left",
  ...["top", "right", "bottom", "left"].flatMap(side => ["width", "style", "color"].map(part => `border-${side}-${part}`)),
  "border-collapse", "border-spacing",
];
const TABLE_TAGS = new Set(["TABLE", "THEAD", "TBODY", "TFOOT", "TR", "TH", "TD", "CAPTION", "COLGROUP", "COL",
  "STRONG", "B", "EM", "I", "S", "DEL", "U", "CODE", "PRE", "SPAN", "P", "BR", "A", "SUP", "SUB"]);

export function tableClipboardContent(table: HTMLTableElement): { html: string; text: string } {
  const doc = table.ownerDocument;
  const view = doc.defaultView;
  if (!view) throw new Error("表格尚未就绪");
  // Office and other rich-text editors may not understand CSS Color 4 emitted
  // by modern WebViews. Resolve those colors to portable sRGB values once.
  const colorCache = new Map<string, string>();
  const canvas = doc.createElement("canvas");
  canvas.width = canvas.height = 1;
  const context = canvas.getContext("2d", { willReadFrequently: true });
  const portableColor = (color: string): string => {
    if (!context || /^(rgba?\(|transparent$)/.test(color)) return color;
    const cached = colorCache.get(color);
    if (cached) return cached;
    context.clearRect(0, 0, 1, 1);
    context.fillStyle = color;
    context.fillRect(0, 0, 1, 1);
    const [r, g, b, a] = context.getImageData(0, 0, 1, 1).data;
    const resolved = `rgba(${r}, ${g}, ${b}, ${a / 255})`;
    colorCache.set(color, resolved);
    return resolved;
  };
  const clone = (node: Node): Node => {
    if (node.nodeType === Node.TEXT_NODE) return doc.createTextNode(node.textContent ?? "");
    if (!(node instanceof HTMLElement) || !TABLE_TAGS.has(node.tagName)) {
      return doc.createTextNode(node instanceof HTMLElement && ["SCRIPT", "STYLE"].includes(node.tagName) ? "" : node.textContent ?? "");
    }
    const copy = doc.createElement(node.tagName.toLowerCase());
    const computed = view.getComputedStyle(node);
    for (const property of STYLE_PROPERTIES) {
      const value = computed.getPropertyValue(property);
      copy.style.setProperty(property, property.endsWith("color") ? portableColor(value) : value);
    }
    for (const attr of ["colspan", "rowspan", "scope"]) {
      if (node.hasAttribute(attr)) copy.setAttribute(attr, node.getAttribute(attr)!);
    }
    if (node instanceof HTMLAnchorElement && /^(https?:|mailto:)/i.test(node.href)) copy.setAttribute("href", node.href);
    for (const child of node.childNodes) copy.appendChild(clone(child));
    return copy;
  };
  const copy = clone(table) as HTMLTableElement;
  // Resolve the inherited table background instead of exporting transparency.
  let surface: HTMLElement | null = table;
  while (surface) {
    const background = view.getComputedStyle(surface).backgroundColor;
    if (background !== "rgba(0, 0, 0, 0)" && background !== "transparent") {
      copy.style.backgroundColor = portableColor(background);
      break;
    }
    surface = surface.parentElement;
  }
  copy.style.width = "100%";
  const text = Array.from(table.rows, row => Array.from(row.cells, cell =>
    cell.innerText.replace(/\t/g, " ").replace(/\r?\n/g, " ").trim()).join("\t")).join("\n");
  return { html: copy.outerHTML, text };
}
