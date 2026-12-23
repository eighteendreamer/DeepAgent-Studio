import { createContext } from "react";

/** Standalone composers may not have a settings surface. */
export const OpenModelSettingsContext = createContext<(() => void) | null>(null);
