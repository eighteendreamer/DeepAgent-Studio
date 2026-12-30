import { createElement } from "react";

// Local copies keep the settings picker and the session menu identical offline.
// Windows application resources: Code.exe, devenv.exe, Cursor.exe, Antigravity IDE.exe,
// OpenWith.exe, explorer.exe, Windows Terminal's unplated 64px logo and WSL's wsl.ico.
// Zed: stable app icon from https://zed.dev/brand
export const OPEN_TARGET_OPTIONS = [
  { title: "VS Code", logoUrl: "/open-targets/vscode.png" },
  { title: "Visual Studio", logoUrl: "/open-targets/visual-studio.png" },
  { title: "Cursor", logoUrl: "/open-targets/cursor.png" },
  { title: "Zed", logoUrl: "/open-targets/zed.png" },
  { title: "Antigravity", logoUrl: "/open-targets/antigravity.png" },
  { title: "Default app", logoUrl: "/open-targets/default-app.png" },
  { title: "File Explorer", logoUrl: "/open-targets/explorer.png" },
  { title: "Terminal", logoUrl: "/open-targets/terminal.png" },
  { title: "WSL", logoUrl: "/open-targets/wsl.png" },
];

export function availableOpenTargetOptions() {
  const platform = (navigator.platform || "").toLowerCase();
  if (platform.includes("win")) return OPEN_TARGET_OPTIONS;
  return OPEN_TARGET_OPTIONS.filter(({ title }) => title !== "Terminal" && title !== "WSL");
}

export function OpenTargetIcon({ src }: { src: string }) {
  return createElement("img", {
    src, alt: "", width: 16, height: 16, draggable: false, className: "size-4 shrink-0 object-contain",
  });
}
