import { test } from "node:test";
import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import { DatabaseSync } from "node:sqlite";
import { once } from "node:events";
import { gzipSync } from "node:zlib";
import { receiver } from "../src/feedback.ts";
import { validate } from "../src/validation.ts";
import sharp from "sharp";
import { unzipSync, strFromU8 } from "fflate";
import { createFeedbackServer } from "../src/server.ts";

const report = JSON.stringify(
  {
    schema_version: 1,
    app_version: "0.0.8",
    os: "windows",
    turns: [
      {
        status: "failed",
        truncated: false,
        events: [{ ms: 2, event: "responses_attempt_receipt", retry: 1, error: "first_byte_timeout" }],
      },
    ],
  },
  null,
  2,
);
function form(id: string = randomUUID()) {
  const f = new FormData();
  for (const [k, v] of Object.entries({ id, kind: "bug", description: "模拟问题", consent: "false" }))
    f.set(k, v);
  return f;
}
function packed(text: string) {
  return new Blob([new Uint8Array(gzipSync(text))], { type: "application/gzip" });
}
async function fixture(t: import("node:test").TestContext) {
  const db = new DatabaseSync(":memory:");
  const calls = { auth: 0, uploads: [] as FormData[], records: [] as any[], fail: "" };
  const server = createFeedbackServer(
    { appId: "fixture", secret: "fixture", base: "fixture", table: "tblTest" },
    db,
    ["tauri://localhost"],
    async (url, init) => {
      const u = String(url);
      if (u === "https://accounts.feishu.cn/oauth/v3/token") {
        assert.equal((init?.body as URLSearchParams).get("grant_type"), "client_credentials");
        calls.auth++;
        return Response.json({ code: 0, access_token: "test", expires_in: 7200 });
      }
      assert.equal(new Headers(init?.headers).get("authorization"), "Bearer test");
      if (u.endsWith("/medias/upload_all")) {
        const f = init?.body as FormData;
        assert.equal(f.get("parent_node"), "fixture");
        assert.equal(f.get("size"), String((f.get("file") as File).size));
        calls.uploads.push(f);
        if (calls.fail === "upload") return Response.json({ code: 1 });
        return Response.json({ code: 0, data: { file_token: "file" + calls.uploads.length } });
      }
      assert.match(u, /apps\/fixture\/tables\/tblTest\/records\?client_token=/);
      calls.records.push(JSON.parse(String(init?.body)).fields);
      if (calls.fail === "record") return Response.json({ code: 1254045, msg: "private" });
      return Response.json({ code: 0, data: { record: { record_id: "ok" } } });
    },
  );
  server.listen(0, "127.0.0.1");
  await once(server, "listening");
  t.after(() => {
    server.close();
    db.close();
  });
  const address = server.address();
  if (!address || typeof address === "string") throw Error();
  const post = (body: FormData, origin = "tauri://localhost") =>
    fetch(`http://127.0.0.1:${address.port}/api/v1/feedback`, { method: "POST", body, headers: { origin } });
  return { post, calls };
}
test("duplicate submissions share one row, one receipt, no diagnostics by default", async (t) => {
  const { post, calls } = await fixture(t);
  const f = form();
  const result = await Promise.all([post(f), post(f)]);
  assert.equal(result[0].status, 200);
  assert.deepEqual(await result[0].json(), await result[1].json());
  assert.equal(calls.records.length, 1);
  assert.equal(calls.uploads.length, 0);
  assert.equal(calls.records[0].附带诊断, false);
  assert.equal(calls.records[0].软件版本, undefined);
  f.set("description", "changed");
  assert.equal((await post(f)).status, 409);
});
test("multiple images are decoded, renamed and stripped, validated JSON bytes match preview on retry", async (t) => {
  const { post, calls } = await fixture(t);
  const f = form();
  f.set("consent", "true");
  f.set("snapshot", report);
  const image = await sharp({ create: { width: 2, height: 2, channels: 3, background: "red" } })
    .png()
    .toBuffer();
  for (let i = 0; i < 2; i++)
    f.append("screenshot", new Blob([new Uint8Array(image)], { type: "image/png" }), "private.png");
  calls.fail = "record";
  assert.deepEqual(await (await post(f)).json(), { error: "record" });
  calls.fail = "";
  assert.equal((await post(f)).status, 200);
  assert.equal(calls.auth, 1);
  assert.equal(calls.uploads.length, 3);
  assert.equal(calls.uploads[0].get("parent_type"), "bitable_image");
  assert.equal(calls.uploads[2].get("parent_type"), "bitable_file");
  assert.doesNotMatch(String(calls.uploads[0].get("file_name")), /private/);
  assert.equal(await (calls.uploads[2].get("file") as File).text(), report);
  assert.deepEqual(calls.records[1].诊断日志, [{ file_token: "file3" }]);
  assert.equal(calls.records[1].用户截图.length, 2);
  assert.equal(calls.records[1].错误类型, "first_byte_timeout");
});
test("missing consent, unrelated categories, raw fields, private error codes and invalid images cannot be submitted", async (t) => {
  const { post, calls } = await fixture(t);
  const f = form();
  f.set("snapshot", report);
  assert.equal((await post(f)).status, 400);
  f.set("consent", "true");
  f.set("kind", "idea");
  assert.equal((await post(f)).status, 400);
  f.set("kind", "bug");
  f.set("snapshot", report.replace("first_byte_timeout", "private"));
  assert.equal((await post(f)).status, 400);
  f.set("snapshot", JSON.stringify({ ...JSON.parse(report), prompt: "private" }, null, 2));
  assert.equal((await post(f)).status, 400);
  const malformed = form();
  malformed.append("screenshot", new Blob(["bad"], { type: "image/png" }), "x.png");
  assert.equal((await post(malformed)).status, 400);
  assert.equal(calls.auth, 0);
});
test("failed upload never delivers partial feedback", async (t) => {
  const { post, calls } = await fixture(t);
  const f = form();
  f.set("consent", "true");
  f.set("snapshot", report);
  calls.fail = "upload";
  assert.equal((await post(f)).status, 502);
  assert.equal(calls.records.length, 0);
});
test("gzip has the same consent, size, strict validation and receipt as plain JSON", async t => {
  const { post, calls } = await fixture(t);
  const f = form();
  f.set("snapshot_gzip", packed(report));
  assert.deepEqual(await (await post(f)).json(), { error: "consent" });
  f.set("consent", "true");
  f.set("snapshot", report);
  assert.equal((await post(f)).status, 400);
  f.delete("snapshot");
  f.append("snapshot_gzip", packed(report));
  assert.equal((await post(f)).status, 400);
  for (const file of [
    new Blob(["bad"], {type:"application/gzip"}),
    packed(report.replace('"retry": 1', '"retry": 1, "retry": 1')),
    packed(report.replace('"retry": 1', '"private": 1')),
  ]) {
    f.set("snapshot_gzip", file);
    assert.deepEqual(await (await post(f)).json(), { error: "diagnostic" });
  }
  f.set("snapshot_gzip", packed("x".repeat(12 * 1024 * 1024 + 1)));
  assert.equal((await post(f)).status, 413);
  assert.equal(calls.auth, 0);
  f.set("snapshot_gzip", packed(report));
  assert.equal((await post(f)).status, 200);
  f.delete("snapshot_gzip");
  f.set("snapshot", report);
  assert.equal((await post(f)).status, 200);
  assert.equal(calls.records.length, 1);
  assert.equal(await (calls.uploads[0].get("file") as File).text(), report);
});

test("text bypasses a slow attachment, duplicate requests coalesce and table writes stay serial", {timeout: 3000}, async t => {
  const db = new DatabaseSync(":memory:");
  t.after(() => db.close());
  function gate() {
    let resolve!: () => void;
    const promise = new Promise<void>(ready => { resolve = ready; });
    return { resolve, promise };
  }
  const media = gate();
  const started = gate();
  const writing = gate();
  const unblock = gate();
  const writes: string[] = [];
  const submit = receiver(db, {
    async upload() { started.resolve(); await media.promise; return "file"; },
    async create(id) { writes.push(id); writing.resolve(); await unblock.promise; },
  });
  const f = form();
  f.set("snapshot", report);
  f.set("consent", "true");
  const data = await validate(f);
  const first = submit(data);
  await started.promise;
  assert.equal(submit(data), first);
  const text = await validate(form());
  const second = submit(text);
  await writing.promise;
  media.resolve();
  await new Promise(resolve => setImmediate(resolve));
  assert.deepEqual(writes, [text.id]);
  unblock.resolve();
  await Promise.all([first, second]);
  assert.deepEqual(writes, [text.id, data.id]);
});

test("a partial image retry resumes in order and keeps the diagnostic last", async t => {
  const db = new DatabaseSync(":memory:");
  t.after(() => db.close());
  const names: string[] = [];
  const submit = receiver(db, {
    async upload(_, name) {
      names.push(name);
      if (names.length === 2) throw Error("interrupted");
      return `t${names.length}`;
    },
    async create(_, fields) {
      assert.deepEqual(fields.用户截图, [{file_token:"t1"},{file_token:"t3"},{file_token:"t4"}]);
      assert.deepEqual(fields.诊断日志, [{file_token:"t5"}]);
    },
  });
  const f = form();
  f.set("snapshot", report);
  f.set("consent", "true");
  const png = await sharp({create:{width:2,height:2,channels:3,background:"red"}}).png().toBuffer();
  for (let i = 0; i < 3; i++) f.append("screenshot", new Blob([new Uint8Array(png)], {type:"image/png"}));
  const data = await validate(f);
  await assert.rejects(submit(data), /interrupted/);
  const id = await submit(data);
  assert.deepEqual(names, ["-1.webp","-2.webp","-2.webp","-3.webp",".json"].map(s => id+s));
});
test("v2 preserves scoped actions and structured attempts, rejecting nested content", async (t) => {
  const { post, calls } = await fixture(t);
  const f = form();
  f.set("consent", "true");
  const request = { protocol: "responses", stream: true, input_count: 1, tool_count: 2,
    instructions_bytes: 42, input: [{ kind: "message", role: "user", bytes: 8 }] };
  const attempt = { event: "responses_attempt_receipt", ms: 8704, retry: 0,
    http_status: 429, error: "rate_limit", stage: "http", request,
    response: { received: false, output_count: 0, output: [] } };
  const data = { ...JSON.parse(report), schema_version: 2, turns: [{
    status: "failed", truncated: false, events: [
      { event: "ui_action", action: "send", view: "chat", ms: 0 }, attempt,
      { event: "run_failed", ms: 8706 },
    ],
  }] };
  const snapshot = JSON.stringify(data, null, 2);
  for (const invalid of [
    snapshot.replace('"user"', '"private"'),
    snapshot.replace('"send"', '"private"'),
    snapshot.replace('"bytes": 8', '"content": "private"'),
    snapshot.replace('"output": []', '"output": [{"kind":"message","text":"private"}]'),
  ]) {
    f.set("snapshot", invalid);
    assert.equal((await post(f)).status, 400);
  }
  assert.equal(calls.auth, 0);
  f.set("snapshot", snapshot);
  assert.equal((await post(f)).status, 200);
  assert.equal(await (calls.uploads[0].get("file") as File).text(), snapshot);
  assert.match(calls.records[0].错误类型, /rate_limit/);
});
test("origin and rate controls apply before delivery", async (t) => {
  const { post } = await fixture(t);
  const f = form();
  assert.equal((await post(f, "https://example.org")).status, 403);
  for (let i = 0; i < 10; i++) assert.equal((await post(f)).status, 200);
  assert.equal((await post(f)).status, 429);
});

test("v3 archives every selected turn, rejects private fields and keeps legacy limits separate", async t=>{
  const {post,calls}=await fixture(t);
  const f=form();
  const base={source:"runtime",ms:0,at_ms:100};
  const turns=[2,4].map((number,i)=>({
    run:i+1,number,log_count:140,ledger_count:0,started_at:100,finished_at:200,status:"succeeded",truncated:false,
    messages:[{role:"user",bytes:24,attachments:[],parts:[{kind:"text",bytes:24}]}],
    events:[
      {...base,event:"ui_action",action:"send",view:"chat"},
      {...base,event:"effective_profile",sandbox_mode:"workspace_write"},
      {...base,event:"tool_started",tool:"skill",skill:"planning",call:1},
      {...base,event:"tool_completed",tool:"skill",ok:true,call:1},
      {...base,event:"tool_blocked",error:"tool_blocked",tool:"shell",needs_approval:false},
      {...base,source:"action",event:"tool_action",tool:"shell",state:"denied",approval:7,call:2,risk:"high"},
      {...base,source:"approval",event:"approval",state:"denied",approval:7,call:2,risk:"high",scope:"once"},
      {...base,event:"responses_attempt_receipt",request:{protocol:"messages",input_count:17,input:Array(17).fill({kind:"message",role:"user",bytes:24}),stream:true,instructions_bytes:100,tool_count:1}},
      ...Array.from({length:134},(_,j)=>({...base,event:"responses_stream_event",sequence_number:j})),
    ],
  }));
  const snapshot=JSON.stringify({schema_version:3,app_version:"0.0.8",os:"windows",arch:"x86_64",turns});
  f.set("snapshot",snapshot);
  assert.equal((await post(f)).status,400);
  f.set("consent","true");
  for(const invalid of [snapshot.replace('"bytes":24','"text":"private"'),snapshot.replace('"planning"','"sk-private"'),snapshot.replace('"call":1','"call":1,"call":1')]){
    f.set("snapshot",invalid);
    assert.equal((await post(f)).status,400);
  }
  assert.equal(calls.auth,0);
  f.delete("snapshot");
  f.set("snapshot_gzip",packed(snapshot));
  assert.equal((await post(f)).status,200);
  f.delete("snapshot_gzip");
  f.set("snapshot",snapshot);
  assert.equal((await post(f)).status,200);
  assert.equal(calls.uploads.length,1);
  const file=calls.uploads[0].get("file") as File;
  assert.equal(file.type,"application/zip");
  assert.match(String(calls.uploads[0].get("file_name")),/\.zip$/);
  const zip=unzipSync(new Uint8Array(await file.arrayBuffer()));
  assert.deepEqual(Object.keys(zip).sort(),["environment.json","errors.jsonl","model-requests.jsonl","model-responses.jsonl","operations.jsonl","permissions.jsonl","runtime.jsonl","summary.json","tools.jsonl"]);
  const rows=(key:string)=>strFromU8(zip[key+".jsonl"]).trim().split("\n").map(s=>JSON.parse(s));
  assert.equal(rows("runtime").length,284);
  const decisions=rows("permissions").filter(row=>row.number===2 && row.approval===7);
  assert.deepEqual(decisions.map(r=>[r.event,r.call]),[["tool_action",2],["approval",2]]);
  assert.deepEqual(rows("operations").map(r=>r.number),[2,4]);
  assert.equal(rows("model-requests")[1].request.input.length,17);
  assert.equal(rows("tools")[0].skill,"planning");
  assert.equal(rows("tools")[1].ok,true);
  assert.equal(rows("errors")[0].tool,"shell");
  assert.equal(calls.records[0].诊断轮数,2);
});
