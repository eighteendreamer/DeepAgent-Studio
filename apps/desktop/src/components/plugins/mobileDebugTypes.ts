export type MobileDebugSnapshot = {
  projectName: string;
  packageName: string;
  screen: string;
  uiTree: string;
  logs: string;
  connectionMode?: "adb" | "sdk";
  deviceLabel?: string;
};
