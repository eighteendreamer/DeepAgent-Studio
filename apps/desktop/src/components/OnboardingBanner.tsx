import { memo } from "react";
import { ChevronLeft, ChevronRight } from "lucide-react";
import { CardStack } from "./arc/card-stack/card-stack";
import { Button } from "./arc/button/button";

export interface OnboardingBannerSlide {
  id: string;
  image: string;
  tag: string;
  title: string;
  subtitle: string;
}

export const ONBOARDING_BANNER_SLIDES: readonly OnboardingBannerSlide[] = [
  {
    id: "workspace",
    image: "/onboarding/banner-1.svg",
    tag: "01",
    title: "让想法，开始发生。",
    subtitle: "多协议模型接入与统一工作台",
  },
  {
    id: "codegraph",
    image: "/onboarding/banner-2.svg",
    tag: "02",
    title: "全局代码图谱",
    subtitle: "结构化理解项目依赖与上下文",
  },
  {
    id: "runtime",
    image: "/onboarding/banner-3.svg",
    tag: "03",
    title: "可回放运行内核",
    subtitle: "每一步工具调用与思考轨迹清晰可溯",
  },
  {
    id: "sandbox",
    image: "/onboarding/banner-4.svg",
    tag: "04",
    title: "可控沙箱与审批",
    subtitle: "按项目边界安全执行命令与文件改动",
  },
];

const getSlideKey = (slide: OnboardingBannerSlide) => slide.id;
const getSlideLabel = (slide: OnboardingBannerSlide) => slide.title;

export const OnboardingBanner = memo(function OnboardingBanner() {
  return (
    <div className="onboarding-banner">
      <CardStack
        items={ONBOARDING_BANNER_SLIDES}
        getKey={getSlideKey}
        getLabel={getSlideLabel}
        label="DeepAgent Studio 特性展示"
        loop
        fullBleed
        autoPlayMs={4200}
        pauseOnHover={false}
        showStamps={false}
        showControls={false}
        className="onboarding-banner-stack"
        renderCard={slide => (
          <figure className="onboarding-banner-card">
            <img src={slide.image} alt={slide.title} draggable={false} />
            <figcaption className="onboarding-banner-caption">
              <span className="onboarding-banner-tag">{slide.tag}</span>
              <h2>{slide.title}</h2>
              <p>{slide.subtitle}</p>
            </figcaption>
          </figure>
        )}
        renderControls={({ activeIndex, count, prev, next, canPrev }) => (
          <div className="onboarding-banner-nav" aria-label="Banner 切换控制">
            <Button
              type="button"
              variant="ghost"
              animateLabel={false}
              className="onboarding-banner-arrow"
              disabled={!canPrev}
              aria-label="上一张展示图"
              onClick={prev}
            >
              <ChevronLeft size={14} aria-hidden="true" />
            </Button>
            <div className="onboarding-banner-dots" aria-hidden="true">
              {Array.from({ length: count }, (_, index) => (
                <span key={index} data-active={index === activeIndex} />
              ))}
            </div>
            <Button
              type="button"
              variant="ghost"
              animateLabel={false}
              className="onboarding-banner-arrow"
              disabled={count < 2}
              aria-label="下一张展示图"
              onClick={() => next("left")}
            >
              <ChevronRight size={14} aria-hidden="true" />
            </Button>
          </div>
        )}
      />
    </div>
  );
});
