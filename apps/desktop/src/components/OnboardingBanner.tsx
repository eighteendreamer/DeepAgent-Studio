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
    subtitle: "DeepAgent Studio 推荐模型服务商",
  },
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
          <div className="onboarding-progress" role="tablist" aria-label={`展示图进度：第 ${activeIndex + 1} 张，共 ${count} 张`}>
            {ONBOARDING_BANNER_SLIDES.map((slide, index) => (
              <button
                key={slide.id}
                type="button"
                role="tab"
                aria-selected={index === activeIndex}
                aria-label={`切换到第 ${index + 1} 张：${slide.title}`}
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
