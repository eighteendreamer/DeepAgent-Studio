import { useLayoutEffect, useRef } from "react";
import gsap from "gsap";
import { continuousRadius } from "../../theme/continuousCorners";
import { INTERACTION_PREFERENCES_CHANGED, prefersReducedMotion } from "./springMotion";
import { editAxis, editDuration, messageEase, mix, smoothStep } from "./messageMotion";

// Figma 04.08 positions the action row 3 px below the resting bubble.
const USER_ACTION_GAP = 3;

/** The slot owns document flow. The shell can stretch past it without
 * scaling text, moving the action hit targets or bouncing the next reply. */
export function useMessageEditMotion(open: boolean, draft: string) {
  const slotRef = useRef<HTMLDivElement>(null);
  const shellRef = useRef<HTMLDivElement>(null);
  const compactRef = useRef<HTMLDivElement>(null);
  const editorRef = useRef<HTMLDivElement>(null);
  const textareaRef = useRef<HTMLTextAreaElement>(null);
  const actionsRef = useRef<HTMLDivElement>(null);
  const editButtonRef = useRef<HTMLButtonElement>(null);
  const initialized = useRef(false);
  const previousOpen = useRef(false);
  const resizeRef = useRef<() => void>(undefined);

  useLayoutEffect(() => {
    const slot = slotRef.current, shell = shellRef.current, compact = compactRef.current;
    const editor = editorRef.current, textarea = textareaRef.current, actions = actionsRef.current;
    if (!slot || !shell || !compact || !editor || !textarea || !actions) return;
    const first = !initialized.current, entering = open && !previousOpen.current;
    const leaving = !open && previousOpen.current;
    initialized.current = true;
    previousOpen.current = open;
    let disposed = false;
    let timeline: gsap.core.Timeline | undefined;
    let lastWidth = slot.clientWidth;
    const dimensions = () => {
      const availableWidth = slot.clientWidth;
      compact.style.maxWidth = `${availableWidth * 0.8}px`;
      const height = compact.offsetHeight;
      const closed = {
        width: compact.offsetWidth, height,
        flow: height + actions.offsetHeight + (height ? USER_ACTION_GAP : 0),
      };
      const width = Math.min(availableWidth, Math.max(Math.min(320, availableWidth), availableWidth * 0.65));
      // The closed face needs only its bubble dimensions. Preparing the hidden
      // editor here would force additional layouts on every new message.
      if (!open) return { closed, width, height: 0, flow: 0 };
      editor.style.width = `${width}px`;
      if (!textarea.classList?.contains("composer-textarea")) {
        textarea.style.height = "auto";
        textarea.style.height = `${Math.min(144, Math.max(48, Math.ceil(textarea.scrollHeight)))}px`;
      }
      const editorHeight = editor.offsetHeight;
      return { closed, width, height: editorHeight, flow: editorHeight + 8 };
    };
    let size = dimensions();
    compact.inert = open;
    editor.inert = !open;
    const controls = open ? editor.querySelector<HTMLElement>("[data-edit-action]")?.parentElement : null;
    let returnFocus = leaving;
    const rest = () => {
      if (disposed) return;
      const target = open ? size : size.closed;
      gsap.set(shell, { width: target.width, height: target.height, borderRadius: continuousRadius(open ? 20 : 18) });
      gsap.set(slot, { height: target.flow });
      // Paint the translucent tint once. Send flights read and hide the resting bubble.
      shell.style.backgroundColor = open ? "" : "transparent";
      Object.assign(compact.style, { left: "", backgroundColor: "", opacity: open ? "0" : "1" });
      Object.assign(editor.style, { left: "", opacity: open ? "1" : "0" });
      if (controls) Object.assign(controls.style, { transform: "", opacity: "", pointerEvents: "" });
      actions.inert = open;
      shell.dataset.editAnimating = "false";
      shell.dataset.editProgress = open ? "1" : "0";
      if (returnFocus) {
        returnFocus = false;
        editButtonRef.current?.focus({ preventScroll: true });
      }
    };

    let resizeDuringOpen: ((height: number) => void) | undefined;
    const play = () => {
      const fromWidth = parseFloat(shell.style.width), fromHeight = parseFloat(shell.style.height);
      const fromFlow = parseFloat(slot.style.height);
      const start = Number(shell.dataset.editProgress ?? (open ? 0 : 1));
      const duration = open ? editDuration.open : editDuration.close * Math.max(.4, Math.sqrt(start));
      const lead = Math.min(8, Math.abs(size.width - fromWidth) * .018, Math.max(0, lastWidth - size.width));
      const drop = Math.min(3, Math.abs(size.height - fromHeight) * .032);
      const clock = { p: 0 };
      let height = size.height;
      let resize: { at: number; from: number; to: number } | undefined;
      if (open) resizeDuringOpen = next => { resize = { at: clock.p, from: height, to: next }; };

      shell.style.backgroundColor = "";
      compact.style.backgroundColor = "transparent";
      shell.dataset.editAnimating = "true";
      actions.inert = true;
      compact.style.opacity = open ? "0" : "1";
      editor.style.opacity = open ? "1" : "0";
      if (!open) compact.style.left = "0px";

      const paint = () => {
        const p = clock.p;
        if (resize) {
          height = mix(resize.from, resize.to, smoothStep((p - resize.at) / Math.min(.25, 1 - resize.at)));
        }
        const fold = open ? null : { progress: messageEase(p), stretch: 0 };
        const x = fold ?? editAxis(p, .76), y = fold ?? editAxis(p, .81);
        const width = mix(fromWidth, open ? size.width : size.closed.width, x.progress);
        const h = mix(fromHeight, open ? height : size.closed.height, y.progress);
        const amount = mix(start, open ? 1 : 0, y.progress);
        const extraX = lead * x.progress * x.stretch;
        const extraY = drop * y.progress * y.stretch;
        shell.dataset.editProgress = String(amount);
        slot.style.height = mix(fromFlow, open ? height + 8 : size.closed.flow, y.progress) + "px";
        Object.assign(shell.style, {
          width: width + extraX + "px", height: h + extraY + "px",
          borderRadius: continuousRadius(mix(18, 20, amount)) + "px",
        });
        if (open) {
          editor.style.left = extraX + "px";
          if (controls) {
            const remaining = size.height - h;
            controls.style.transform = `translate3d(${width - size.width}px,${-remaining}px,0)`;
            controls.style.opacity = String(1 - smoothStep((remaining - 12) / 28));
            controls.style.pointerEvents = remaining < 10 ? "" : "none";
          }
        }
      };
      paint();
      timeline = gsap.timeline({ onComplete: () => { resizeDuringOpen = undefined; rest(); } });
      timeline.to(clock, { p: 1, ease: "none", duration, onUpdate: paint });
    };

    if (first || (!entering && !leaving) || prefersReducedMotion()) rest();
    else play();
    if (entering) {
      textarea.focus({ preventScroll: true });
      textarea.setSelectionRange(textarea.value.length, textarea.value.length);
    }
    const resize = () => {
      const next = dimensions();
      const widthChanged = Math.abs(next.width - size.width) >= .5;
      if (open && !widthChanged && next.height === size.height) return;
      size = next;
      if (resizeDuringOpen && !widthChanged) {
        resizeDuringOpen(next.height);
        return;
      }
      timeline?.kill();
      resizeDuringOpen = undefined;
      rest();
    };
    resizeRef.current = resize;
    // Text expansion changes the resting face without changing the slot width.
    const observer = new ResizeObserver(() => {
      if (slot.clientWidth !== lastWidth) { lastWidth = slot.clientWidth; resize(); }
      else if (open && editor.offsetHeight !== size.height) resize();
      else if (!open && shell.dataset.editAnimating !== "true"
        && (compact.offsetWidth !== size.closed.width || compact.offsetHeight !== size.closed.height)) resize();
    });
    observer.observe(slot);
    observer.observe(compact);
    if (open) observer.observe(editor);
    const media = window.matchMedia("(prefers-reduced-motion: reduce)");
    const onMotionChange = () => {
      if (prefersReducedMotion() && shell.dataset.editAnimating === "true") timeline?.progress(1);
    };
    if (timeline) {
      window.addEventListener(INTERACTION_PREFERENCES_CHANGED, onMotionChange);
      media.addEventListener("change", onMotionChange);
    }
    // Only edit-state transitions own this animation. Streaming replaces user
    // projections; ResizeObserver handles actual resting-content size changes.
    return () => {
      disposed = true; observer.disconnect(); timeline?.kill();
      window.removeEventListener(INTERACTION_PREFERENCES_CHANGED, onMotionChange);
      media.removeEventListener("change", onMotionChange);
      resizeRef.current = undefined;
    };
  }, [open]);

  useLayoutEffect(() => {
    // A cancel also restores the draft. Resizing the closed face here would
    // snap it to its target before the return animation can run.
    if (open) resizeRef.current?.();
  }, [draft]);

  return { slotRef, shellRef, compactRef, editorRef, textareaRef, actionsRef, editButtonRef };
}
