import { useTranslation } from "react-i18next";
import { memo } from "react";
import { CardStack } from "./arc/card-stack/card-stack";

export interface OnboardingBannerSlide {
  id: string;
  image: string;
  tag: string;
  title: string;
  subtitle: string;
}

export const ONBOARDING_BANNER_SLIDES: readonly OnboardingBannerSlide[] = [
  {
    id: "laysoai",
    image: "/onboarding/laysoai-sponsor.png",
    tag: "OFFICIAL SPONSOR",
    title: "LaySoAI",
    subtitle: "onboarding.sponsor",
  },
  {
    id: "workspace",
    image: "/onboarding/banner-1.svg",
    tag: "01",
    title: "onboarding.ideas",
    subtitle: "onboarding.ideasHint",
  },
  {
    id: "codegraph",
    image: "/onboarding/banner-2.svg",
    tag: "02",
    title: "onboarding.graph",
    subtitle: "onboarding.graphHint",
  },
  {
    id: "runtime",
    image: "/onboarding/banner-3.svg",
    tag: "03",
    title: "onboarding.history",
    subtitle: "onboarding.historyHint",
  },
  {
    id: "sandbox",
    image: "/onboarding/banner-4.svg",
    tag: "04",
    title: "onboarding.sandbox",
    subtitle: "onboarding.sandboxHint",
  },
];

const getSlideKey = (slide: OnboardingBannerSlide) => slide.id;
const getSlideLabel = (slide: OnboardingBannerSlide) => slide.title;

export const OnboardingBanner = memo(function OnboardingBanner() {
  const { t } = useTranslation();
  const slides = ONBOARDING_BANNER_SLIDES.map(slide => ({
    ...slide, title: slide.id === "laysoai" ? slide.title : t(slide.title), subtitle: t(slide.subtitle),
  }));
  return (
    <div className="onboarding-banner">
      <CardStack
        items={slides}
        getKey={getSlideKey}
        getLabel={getSlideLabel}
        label={t("onboarding.features")}
        loop
        fullBleed
        autoPlayMs={4200}
        pauseOnHover={false}
        showStamps={false}
        showControls={false}
        className="onboarding-banner-stack"
        renderCard={slide => (
          <figure className={slide.id === "laysoai" ? "onboarding-banner-card onboarding-banner-card-sponsor" : "onboarding-banner-card"}>
            <img src={slide.image} alt={slide.title} draggable={false} />
            {slide.id !== "laysoai" && <figcaption className="onboarding-banner-caption">
              <span className="onboarding-banner-tag">{slide.tag}</span>
              <h2>{slide.title}</h2>
              <p>{slide.subtitle}</p>
            </figcaption>}
          </figure>
        )}
        renderControls={({ activeIndex, count, goTo }) => (
          <div className="onboarding-progress" role="tablist" aria-label={t("onboarding.slide", { index: activeIndex + 1, count })}>
            {slides.map((slide, index) => (
              <button
                key={slide.id}
                type="button"
                role="tab"
                aria-selected={index === activeIndex}
                aria-label={t("onboarding.slideLabel", { index: index + 1, title: slide.title })}
                data-active={index === activeIndex}
                onMouseDown={event => event.preventDefault()}
                onClick={() => goTo(index)}
              />
            ))}
          </div>
        )}
      />
    </div>
  );
});
