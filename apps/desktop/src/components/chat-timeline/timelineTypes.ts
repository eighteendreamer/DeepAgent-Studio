import type {
  ChatMessage,
  ComposerAttachment,
  ComposerMention,
  ComposerSkillSelection,
  EditedFile,
  TokenUsage,
  ToolCall,
} from "../../types";

export type ChatBlock =
  | {
      kind: "user";
      id: string;
      text: string;
      attachments: ComposerAttachment[];
      selectedSkills: ComposerSkillSelection[];
      mentions: ComposerMention[];
      source: ChatMessage;
    }
  | {
      kind: "assistant";
      id: string;
      text: string;
      /** Codex-style item phase. Legacy transcripts omit this and are inferred. */
      phase?: "commentary" | "final";
      tone?: "normal" | "error";
      usage?: TokenUsage;
      runMs?: number;
      source: ChatMessage;
    }
  | {
      kind: "reasoning";
      id: string;
      text: string;
    }
  | {
      kind: "tool";
      id: string;
      tool: ToolCall;
    }
  | {
      kind: "tool_draft";
      id: string;
      progress: import("./processDisclosure").TurnProgress;
    }
  | {
      kind: "compaction";
      id: string;
      tokensBefore: number;
      tokensAfter: number;
      strategy: string;
      summary: string;
    }
  | {
      kind: "memories";
      id: string;
      count: number;
      /** Which entries came in; the row shows them, not just the count. */
      ids: string[];
      latencyMs: number;
    };

export type Turn = {
  activity?: import("./processDisclosure").TurnActivity;
  user?: Extract<ChatBlock, { kind: "user" }>;
  blocks: ChatBlock[];
  /** Metrics describe the whole turn, independently of its text segments. */
  usage?: TokenUsage;
  runMs?: number;
  editedFiles?: EditedFile[];
};

export type ProcessSection = {
  id: string;
  kind: "reasoning" | "execution" | "output";
  blocks: ChatBlock[];
};

export type TurnSections = {
  /** Physical presentation order; answer classification must never reorder it. */
  orderedBlocks: ChatBlock[];
  processBlocks: ChatBlock[];
  assistantContentBlocks: Extract<ChatBlock, { kind: "assistant" }>[];
  /** Session-level markers (compaction boundary, injected memories). They are
   * neither process steps nor an answer, so they render as their own quiet rows. */
  markerBlocks: Extract<ChatBlock, { kind: "compaction" | "memories" }>[];
};
