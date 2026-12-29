import { shouldReduceMotion, subscribeInteractionPreferences } from "../components/settings/interactionPreferences";
import { resolveVariant } from "../theme/themeBootstrap";
import { loadThemeState } from "../theme/themeStorage";
import construction from "./construction.svg?raw";
import lettering from "./wordmark.svg?raw";
import "./splash.css";

const HAIR_DEVICE_PX = 1;

// Convert one physical pixel to viewBox units without changing pathLength dash timing.
function fitHairlines(board: HTMLElement): () => void {
  const svgs = Array.from(
    board.querySelectorAll<SVGSVGElement>("svg.opening-whale, svg.opening-word"),
  );
  let mq: MediaQueryList | null = null;

  const apply = () => {
    const cssPx = HAIR_DEVICE_PX / (window.devicePixelRatio || 1);
    for (const svg of svgs) {
      const vb = svg.viewBox.baseVal;
      const r = svg.getBoundingClientRect();
      if (!vb?.width || !vb.height || !r.width || !r.height) continue;
      const scale = Math.min(r.width / vb.width, r.height / vb.height);
      svg.style.setProperty("--hair", (cssPx / scale).toFixed(4));
    }
  };

  const onDpr = () => {
    watchDpr();
    apply();
  };
  const watchDpr = () => {
    mq?.removeEventListener("change", onDpr);
    mq = matchMedia(`(resolution: ${window.devicePixelRatio}dppx)`);
    mq.addEventListener("change", onDpr);
  };

  const ro = new ResizeObserver(apply);
  ro.observe(board);
  watchDpr();
  apply();

  return () => {
    ro.disconnect();
    mq?.removeEventListener("change", onDpr);
  };
}

// The two WebViews must display the same complete lockup at the native handoff.
export function mountOpening() {
  const stage = document.createElement("div");
  stage.className = "studio-opening";
  stage.dataset.theme = resolveVariant(loadThemeState().mode);
  stage.setAttribute("role", "status");
  stage.setAttribute("aria-label", "DeepAgent Studio");
  stage.innerHTML = `
    <div class="opening-paper"></div>
    <div class="opening-board">
      <img class="opening-mark" src="/logo.png" draggable="false" alt="" />
      ${lettering}
    </div>`;
  const board = stage.querySelector<HTMLElement>(".opening-board")!;
  const mark = stage.querySelector<HTMLImageElement>(".opening-mark")!;
  const word = stage.querySelector<SVGSVGElement>(".opening-word")!;
  const lifetime = new AbortController();
  const { signal } = lifetime;
  let target: HTMLElement | null = null;
  let timer = 0;
  document.body.append(stage);

  function remove() {
    lifetime.abort();
    clearTimeout(timer);
    target?.removeAttribute("data-opening-target");
    stage.remove();
  }

  function draw(onFilled: () => void) {
    if (shouldReduceMotion()) return onFilled();
    board.insertAdjacentHTML("afterbegin", construction);
    const releaseHairlines = fitHairlines(board);
    stage.classList.add("is-drawing");
    const finish = () => {
      clearTimeout(timer);
      signal.removeEventListener("abort", cleanup);
      cleanup();
      mark.removeEventListener("animationend", finish);
      stage.classList.remove("is-drawing");
      board.querySelector(".opening-whale")?.remove();
      onFilled();
    };
    const unsubscribe = subscribeInteractionPreferences(() => {
      if (shouldReduceMotion()) finish();
    });
    function cleanup() {
      releaseHairlines();
      unsubscribe();
    }
    signal.addEventListener("abort", cleanup, { once: true });
    mark.addEventListener("animationend", finish, { signal });
    timer = window.setTimeout(finish, 5600);
  }

  function fly() {
    const wizard = document.querySelector<HTMLElement>(".onboarding-wordmark");
    target = wizard ?? document.querySelector<HTMLElement>(".sidebar-wordmark");
    const icon = target?.querySelector("img");
    const name = target?.querySelector("span");
    if (shouldReduceMotion()) return remove();
    // A collapsed directory still lays out its header behind the clip.
    if (!target || !icon || !name || target.closest("[data-collapsed=true]")) {
      void stage.animate([{ opacity: 1 }, { opacity: 0 }], { duration: 280, easing: "ease-out" })
        .finished.then(remove, remove);
      return;
    }
    const end = target.getBoundingClientRect();
    const start = board.getBoundingClientRect();
    if (!end.width || !start.width || end.left < 0) return remove();

    // The wizard retains “Studio” and has a wider gap. Both pieces share a
    // trajectory but resolve their own size and spacing from the live header.
    const letters = word.querySelector<SVGTextElement>(".opening-type-ink")!;
    const visibleText = letters.getSubStringLength(0, name.textContent.length) / word.viewBox.baseVal.width;
    for (const [part, destination] of [[mark, icon], [word, name]] as const) {
      const from = part.getBoundingClientRect();
      const to = destination.getBoundingClientRect();
      const width = part === word ? from.width * visibleText : from.width;
      part.style.setProperty("--opening-x", `${to.left - from.left}px`);
      part.style.setProperty("--opening-scale", `${to.width / width}, ${to.height / from.height}`);
    }
    stage.style.setProperty("--opening-y", `${end.top + end.height / 2 - start.top - start.height / 2}px`);
    stage.classList.toggle("is-sidebar", !wizard);
    target.setAttribute("data-opening-target", "");
    stage.classList.add("is-flying");
    mark.addEventListener("animationend", remove, { signal });
    window.addEventListener("resize", remove, { signal });
    const unsubscribe = subscribeInteractionPreferences(() => {
      if (shouldReduceMotion()) remove();
    });
    signal.addEventListener("abort", unsubscribe, { once: true });
    timer = window.setTimeout(remove, 1700);
  }

  return { stage, draw, fly, remove };
}
