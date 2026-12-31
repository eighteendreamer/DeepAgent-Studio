import { create } from "zustand";
import i18n from "../../../i18n";
import type { WorkflowEdge, WorkflowNode } from "../types";
import {
  hasCanvasPreference,
  readCanvasPreference,
  writeCanvasPreference,
} from "../utils/canvasPreferences";
import {
  captureWorkflowFragment, parseSnippetLibrary, SNIPPET_LIMITS, validateSnippetName,
  type SnippetLibrary, type WorkflowSnippet,
} from "../utils/workflowSnippets";

function readLibrary(): SnippetLibrary {
  if (!hasCanvasPreference("workflow-snippets")) {
    throw new Error(i18n.t("canvas.snippets.notReady"));
  }
  const value = readCanvasPreference<unknown>("workflow-snippets", null);
  return parseSnippetLibrary(value === null ? null : JSON.stringify(value));
}

function writeLibrary(library: SnippetLibrary): WorkflowSnippet[] {
  // Validate the complete next library before writing; never repair unknown data by dropping it.
  const validated = parseSnippetLibrary(JSON.stringify(library));
  writeCanvasPreference("workflow-snippets", library);
  return validated.snippets;
}

interface SnippetState {
  snippets: WorkflowSnippet[];
  loaded: boolean;
  error: string | null;
  load: () => boolean;
  saveSnippet: (name: string, nodes: WorkflowNode[], edges: WorkflowEdge[]) => void;
  deleteSnippet: (id: string) => void;
}

export const useSnippetStore = create<SnippetState>((set) => ({
  snippets: [], loaded: false, error: null,
  load: () => {
    try {
      set({ snippets: readLibrary().snippets, loaded: true, error: null });
      return true;
    } catch (error) {
      set({ loaded: true, error: error instanceof Error ? error.message : i18n.t("canvas.snippets.loadFailed") });
      return false;
    }
  },
  saveSnippet: (rawName, nodes, edges) => {
    const name = validateSnippetName(rawName);
    // Re-read for every mutation so another window's data (including invalid data) is not overwritten.
    const library = readLibrary();
    if (library.snippets.some((snippet) => snippet.name.toLowerCase() === name.toLowerCase())) {
      throw new Error(i18n.t("canvas.snippets.duplicate"));
    }
    if (library.snippets.length >= SNIPPET_LIMITS.items) {
      throw new Error(i18n.t("canvas.snippets.full", { limit: SNIPPET_LIMITS.items }));
    }
    const fragment = captureWorkflowFragment(nodes, edges);
    const base = `snippet-${crypto.randomUUID()}`;
    let id = base; let suffix = 0;
    while (library.snippets.some((snippet) => snippet.id === id)) id = `${base}-${++suffix}`;
    const snippet: WorkflowSnippet = { id, name, createdAt: Date.now(), ...fragment };
    const snippets = writeLibrary({ version: 1, snippets: [...library.snippets, snippet] });
    set({ snippets, loaded: true, error: null });
  },
  deleteSnippet: (id) => {
    const library = readLibrary();
    if (!library.snippets.some((snippet) => snippet.id === id)) throw new Error(i18n.t("canvas.snippets.missing"));
    const snippets = writeLibrary({ version: 1, snippets: library.snippets.filter((snippet) => snippet.id !== id) });
    set({ snippets, loaded: true, error: null });
  },
}));
