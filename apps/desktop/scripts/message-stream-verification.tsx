// Real message components; the fixture owns only incoming transcript snapshots.
import React, { useState } from "react";
import { createRoot } from "react-dom/client";
import "../src/i18n";
import "../src/icons";
import "../src/styles.css";
import { MessageTurn } from "../src/components/chat-timeline/MessageTurn";
import { chatMessagesToBlocks } from "../src/components/chat-timeline/chatMessageMapper";
import { groupTurns } from "../src/components/chat-timeline/groupTurns";
import { ProcessStoreContext } from "../src/components/chat-timeline/ProcessDisclosureContext";
import { ProcessDisclosureStore } from "../src/components/chat-timeline/processDisclosure";
import type { ChatMessage } from "../src/types";
import { ThemeProvider } from "../src/theme/ThemeProvider";

const resend = () => {};
function Fixture() {
  const [store] = useState(() => new ProcessDisclosureStore());
  const [snapshot, setSnapshot] = useState({ chunk: 0, text: "你好", answer: "", settled: false });
  // Browser controls incoming events, including new user projections per chunk.
  (window as unknown as { messageSnapshot: typeof setSnapshot }).messageSnapshot = setSnapshot;
  const activity: ChatMessage["turn"] = { id: "stream-fixture", phase: snapshot.settled ? "settled" : "answering", generation: 0, startedAt: 1 };
  const messages: ChatMessage[] = [
    { id: "fixture-user", role: "user", content: snapshot.text, turn: activity },
    { id: "fixture-answer", role: "assistant", content: "", parts: [{ kind: "text", text: snapshot.answer }], turn: activity },
  ];
  const turn = groupTurns(chatMessagesToBlocks(messages))[0];
  return <ProcessStoreContext.Provider value={store}>
    <main className="mx-auto max-w-3xl p-6" data-stream-chunk={snapshot.chunk}>
      <MessageTurn turn={turn} processing={!snapshot.settled} busy={!snapshot.settled} onResend={resend} />
    </main>
  </ProcessStoreContext.Provider>;
}
const root = createRoot(document.getElementById("root")!);
import.meta.hot?.dispose(() => root.unmount());
root.render(<React.StrictMode><ThemeProvider><Fixture /></ThemeProvider></React.StrictMode>);
