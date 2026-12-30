import { useRef, useState } from "react";
import { controlFollowUps, useFollowUps } from "../followUpApi";
import { useTranslation } from "react-i18next";
import { message } from "./message";

export interface ComposerQueueEdit {
  id: string;
  text: string;
  position: number;
  attachmentNames: string[];
  pending: boolean;
  onChange: (text: string) => void;
  onSave: (text: string) => Promise<boolean>;
  onCancel: () => Promise<boolean>;
}

/** The original composer draft remains untouched beneath this temporary editor. */
export function useFollowUpEditor(sessionId?: string | null): ComposerQueueEdit | undefined {
  const { t } = useTranslation();
  const queue = useFollowUps(state => sessionId ? state.queues[sessionId] : undefined);
  const [drafts, setDrafts] = useState<Record<string, { id: string; text: string }>>({});
  const [pending, setPending] = useState(false);
  const lock = useRef(false);
  const index = queue?.items.findIndex(item => item.state === "editing") ?? -1;
  const item = index >= 0 ? queue!.items[index] : undefined;
  if (!sessionId || !item) return undefined;
  const id = item.request.id;
  const draft = drafts[sessionId];
  const finish = async (text?: string) => {
    if (lock.current) return false;
    lock.current = true; setPending(true);
    try {
      await controlFollowUps(sessionId, text === undefined ? { type: "cancel_edit", id } : { type: "edit", id, prompt: text });
      setDrafts(previous => {
        if (previous[sessionId]?.id !== id) return previous;
        const next = { ...previous }; delete next[sessionId]; return next;
      });
      return true;
    } catch (error) { message.error(String(error)); return false; }
    finally { lock.current = false; setPending(false); }
  };
  return {
    id,
    text: draft?.id === id ? draft.text : item.request.editor?.text ?? item.request.display?.text ?? item.request.prompt,
    position: index + 1,
    attachmentNames: (item.request.display?.attachments ?? []).map(file => file.name ?? t("common.attachment")),
    pending,
    onChange: text => setDrafts(previous => ({ ...previous, [sessionId]: { id, text } })),
    onSave: text => finish(text),
    onCancel: () => finish(),
  };
}
