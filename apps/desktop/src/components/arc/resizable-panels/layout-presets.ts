/**
 * Shared starting layouts for the desktop workspaces.
 *
 * `defaultSize` is a relative flex share. Keep these values in one place so a
 * page cannot silently drift from the other workspace layouts. Pixel widths
 * are kept separate because they are used by the responsive overlay mode.
 */
export const RESIZABLE_LAYOUT_PRESETS = {
  app: {
    directoryWidth: 240,
  },
  knowledge: {
    indexShare: 26.32,
    readerShare: 73.68,
  },
  remote: {
    workspaceShare: 68.5,
    assistantShare: 31.5,
  },
  workbench: {
    conversationShare: 65,
    workspaceShare: 35,
  },
  database: {
    dataShare: 85,
    infoShare: 15,
  },
  mobileDebug: {
    previewShare: 57,
    debugShare: 43,
  },
  bottom: {
    mainShare: 71,
    terminalShare: 29,
  },
} as const;
