const { test } = require("node:test");
const assert = require("node:assert/strict");
const { loadTypeScript } = require("./audit-workflow-contract.cjs");
const { createTranscriptFrame } = loadTypeScript("../src/components/chat-timeline/transcriptFrame.ts");
const { createMarkdownStream, tableBatches } = loadTypeScript("../src/components/streamingMarkdown.ts");

test("reasoning keeps the full snapshot while coalescing notifications and never delays prose", async () => {
  const rows = (text, answer) => [{ role: "assistant", turn: {id:"run",phase:"working"},
    parts: [{kind:"reasoning",text}, ...(answer ? [{kind:"text", text:answer}] : [])] }];
  const frame = createTranscriptFrame(rows(""));
  const updates = [];
  const stop = frame.subscribe(() => updates.push(frame.read()[0].parts.at(-1).text));
  for (let i = 1; i <= 100; i++) frame.publishText(rows("a".repeat(i)));
  assert.equal(frame.read()[0].parts[0].text.length, 100);
  assert.deepEqual(updates, []);
  await new Promise(resolve => setTimeout(resolve, 160));
  frame.publishText(rows("a".repeat(101)));
  frame.publishText(rows("a".repeat(101), "answer"));
  frame.publishText(rows("reset"));
  frame.publishText(rows("reset pending"));
  stop();
  await new Promise(resolve => setTimeout(resolve, 160));
  assert.deepEqual(updates, ["a".repeat(100), "answer", "reset"]);
});

test("stream notifications are isolated by run, frame and subscription lifetime", () => {
  const rows = (id, text, phase = "answering") => [
    { role:"user", content:"request" },
    { role:"assistant", turn:{id, phase}, parts:[{kind:"text", text}] },
  ];
  const initial = rows("a", "");
  const frame = createTranscriptFrame(initial);
  const other = createTranscriptFrame(rows("b", ""));
  const updates = [];
  const stop = frame.subscribe(() => updates.push(frame.read()));
  const next = rows("a","first");
  assert.ok(frame.publishText(next));
  assert.equal(frame.initial,initial);
  assert.equal(other.read(),other.initial);
  assert.equal(frame.publishText(rows("b","wrong")),false);
  assert.equal(frame.publishText(rows("a","done","settled")),false);
  assert.equal(frame.read(),next);
  stop();
  frame.publishText(rows("a","second"));
  assert.deepEqual(updates,[next]);
});

test("stream partitions preserve every prefix, cache closed blocks and discard rewound tails", () => {
  const split = createMarkdownStream();
  const prose = "paragraph **bold**\n\n".repeat(35);
  const open = prose + "````ts\r\nexample\n```\n\nconst n = 1;";
  const full = open + "\r\n````\r\n\ntrailing";
  for (let i = 0; i <= full.length; i++) {
    const text = full.slice(0, i);
    assert.equal(split(text).map(chunk => chunk.text).join(""), text);
  }
  const chunks = split(full);
  assert.equal(chunks.some(chunk => chunk.fence),false);
  assert.equal(split(full + " more")[0],chunks[0]);
  assert.equal(split(open).at(-1).fence.content, "example\n```\n\nconst n = 1;");
  assert.equal(split("~~~js\nconst n = 2;").at(-1).fence.language,"js");
  assert.equal(split("**reset**").length,1);
  assert.equal(split(prose + "[link][id]\n\n[id]: https://example.org").length,1);
});

test("table batching is limited to standalone pipe tables with matching headers", () => {
  const table = "| A | B |\n| --- | :---: |\n" + "| a | b |\n".repeat(70);
  assert.equal(tableBatches(table).length,3);
  assert.equal(tableBatches(table + "\nmore"),undefined);
  assert.equal(tableBatches(table.replace("| A | B |","| A |")),undefined);
  assert.equal(tableBatches("```md\n" + table + "```"),undefined);
});
