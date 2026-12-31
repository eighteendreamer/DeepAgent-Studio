import React, { lazy, Suspense } from "react";
import ReactDOM from "react-dom/client";
import { initializeAppLanguage } from "./i18n";
import "./styles.css";
import { bootstrapTheme } from "./theme/themeBootstrap";
import { ThemeProvider } from "./theme/ThemeProvider";
import { ViewLoadBoundary } from "./components/ViewLoadBoundary";
import { initializeInteractionPreferences } from "./components/settings/interactionPreferences";

initializeInteractionPreferences();
bootstrapTheme();
initializeInteractionPreferences();

const MainApp = lazy(() => import("./App").then((module) => ({ default: module.App })));
const StudioCanvasApp = lazy(() =>
  import("./canvas/CanvasApp").then((module) => ({ default: module.CanvasApp })),
);
const MobileDebugWindow = lazy(() =>
  import("./components/plugins/MobileDebugWindow").then((module) => ({ default: module.MobileDebugWindow })),
);

function resolveRootView() {
  if (import.meta.env.PROD) return <MainApp />;
  const rawHash = window.location.hash.startsWith("#")
    ? window.location.hash.slice(1)
    : window.location.hash;
  const params = new URLSearchParams(rawHash);
  const windowKind = params.get("window");
  if (windowKind === "canvas") return <StudioCanvasApp />;
  if (windowKind === "mobile-debug") return <MobileDebugWindow />;
  return <MainApp />;
}

function isOnboardingPending(): boolean {
  try {
    const rawHash = window.location.hash.startsWith("#")
      ? window.location.hash.slice(1)
      : window.location.hash;
    if (import.meta.env.DEV && ["canvas", "mobile-debug"].includes(new URLSearchParams(rawHash).get("window") ?? "")) return false;
    return !window.localStorage.getItem("onboarding_complete");
  } catch {
    return false;
  }
}

// Vite can re-evaluate this entry while React still owns the same DOM container.
const root: ReactDOM.Root = import.meta.hot?.data.root
  ?? ReactDOM.createRoot(document.getElementById("root") as HTMLElement);
if (import.meta.hot) import.meta.hot.data.root = root;

void initializeAppLanguage().catch(error => {
  console.error("startup language detection failed", error);
}).finally(() => {
  root.render(
    <React.StrictMode>
      <ThemeProvider>
        <ViewLoadBoundary>
          <Suspense
            fallback={
              isOnboardingPending()
                ? <div className="onboarding-overlay onboarding-suspense-cover h-screen w-full" aria-busy="true" />
                : <div className="h-screen w-full bg-sidebar-bg" />
            }
          >
            {resolveRootView()}
          </Suspense>
        </ViewLoadBoundary>
      </ThemeProvider>
    </React.StrictMode>
  );
});
