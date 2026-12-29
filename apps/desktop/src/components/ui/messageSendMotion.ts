import { playMessageSendFlight, type SendBox, type SendFlight } from "./messageSendFlight";
import { motionColor, prefersReducedMotion } from "./springMotion";

type PendingSend = {
  text: string;
  id: string | null;
  taken: boolean;
  nextFrame: string | null;
  source: DOMRect;
  composer: HTMLElement;
  root: HTMLDivElement;
  carrier: HTMLDivElement;
  timeout: number;
  pendingFrame?: number;
  flight?: SendFlight;
  reveal?: () => void;
};

/** Visual state only; message identity comes from App's existing seeded turn.
 * Never matches a history bubble by its text or changes the send/run protocol. */
export class MessageSendMotion {
  private current: PendingSend | null = null;
  private targets = new Map<string, HTMLElement>();
  private frame: string | null = null;

  setFrame(frame: string) {
    if (this.frame === frame) return;
    this.frame = frame;
    if (this.current && this.current.nextFrame !== frame) this.finish();
  }

  prepare(editor: HTMLTextAreaElement, mirror: HTMLElement, composer: HTMLElement, text: string) {
    this.finish();
    if (prefersReducedMotion() || !text.trim()) return;
    const source = editor.getBoundingClientRect();
    if (!source.width || !source.height) return;
    const style = getComputedStyle(mirror);
    const root = document.createElement("div");
    root.className = "message-send-flight-root";
    root.setAttribute("aria-hidden", "true");
    root.inert = true;
    const carrier = document.createElement("div");
    carrier.className = "message-send-carrier";
    Object.assign(carrier.style, {
      left: "0px", top: "0px", width: `${source.width}px`, height: `${source.height}px`,
      transform: `translate(${source.left}px, ${source.top}px)`, padding: "0px",
      fontFamily: style.fontFamily, fontSize: style.fontSize, lineHeight: style.lineHeight,
      fontWeight: style.fontWeight, letterSpacing: style.letterSpacing, color: style.color,
    });
    const content = mirror.cloneNode(true) as HTMLElement;
    content.removeAttribute("id");
    content.querySelectorAll(".composer-mirror-caret").forEach(node => node.remove());
    Object.assign(content.style, { position: "relative", inset: "auto", maxHeight: "none",
      minHeight: "0", height: "auto", overflow: "visible" });
    content.style.transform = `translateY(${-editor.scrollTop}px)`;
    carrier.append(content); root.append(carrier); document.body.append(root);
    const record: PendingSend = { text: text.trim(), id: null, taken: false, nextFrame: this.frame, source, composer, root, carrier,
      timeout: window.setTimeout(() => { if (this.current === record) this.finish(); }, 1800) };
    this.current = record;
  }

  /** Consume synchronously before App awaits preflight, then bind the actual id. */
  take(text: string) {
    const record = this.current;
    if (!record || record.taken || record.text !== text.trim()) return null;
    record.taken = true;
    return { cancel: () => {
      if (this.current === record) this.finish();
    }, bind: (id: string, nextFrame = this.frame) => {
      if (this.current !== record) return;
      record.id = id;
      record.nextFrame = nextFrame;
      // A cold, lazy-loaded ChatView may take longer than preflight. Keep the
      // source until that exact bubble mounts, without delaying the actual run.
      window.clearTimeout(record.timeout);
      record.timeout = window.setTimeout(() => { if (this.current === record) this.finish(); }, 5000);
      const target = this.targets.get(id);
      if (target) this.attach(record, id, target);
    } };
  }

  register(id: string, target: HTMLElement) {
    this.targets.set(id, target);
    const record = this.current;
    if (record?.id === id) this.attach(record, id, target);
    return () => {
      if (this.targets.get(id) !== target) return;
      this.targets.delete(id);
      // React can replace a ref within the same commit. The next paint checks
      // the current row by id and ends the flight if it really disappeared.
    };
  }

  private attach(record: PendingSend, id: string, target: HTMLElement) {
    this.hideTarget(record, target);
    if (record.flight || record.pendingFrame !== undefined) return;
    // A ref fires before the bubble measures its resting height and line clamp.
    record.pendingFrame = requestAnimationFrame(() => {
      record.pendingFrame = undefined;
      if (this.current !== record) return;
      const target = this.targets.get(id);
      if (target) this.start(record, id, target);
      else this.finish();
    });
  }

  private hideTarget(record: PendingSend, target: HTMLElement) {
    record.reveal?.();
    const previouslyHidden = target.hasAttribute("data-message-send-hidden");
    record.reveal = () => { if (!previouslyHidden) target.removeAttribute("data-message-send-hidden"); };
    target.setAttribute("data-message-send-hidden", "");
  }

  finish = () => {
    const record = this.current;
    if (!record) return;
    this.current = null;
    window.clearTimeout(record.timeout);
    if (record.pendingFrame !== undefined) cancelAnimationFrame(record.pendingFrame);
    record.flight?.cancel();
    record.reveal?.();
    record.root.remove();
    window.removeEventListener("resize", this.finish);
  };

  private start(record: PendingSend, id: string, target: HTMLElement) {
    const end = target.getBoundingClientRect();
    if (!end.width || !end.height || end.bottom < 0 || end.top > window.innerHeight || prefersReducedMotion()) {
      this.finish(); return;
    }
    const style = getComputedStyle(target);
    const paddingX = parseFloat(style.paddingLeft), paddingY = parseFloat(style.paddingTop);
    record.carrier.replaceChildren(...Array.from(target.cloneNode(true).childNodes));
    Object.assign(record.carrier.style, {
      padding: style.padding, fontFamily: style.fontFamily, fontWeight: style.fontWeight,
      letterSpacing: style.letterSpacing, color: style.color, cornerShape: style.getPropertyValue("corner-shape"),
    });
    // Inline content retains its actual chips; attachments remain in their
    // existing message attachment row, including attachment-only submissions.
    const start: SendBox = { x: record.source.left-paddingX, y: record.source.top-paddingY,
      width: record.source.width+paddingX*2, height: Math.max(40, Math.min(record.source.height+paddingY*2, end.height)) };
    window.clearTimeout(record.timeout);
    window.addEventListener("resize", this.finish);
    record.flight = playMessageSendFlight({ carrier: record.carrier, composer: record.composer, start,
      getEnd: () => {
        const live = this.targets.get(id);
        if (!live?.isConnected) return null;
        const rect = live.getBoundingClientRect();
        const scroll = live.closest<HTMLElement>("[data-chat-scroll]");
        const viewport = scroll?.getBoundingClientRect();
        if (viewport && (rect.bottom < viewport.top || rect.top > viewport.bottom)) return null;
        return { x: rect.left, y: rect.top, width: rect.width, height: rect.height };
      },
      appearance: { end: {
        fontSize: parseFloat(style.fontSize), lineHeight: parseFloat(style.lineHeight),
        background: motionColor(style.backgroundColor),
        radii: [style.borderTopLeftRadius, style.borderTopRightRadius, style.borderBottomRightRadius, style.borderBottomLeftRadius].map(value => parseFloat(value)),
      } }, onFinish: () => { if (this.current === record) this.finish(); },
    });
  }
}
