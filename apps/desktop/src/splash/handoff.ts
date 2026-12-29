import { getCurrentWindow } from "@tauri-apps/api/window";
import { shouldReduceMotion } from "../components/settings/interactionPreferences";
import { mountOpening } from "./opening";

export function startHandoff() {
  if (shouldReduceMotion() || new URLSearchParams(location.hash.slice(1)).has("session")) return;
  if (!("__TAURI_INTERNALS__" in window)) {
    if (new URLSearchParams(location.search).get("opening") !== "1") return;
    const preview = mountOpening();
    preview.draw(preview.fly);
    return preview.remove;
  }

  // Only the hidden main window participates. Reloads and additional windows
  // must not replay the handoff or cover a live workspace.
  const main = getCurrentWindow();
  if (main.label !== "main") return;
  let opening: ReturnType<typeof mountOpening> | undefined;
  let disposed = false;
  let polling = 0;
  function cleanup() {
    disposed = true;
    clearTimeout(polling);
    clearTimeout(watchdog);
    opening?.remove();
  }
  // The Rust gate can finish before or after the ready signal. Hidden WebViews
  // may suspend animation frames, so wait for the native window itself.
  async function checkVisibility() {
    const visible = await main.isVisible().catch(() => true);
    if (disposed) return;
    if (visible) {
      clearTimeout(watchdog);
      opening?.fly();
      return;
    }
    opening ??= mountOpening();
    polling = window.setTimeout(checkVisibility, 60);
  }
  const watchdog = window.setTimeout(cleanup, 8500);
  void checkVisibility();
  return cleanup;
}
