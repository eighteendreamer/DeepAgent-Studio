import { invoke } from "@tauri-apps/api/core";
import { APP_LANGUAGE_KEY, languageFromLocale, normalizeLanguage } from "../locale";
import { mountOpening } from "./opening";

function reportFinished() {
  void invoke("splash_signal", { kind: "animation" }).catch(() => {
    // The native startup watchdog still reveals the main window.
  });
}

function start() {
  const opening = mountOpening();
  opening.draw(reportFinished);
  window.setTimeout(async () => {
    const status = document.createElement("span");
    const language = normalizeLanguage(localStorage.getItem(APP_LANGUAGE_KEY) ||
      languageFromLocale(navigator.languages?.[0] ?? navigator.language));
    status.className = "opening-status";
    status.lang = language;
    // Only a slow launch needs this message. Keep React and the locale bundles
    // off the splash window's first paint path.
    status.textContent = "…";
    opening.stage.append(status);
    try {
      const messages = await import(`../locales/${language}.json`);
      status.textContent = messages.default.splash.starting;
    } catch (error) {
      console.warn("Could not load splash status", language, error);
    }
  }, 5300);
}

function startWhenMaximized() {
  // WebView2 can briefly report its original small size. Compare CSS pixels
  // against the usable desktop, allowing for DPI rounding and auto-hide.
  function checkSize() {
    if (innerWidth < screen.availWidth - 1 || innerHeight < screen.availHeight - 1) return;
    clearTimeout(timeout);
    window.removeEventListener("resize", checkSize);
    start();
  }
  const timeout = window.setTimeout(() => {
    window.removeEventListener("resize", checkSize);
    // A slow maximize report must not complete the native gate with an empty
    // white splash. Draw at the current size and let the normal animation
    // signal release the main window.
    start();
  }, 1800);
  window.addEventListener("resize", checkSize);
  checkSize();
}

if ("__TAURI_INTERNALS__" in window) {
  startWhenMaximized();
} else {
  // Browser preview has a single document for the drawing and the destination.
  location.replace("./?opening=1");
}
