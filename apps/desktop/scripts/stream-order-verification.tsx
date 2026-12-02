// Local UI acceptance fixture. No model requests or persistence.
import React, { useEffect, useMemo, useState } from "react";
import { createRoot } from "react-dom/client";
import "../src/i18n";
import "../src/icons";
import "../src/styles.css";
import { Button } from "../src/components/shadcn/button";
import { MessageTurn } from "../src/components/chat-timeline/MessageTurn";
import { chatMessagesToBlocks } from "../src/components/chat-timeline/chatMessageMapper";
import { groupTurns } from "../src/components/chat-timeline/groupTurns";
import { ProcessStoreContext } from "../src/components/chat-timeline/ProcessDisclosureContext";
import { ProcessDisclosureStore, projectTurnProgress } from "../src/components/chat-timeline/processDisclosure";
import { syncFileDraftParts, upsertTimelineTool } from "../src/components/chat-timeline/orderedToolParts";
import type { ChatMessage, MessagePart } from "../src/types";

const noResend = () => {};
function Fixture() {
  const [stage, setStage] = useState(0);
  const [count, setCount] = useState(999);
  const [store] = useState(() => new ProcessDisclosureStore());
  const [startedAt] = useState(Date.now);
  useEffect(() => {
    if (stage !== 1 && stage !== 6) return;
    const timer = window.setInterval(() => setCount(value => value + 137), 150);
    return () => window.clearInterval(timer);
  }, [stage]);
  const turn = useMemo(() => {
    const parts: MessagePart[] = [{ kind: "text", text: "① 我会先读取文件，再写入页面。" }];
    parts.push({ kind: "tool", tool: { call_id: "read", name: "read_file", args: '{"path":"example.html"}', status: "ok", output: { content: "旧内容" } } });
    parts.push({ kind: "reasoning", text: "② 已读取文件，准备生成页面。" });
    let activity: ChatMessage["turn"] = { id: "order-fixture", phase: stage === 3 ? "settled" : "working", generation: 0, startedAt };
    let ordered = parts;
    if (stage >= 1) {
      const progressActivity = projectTurnProgress({ ...activity, phase: "working" }, "model_tool_progress", {
        step: 0, index: 0, call_id: "write", name: "write_file", argument_chars: count,
        file_draft: { path: "example.html", before: "", after: stage === 6 ? "<h1>③ 新尝试正在生成页面</h1>" : "<h1>③ 正在生成页面</h1>", after_start_line: 1, before_start_line: 1 },
      }, Date.now());
      ordered = syncFileDraftParts(ordered, progressActivity, "model_tool_progress");
      if (stage === 1 || stage >= 4) activity = progressActivity;
      if (stage === 4 || stage === 5) {
        activity = projectTurnProgress(activity, "model_attempt_reset", { step: 0, attempt: stage === 5 ? 2 : 1,
          reason: stage === 5 ? "operation timed out (Connect)" : "model SSE idle timeout" }, Date.now());
        ordered = syncFileDraftParts(ordered, activity, "model_attempt_reset");
      }
    }
    if (stage === 2 || stage === 3) {
      ordered = upsertTimelineTool(ordered, "write", { name: "write_file", args: '{"path":"example.html","content":"<h1>③ 页面</h1>"}', status: "ok" });
      ordered.push({ kind: "text", text: "④ 文件已保存，完成。" });
      activity = { ...activity!, phase: stage === 3 ? "settled" : "answering", finalAnswer: stage === 3 ? "④ 文件已保存，完成。" : undefined };
    }
    return groupTurns(chatMessagesToBlocks([
      { id: "fixture-user", role: "user", content: "验证文件生成和正文顺序", turn: activity },
      { id: "fixture-answer", role: "assistant", content: "", parts: ordered, turn: activity },
    ]))[0];
  }, [stage, count, startedAt]);
  return <ProcessStoreContext.Provider value={store}>
    <main className="mx-auto max-w-3xl p-6">
      <div className="mb-6 flex gap-2">
        {["初始说明", "生成文件", "执行完成", "结束收起", "模拟断流", "再次超时", "恢复生成"].map((label, index) =>
          <Button key={label} variant={stage === index ? "default" : "outline"} onClick={() => setStage(index)}>{label}</Button>)}
      </div>
      <MessageTurn turn={turn} processing={stage !== 3} busy={stage !== 3} onResend={noResend} />
    </main>
  </ProcessStoreContext.Provider>;
}
const root = createRoot(document.getElementById("root")!);
import.meta.hot?.dispose(() => root.unmount());
root.render(<React.StrictMode><Fixture /></React.StrictMode>);
