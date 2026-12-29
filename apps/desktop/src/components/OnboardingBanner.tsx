import {
  ArrowUp, ArrowUpRight, Check, ChevronDown, ChevronLeft, ChevronRight, FileCode2, FilePenLine,
  FilePlus2, FileSearch, GitBranch, Pause, Play, Plus, ShieldCheck, Terminal,
} from "lucide-react";
import { memo, useState } from "react";
import { useReducedMotion } from "framer-motion";
import { useTranslation } from "react-i18next";
import { openExternalUrl } from "../api";
import { CardStack } from "./arc/card-stack/card-stack";
import { message } from "./message";
import { Button } from "./shadcn/button";
import "./OnboardingBanner.css";

export const ONBOARDING_BANNER_SLIDES = [
  { id: "composer" },
  { id: "map" },
  { id: "history" },
  { id: "approval" },
  { id: "laysoai", image: "/onboarding/layso.png", href: "https://layso.ai/" },
] as const;

type Feature = Exclude<(typeof ONBOARDING_BANNER_SLIDES)[number]["id"], "laysoai">;

const bannerTransition = {
  duration: .38,
  fadeOnly: (slide: (typeof ONBOARDING_BANNER_SLIDES)[number]) => slide.id === "laysoai",
};

// Static examples keep the carousel draggable and never invoke workspace or approval actions.
function FeatureExample({ feature }: { feature: Feature }) {
  const { t } = useTranslation();
  switch (feature) {
    case "composer":
      return (
        <>
          <div className="onboarding-demo-prompt">{t("onboarding.composer.prompt")}</div>
          <div className="onboarding-demo-tools">
            <Plus />
            <GitBranch /> main <ChevronDown />
            <span>DeepSeek <ChevronDown /></span>
            <ArrowUp />
          </div>
        </>
      );
    case "map":
      return (
        <div className="onboarding-demo-map">
          <span><FileCode2 />App.tsx</span>
          <svg viewBox="0 0 80 100" preserveAspectRatio="none" fill="none" stroke="currentColor" strokeWidth="2">
            <path d="M0 50 H22 C47 50 31 1 58 1 H80 M22 50 C47 50 31 99 58 99 H80" />
          </svg>
          <span><FileCode2 />SettingsView.tsx</span>
          <span><FileCode2 />ChatView.tsx</span>
        </div>
      );
    case "history":
      return (
        <ol className="onboarding-demo-history">
          <li><FileSearch />{t("onboarding.history.read")} <code>SettingsView.tsx</code><Check /></li>
          <li><FilePlus2 />{t("onboarding.history.create")} <code>ThemeToggle.tsx</code><Check /></li>
          <li><FilePenLine />{t("onboarding.history.edit")} <code>SettingsView.tsx</code><Check /></li>
        </ol>
      );
    case "approval":
      return (
        <div className="onboarding-demo-approval">
          <div><ShieldCheck />{t("onboarding.approval.request")}</div>
          <div><code><Terminal />pnpm test</code><span>{t("approvalDialog.reject")}</span><span>{t("approvalDialog.approve")}</span></div>
        </div>
      );
  }
}

export const OnboardingBanner = memo(function OnboardingBanner() {
  const { t } = useTranslation();
  const [paused, setPaused] = useState(false);
  const reduced = useReducedMotion();
  const slides = ONBOARDING_BANNER_SLIDES.map(slide => ({
    ...slide, title: slide.id === "laysoai" ? "LaySoAI" : t(`onboarding.${slide.id}.title`),
  }));
  const slideLabel = (index: number) =>
    t("onboarding.slideLabel", { index: index + 1, title: slides[index].title });

  return (
    <CardStack
      items={slides}
      getKey={slide => slide.id}
      getLabel={slide => slide.title}
      label={t("onboarding.features")}
      loop
      autoPlayMs={paused ? 0 : 6000}
      pauseOnHover
      loopTransition={bannerTransition}
      fullBleed
      showStamps={false}
      className="onboarding-banner"
      renderCard={slide => slide.id === "laysoai"
        ? <a className="onboarding-sponsor-link" href={slide.href} target="_blank" rel="noopener noreferrer"
            draggable={false} aria-label={t("onboarding.openSponsor")}
            onClick={event => {
              event.preventDefault();
              void openExternalUrl(slide.href).catch(() => message.error(t("onboarding.keyPageFailed")));
            }}>
            <figure className="onboarding-mist" data-scene={slide.id}>
              <figcaption>
                <strong>{t("onboarding.sponsor.title")}</strong>
                <span>{t("onboarding.sponsor.detail")}</span>
              </figcaption>
              <div className="onboarding-gradient" aria-hidden="true" />
              <div className="onboarding-demo">
                <div className="onboarding-sponsor">
                  <div>
                    <small>{t("onboarding.sponsor.label")}</small>
                    <strong><img src={slide.image} alt={slide.title} draggable={false} />LAYSO AI</strong>
                    <span>layso.ai <ArrowUpRight /></span>
                  </div>
                  <svg viewBox="0 0 80 100" fill="none" stroke="currentColor" strokeWidth="1.5" aria-hidden="true">
                    <path d="M0 50H80 M20 50C50 50 22 9 54 9H80 M20 50C50 50 22 91 54 91H80" />
                  </svg>
                  <div>
                    <span><img src="/onboarding/gpt.png" alt="" />GPT</span>
                    <span><img src="/agent-clis/claude-code.svg" alt="" />Claude</span>
                    <span><img src="/providers/deepseek.svg" alt="" />DeepSeek</span>
                  </div>
                </div>
              </div>
            </figure>
          </a>
        : <figure className="onboarding-mist" data-scene={slide.id}>
            <figcaption>
              <strong>{slide.title}</strong>
              <span>{t(`onboarding.${slide.id}.detail`)}</span>
            </figcaption>
            <div className="onboarding-gradient" aria-hidden="true" />
            <div className="onboarding-demo" aria-hidden="true">
              <FeatureExample feature={slide.id} />
            </div>
          </figure>
      }
      renderControls={({ activeIndex, count, next, prev, goTo }) => (
        <div className="onboarding-banner-controls">
          <Button variant="ghost" size="icon" aria-label={slideLabel((activeIndex + count - 1) % count)} onClick={prev}>
            <ChevronLeft size={16} aria-hidden="true" />
          </Button>
          <div className="onboarding-pagination">
            {slides.map((slide, index) => (
              <button key={slide.id} type="button" aria-label={`${index + 1} / ${count}`}
                aria-current={index === activeIndex ? "true" : undefined} onClick={() => goTo(index)} />
            ))}
          </div>
          <Button variant="ghost" size="icon" aria-label={slideLabel((activeIndex + 1) % count)} onClick={() => next()}>
            <ChevronRight size={16} aria-hidden="true" />
          </Button>
          {!reduced && <span className="onboarding-play-divider" aria-hidden="true" />}
          {!reduced && <Button variant="ghost" size="icon" data-rotation
            aria-label={t(paused ? "onboarding.resumeSlides" : "onboarding.pauseSlides")} onClick={() => setPaused(value => !value)}>
            {paused ? <Play size={16} aria-hidden="true" /> : <Pause size={16} aria-hidden="true" />}
          </Button>}
        </div>
      )}
    />
  );
});
