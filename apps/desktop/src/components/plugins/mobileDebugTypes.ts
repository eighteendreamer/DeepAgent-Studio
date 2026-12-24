export type MobileDebugSnapshot = {
  projectPath?: string | null;
  projectName: string;
  packageName: string;
  screen: string;
  uiTree: string;
  logs: string;
  connectionMode?: "adb" | "sdk";
  deviceLabel?: string;
};

export const INITIAL_SNAPSHOT: MobileDebugSnapshot = {
  connectionMode: "sdk",
  deviceLabel: "Pixel 9",
  projectName: "Sample App",
  packageName: "com.example.sample",
  screen: "截图\nmobile-preview/screenshot-001.png\n状态：等待 Agent 采集",
  uiTree: "UI hierarchy\nRootFrameLayout\n  ├─ TextView  Sample App\n  ├─ ImageView  hero\n  └─ Button  继续",
  logs: "Logcat\nI/MainActivity: onCreate\nI/Network: GET /api/profile 200\nW/RenderThread: frame time 18ms",
};
