import { invoke } from "@tauri-apps/api/core";
import { mountOpening } from "./opening";

function reportFinished() {
  void invoke("splash_signal", { kind: "animation" }).catch(() => {
    // The native startup watchdog still reveals the main window.
  });
}

function start() {
  const opening = mountOpening();
  opening.draw(reportFinished);
  window.setTimeout(() => {
    const status = document.createElement("span");
    const language = localStorage.getItem("appLanguage") || "zh";
    status.className = "opening-status";
    status.lang = language;
    status.textContent = language === "zh" ? "正在启动…"
      : language.startsWith("zh-") ? "正在啟動…" : language === "ja" ? "起動中…" : "Starting…";
    opening.stage.append(status);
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
