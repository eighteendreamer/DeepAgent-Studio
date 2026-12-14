import { useLayoutEffect, useRef, useState, type PointerEvent } from "react";
import { useTranslation } from "react-i18next";
import { invoke } from "@tauri-apps/api/core";
import { Plus, Scan, ScanLine, X } from "lucide-react";
import { Button } from "../shadcn/button";

interface Props {
  capture: { image: string; stamp: string };
  tabId: string;
  sessionId: string;
  selectionOnly: boolean;
  onClose: () => void;
  onError: (message: string) => void;
}

type Point = { x: number; y: number };
type Region = { left: number; top: number; right: number; bottom: number };
type Drag = { pointer: number; start: Point; previous: Region | null; move: boolean };
const full: Region = { left: 0, top: 0, right: 1, bottom: 1 };
const clamp = (n: number, min = 0, max = 1) => Math.max(min, Math.min(max, n));

// Keep the editor in the browser panel, including when the panel is resized.
function positionEditor(stage: HTMLElement, selection: HTMLElement, editor: HTMLElement) {
  const parent = stage.getBoundingClientRect();
  const box = selection.getBoundingClientRect();
  const { width, height } = editor.getBoundingClientRect();
  const gap = 14, edge = 10;
  const cx = (box.left + box.right) / 2 - parent.left;
  const cy = (box.top + box.bottom) / 2 - parent.top;
  let top = clamp(cy - height / 2, edge, parent.height - height - edge);
  let left = clamp(cx - width / 2, edge, parent.width - width - edge);
  let side: "below" | "above" | "left" | "right" | "inside" = "inside";
  if (parent.bottom - box.bottom >= height + gap + edge) {
    side = "below";
    top = box.bottom - parent.top + gap;
  } else if (box.top - parent.top >= height + gap + edge) {
    side = "above";
    top = box.top - parent.top - height - gap;
  } else if (parent.right - box.right >= width + gap + edge) {
    side = "right";
    left = box.right - parent.left + gap;
  } else if (box.left - parent.left >= width + gap + edge) {
    side = "left";
    left = box.left - parent.left - width - gap;
  } else {
    // A full viewport selection has no outside edge to attach to.
    top = parent.height - height - edge;
  }
  editor.style.left = left + "px";
  editor.style.top = top + "px";
  const x = clamp(cx - left, 20, width - 20) + "px";
  const y = clamp(cy - top, 20, height - 20) + "px";
  const [tipX, tipY, angle] = {
    below: [x, "-1px", "45deg"], above: [x, "100%", "225deg"],
    left: ["100%", y, "135deg"], right: ["-1px", y, "-45deg"],
    inside: ["50%", "50%", "0deg"],
  }[side];
  editor.style.setProperty("--tip-x", tipX);
  editor.style.setProperty("--tip-y", tipY);
  editor.style.setProperty("--tip-angle", angle);
  editor.dataset.side = side;
}

function regionAt({ start, previous, move }: Drag, point: Point): Region {
  if (move && previous) {
    const dx = clamp(point.x - start.x, -previous.left, 1 - previous.right);
    const dy = clamp(point.y - start.y, -previous.top, 1 - previous.bottom);
    return {
      left: previous.left + dx, right: previous.right + dx,
      top: previous.top + dy, bottom: previous.bottom + dy,
    };
  }
  return {
    left: Math.min(start.x, point.x), right: Math.max(start.x, point.x),
    top: Math.min(start.y, point.y), bottom: Math.max(start.y, point.y),
  };
}

async function crop(image: HTMLImageElement, region: Region) {
  const canvas = document.createElement("canvas");
  // Use only source pixels fully inside the selection, never the overlay or comment.
  const left = Math.ceil(image.naturalWidth * region.left);
  const top = Math.ceil(image.naturalHeight * region.top);
  canvas.width = Math.max(0, Math.floor(image.naturalWidth * region.right) - left);
  canvas.height = Math.max(0, Math.floor(image.naturalHeight * region.bottom) - top);
  const context = canvas.getContext("2d");
  if (!context || !canvas.width || !canvas.height) return null;
  context.drawImage(image, left, top, canvas.width, canvas.height, 0, 0, canvas.width, canvas.height);
  return new Promise<Blob | null>(resolve => canvas.toBlob(resolve, "image/png"));
}

export function BrowserAnnotation({ capture, tabId, sessionId, selectionOnly, onClose, onError }: Props) {
  const { t } = useTranslation();
  const stage = useRef<HTMLDivElement>(null);
  const picture = useRef<HTMLImageElement>(null);
  const outline = useRef<HTMLDivElement>(null);
  const editor = useRef<HTMLDivElement>(null);
  const input = useRef<HTMLTextAreaElement>(null);
  const [ratio, setRatio] = useState(0);
  const [region, setRegion] = useState<Region | null>(null);
  const [drag, setDrag] = useState<Drag | null>(null);
  const [note, setNote] = useState("");
  const [busy, setBusy] = useState(false);
  const editing = !!region && !drag;

  useLayoutEffect(() => {
    if (!editing) {
      stage.current?.focus({ preventScroll: true });
      return;
    }
    const panel = stage.current!, rect = outline.current!, bubble = editor.current!;
    const update = () => positionEditor(panel, rect, bubble);
    update();
    const observer = new ResizeObserver(update);
    for (const target of [panel, rect, bubble]) observer.observe(target);
    input.current?.focus({ preventScroll: true });
    return () => observer.disconnect();
  }, [editing]);

  function point(event: PointerEvent<HTMLDivElement>) {
    const bounds = event.currentTarget.getBoundingClientRect();
    return {
      x: clamp((event.clientX - bounds.left) / bounds.width),
      y: clamp((event.clientY - bounds.top) / bounds.height),
    };
  }

  function startDrag(event: PointerEvent<HTMLDivElement>) {
    if (busy || !ratio || drag || !event.isPrimary || event.button !== 0) return;
    event.preventDefault();
    const target = event.target as HTMLElement;
    const corner = target.dataset.corner;
    const move = target === outline.current;
    const start = corner && region ? {
      x: corner.endsWith("w") ? region.right : region.left,
      y: corner.startsWith("n") ? region.bottom : region.top,
    } : point(event);
    event.currentTarget.setPointerCapture(event.pointerId);
    setDrag({ pointer: event.pointerId, start, previous: region, move });
    if (!move && !corner) setRegion(null);
  }

  function endDrag(event: PointerEvent<HTMLDivElement>) {
    if (!drag || event.pointerId !== drag.pointer) return;
    const next = regionAt(drag, point(event));
    const { width, height } = event.currentTarget.getBoundingClientRect();
    const valid = (next.right - next.left) * width >= 8 && (next.bottom - next.top) * height >= 8;
    setRegion(valid ? next : drag.previous);
    setDrag(null);
  }

  async function attach() {
    const image = picture.current;
    if (!image || !region || drag || busy) return;
    setBusy(true);
    try {
      const blob = await crop(image, region);
      if (!blob) throw new Error(t("settings.browser.cropFailed"));
      await invoke("browser_annotation", { id: tabId, validate: capture.stamp });
      if (picture.current !== image || !image.getClientRects().length) return;
      const file = new File([blob], "annotation.png", { type: "image/png" });
      const event = new CustomEvent("deepagent:annotation", { cancelable: true, detail: { sessionId, file, note } });
      if (window.dispatchEvent(event)) throw new Error(t("settings.browser.noSession"));
      onClose();
    } catch (error) {
      if (picture.current !== image) return;
      onError(String(error));
      onClose();
    } finally {
      setBusy(false);
    }
  }

  return <div className="flex min-h-0 flex-1 flex-col text-text-base"
    onKeyDown={event => {
      if (event.nativeEvent.isComposing || event.key !== "Escape") return;
      event.preventDefault();
      event.stopPropagation();
      if (busy) onClose();
      else if (drag) { setRegion(drag.previous); setDrag(null); }
      else if (region) setRegion(null);
      else onClose();
    }}>
    <div className="flex h-[51px] shrink-0 items-center gap-2 border-b border-border-theme px-3">
      <ScanLine size={17} className="shrink-0 text-blue-500" />
      <span className="min-w-0 flex-1 truncate text-[13px] font-medium">
        {t(editing ? "settings.browser.annotate" : "settings.browser.selection")}
      </span>
      {editing ? <Button variant="ghost" size="sm" disabled={busy} onClick={() => setRegion(null)}>
        {t("settings.browser.reselect")}
      </Button> : !selectionOnly && !drag && <Button variant="ghost" size="sm" disabled={!ratio} onClick={() => setRegion(full)}>
        <Scan size={15} />{t("settings.browser.viewport")}
      </Button>}
      <Button variant="ghost" size="icon" className="size-7 rounded-full" onClick={onClose}
        title={t("settings.browser.cancel")} aria-label={t("settings.browser.cancel")}><X size={17} /></Button>
    </div>
    <div ref={stage} tabIndex={-1} data-annotation-stage=""
      className="relative flex min-h-0 flex-1 items-center justify-center overflow-hidden bg-ui-tint outline-none [container-type:size]">
      <div className="relative cursor-crosshair touch-none select-none overflow-hidden"
        style={ratio ? { aspectRatio: ratio, width: "min(100%, " + ratio * 100 + "cqh)" } : undefined}
        onPointerDown={startDrag}
        onPointerMove={event => {
          if (drag && drag.pointer === event.pointerId) setRegion(regionAt(drag, point(event)));
        }}
        onPointerUp={endDrag}
        onLostPointerCapture={event => {
          if (drag?.pointer === event.pointerId) { setRegion(drag.previous); setDrag(null); }
        }}>
        <img ref={picture} alt={t("settings.browser.annotate")} draggable={false}
          className="pointer-events-none block h-full w-full"
          onLoad={({ currentTarget }) => setRatio(currentTarget.naturalWidth / currentTarget.naturalHeight)}
          src={"data:image/png;base64," + capture.image} />
        {region && <div ref={outline} data-annotation-region=""
          className="absolute cursor-move rounded-[3px] border-2 border-blue-500 shadow-[0_0_0_1px_#ffffffaa,0_0_0_9999px_rgba(8,15,30,0.42)]"
          style={{
            left: region.left * 100 + "%", top: region.top * 100 + "%",
            width: (region.right - region.left) * 100 + "%", height: (region.bottom - region.top) * 100 + "%",
          }}>
          {Object.entries({
            nw: "-left-2 -top-2 cursor-nwse-resize", ne: "-right-2 -top-2 cursor-nesw-resize",
            sw: "-left-2 -bottom-2 cursor-nesw-resize", se: "-right-2 -bottom-2 cursor-nwse-resize",
          }).map(([corner, position]) => <span key={corner} data-corner={corner}
            className={"absolute grid size-4 place-items-center " + position}>
            <span className="pointer-events-none size-2.5 rounded-full border-2 border-blue-500 bg-white" />
          </span>)}
        </div>}
      </div>

      {editing && <div ref={editor} role="group" aria-label={t("settings.browser.note")}
        className="group absolute w-[min(284px,calc(100%-20px))] max-h-[calc(100%-20px)] rounded-2xl border border-border-theme bg-elevated-bg shadow-[0_8px_30px_rgba(0,0,0,0.18),0_2px_6px_rgba(0,0,0,0.08)]">
        <div aria-hidden="true" className="pointer-events-none absolute size-3 border-l border-t border-border-theme bg-elevated-bg group-data-[side=inside]:hidden"
          style={{ left: "var(--tip-x)", top: "var(--tip-y)", transform: "translate(-50%, -50%) rotate(var(--tip-angle))" }} />
        <div className="relative max-h-[calc(100cqh-22px)] overflow-y-auto p-2.5">
          <textarea ref={input} rows={2} readOnly={busy}
            className="block max-h-28 min-h-7 w-full resize-none border-none bg-transparent px-1 py-1 text-[14px] leading-5 text-text-base outline-none [field-sizing:content] placeholder:text-text-secondary"
            placeholder={t("settings.browser.note")} aria-label={t("settings.browser.note")}
            value={note} onChange={event => setNote(event.target.value)}
            onKeyDown={event => {
              if (event.nativeEvent.isComposing || event.key !== "Enter" || !(event.ctrlKey || event.metaKey)) return;
              event.preventDefault();
              event.stopPropagation();
              if (!event.repeat) void attach();
            }} />
          <div className="mt-2 flex items-center justify-between gap-1">
            <kbd className="truncate pl-1 font-sans text-[11px] text-text-secondary">
              {/Mac/.test(navigator.platform) ? "⌘ Enter" : "Ctrl + Enter"}
            </kbd>
            <Button size="sm" className="h-7 gap-1 rounded-full bg-blue-600 px-3 text-white" disabled={busy}
              onClick={() => void attach()}><Plus size={14} />{t("settings.browser.attach")}</Button>
          </div>
        </div>
      </div>}
    </div>
  </div>;
}
