import { useLayoutEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { LoaderCircle } from "lucide-react";
import { useTranslation } from "react-i18next";
import gsap from "gsap";
import { prefersReducedMotion } from "../ui/springMotion";
import { paperStrips } from "./paperStrips";
import styles from "./FeedbackTransfer.module.css";

type Outcome = { id?: string; error?: string; copied?: boolean };
export type Transfer = {
  panel: HTMLElement;
  pending: Promise<Outcome>;
  release: () => void;
  finish: (result: Outcome) => void;
};

export function TransferChannel({ transfer }: { transfer: Transfer }) {
  const { t } = useTranslation();
  const channel = useRef<HTMLDivElement>(null);
  const paper = useRef<HTMLDivElement>(null);
  const [waiting, setWaiting] = useState(false);

  useLayoutEffect(() => {
    const { panel, pending, release, finish } = transfer;
    const cone = channel.current!;
    const layer = paper.current!;
    const animation = gsap.timeline({ paused: true });
    let disposed = false;
    let skipped = false;
    const timer = window.setTimeout(() => setWaiting(true), 850);
    const skip = () => {
      if (disposed || skipped) return;
      skipped = true;
      animation.kill();
      layer.replaceChildren();
      release();
      cone.hidden = true;
      void pending.then(result => {
        if (disposed) return;
        finish(result);
      });
    };
    const start = () => {
      if (prefersReducedMotion() || document.hidden || !panel.isConnected) return skip();
      // Keep the opening above tall dialogs, including an expanded diagnostic preview.
      const mouth = Math.min(80, Math.max(24, panel.getBoundingClientRect().top - 6));
      cone.style.top = `${mouth - cone.offsetWidth * 130 / 420}px`;
      const progress = { value: 0 };
      let render: (p: number) => void;
      const draw = () => render(progress.value);
      const absorb = () => {
        try {
          cone.dataset.busy = "true";
          render = paperStrips(panel, layer, cone.getBoundingClientRect());
          draw();
          release();
        } catch {
          skip();
        }
      };
      const settle = (result: Outcome) => {
        if (disposed || skipped) return;
        clearTimeout(timer);
        setWaiting(false);
        delete cone.dataset.busy;
        if (!result.id) {
          animation.to(progress, { value: 0, duration: 0.38, ease: "none", onUpdate: draw });
        }
        animation
          .to(cone, { opacity: 0, scaleY: 0, duration: 0.12, ease: "power1.in" }, result.id ? ">" : ">-0.12")
          .call(() => finish(result))
          .play();
      };
      animation
        .fromTo(cone, { opacity: 0, scaleY: 0 }, { opacity: 1, scaleY: 1, duration: 0.14, ease: "power3.out" })
        .call(absorb)
        .to(progress, { value: 1, duration: 0.55, ease: "none", onUpdate: draw })
        .call(() => {
          animation.pause();
          void pending.then(settle);
        })
        .play();
    };
    start();
    window.addEventListener("resize", skip);
    document.addEventListener("visibilitychange", skip);
    return () => {
      disposed = true;
      window.removeEventListener("resize", skip);
      document.removeEventListener("visibilitychange", skip);
      animation.kill();
      clearTimeout(timer);
      layer.replaceChildren();
    };
  }, [transfer]);

  return createPortal(
    <div className={styles.layer} data-feedback-transfer>
      <div ref={paper} aria-hidden="true" inert data-feedback-paper />
      <div ref={channel} className={styles.channel} data-feedback-channel aria-hidden="true">
        <svg viewBox="0 0 420 160">
          <defs>
            <linearGradient id="feedback-cone" x1="0" y1="1" x2="0" y2="0">
              <stop offset="0" stopColor="#5c94ff" stopOpacity=".3" />
              <stop offset="1" stopColor="#5c94ff" stopOpacity=".03" />
            </linearGradient>
            <linearGradient id="feedback-flow" gradientUnits="userSpaceOnUse" x1="0" y1="130" x2="0" y2="0" spreadMethod="repeat">
              <stop offset="0" stopColor="white" stopOpacity="0" />
              <stop offset=".5" stopColor="white" stopOpacity=".45" />
              <stop offset="1" stopColor="white" stopOpacity="0" />
              <animateTransform attributeName="gradientTransform" type="translate" from="0 0" to="0 -130" dur="1.2s" repeatCount="indefinite" />
            </linearGradient>
            <radialGradient id="feedback-mouth">
              <stop offset="0" stopColor="#cfe0ff" stopOpacity=".9" />
              <stop offset="1" stopColor="#5c94ff" stopOpacity=".35" />
            </radialGradient>
            <clipPath id="feedback-clip"><path d="M210 0 L10 130 A200 20 0 0 0 410 130 Z" /></clipPath>
          </defs>
          <g clipPath="url(#feedback-clip)">
            <rect width="420" height="160" fill="url(#feedback-cone)" />
            <rect width="420" height="160" fill="url(#feedback-flow)" />
          </g>
          <path d="M210 0 L10 130 M210 0 L410 130" stroke="#5c94ff" strokeOpacity=".35" strokeWidth="1.2" fill="none" />
          <ellipse cx="210" cy="130" rx="200" ry="20" fill="url(#feedback-mouth)" stroke="#5c94ff" strokeOpacity=".7" strokeWidth="1.5" />
        </svg>
      </div>
      <div role="status" className={`${styles.notice} ui-overlay bg-elevated-bg text-text-base`} data-waiting={waiting}>
        <LoaderCircle size={15} className="motion-safe:animate-spin" />
        {t("feedback.sending")}
      </div>
    </div>,
    document.body,
  );
}
