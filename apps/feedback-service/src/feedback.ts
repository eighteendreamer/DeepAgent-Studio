import { DatabaseSync } from "node:sqlite";
import { cleanImage, Problem, type Feedback } from "./validation.ts";
import type { feishu } from "./feishu.ts";
import { diagnosticZip } from "./bundle.ts";

function serialQueue() {
  let tail = Promise.resolve();
  return <T>(job: () => Promise<T>) => {
    const result = tail.then(job);
    tail = result.then(() => {}, () => {});
    return result;
  };
}

// Single-process service, one writer per table. Only receipts and in-progress upload references persist.
export function receiver(db: DatabaseSync, client: ReturnType<typeof feishu>) {
  db.exec(`CREATE TABLE IF NOT EXISTS receipts (
    id TEXT PRIMARY KEY, digest TEXT NOT NULL, updated INTEGER NOT NULL,
    tokens TEXT NOT NULL DEFAULT '[]', done INTEGER NOT NULL DEFAULT 0)`);
  const find = db.prepare("SELECT digest,tokens,done FROM receipts WHERE id=?");
  const insert = db.prepare("INSERT INTO receipts (id,digest,updated) VALUES (?,?,?)");
  const save = db.prepare("UPDATE receipts SET tokens=?,updated=?,done=? WHERE id=?");
  const pending = new Map<string, { digest: string; promise: Promise<string> }>();
  // Overlap independent stages without concurrent writes to the same table or media API.
  const prepare = serialQueue();
  const upload = serialQueue();
  const write = serialQueue();
  async function deliver(data: Feedback) {
    const { id, digest, kind, email, description, snapshot, report } = data;
    const number = "FB-" + id.replaceAll("-", "").slice(0, 16).toUpperCase();
    const row = find.get(id);
    if (row && row.digest !== digest) throw new Problem("conflict", 409);
    if (row?.done) return number;
    const tokens: string[] = JSON.parse(String(row?.tokens ?? "[]"));
    const count = data.images.length;
    const needsFiles = tokens.length < count + (report ? 1 : 0);
    const files = needsFiles
      ? await prepare(async () => {
        const pendingImages = data.images.slice(tokens.length);
        const files: { blob: Blob; name: string }[] = [];
        // Keep peak decoder memory bounded even for several simultaneous reports.
        for (let i = 0; i < pendingImages.length; i += 2) {
          const batch = await Promise.allSettled(pendingImages.slice(i, i + 2).map(cleanImage));
          for (const result of batch) {
            if (result.status === "rejected") throw result.reason;
            files.push({ blob: result.value, name: `${number}-${tokens.length + files.length + 1}.webp` });
          }
        }
        if (report?.schema_version === 3)
          files.push({ blob: diagnosticZip(report), name: `${number}.zip` });
        else if (snapshot)
          files.push({ blob: new Blob([snapshot], { type: "application/json" }), name: `${number}.json` });
        return files;
      })
      : [];
    if (!row) insert.run(id, digest, Date.now());
    if (files.length) {
      await upload(async () => {
        for (const { blob, name } of files) {
          tokens.push(await client.upload(blob, name));
          save.run(JSON.stringify(tokens), Date.now(), 0, id);
        }
      });
    }
    const fields: Record<string, unknown> = {
      反馈编号: number,
      反馈类型: { bug: "问题反馈", idea: "功能建议", other: "其他" }[kind],
      问题描述: description,
      处理状态: "待处理",
      附带诊断: !!report,
      诊断轮数: report?.turns.length ?? 0,
    };
    if (email) fields.联系方式 = email;
    if (count) fields.用户截图 = tokens.slice(0, count).map((file_token) => ({ file_token }));
    if (report) {
      fields.诊断日志 = [{ file_token: tokens[count] }];
      fields.软件版本 = report.app_version;
      fields.操作系统 = report.os;
      const errors = report.turns.flatMap((turn) =>
        turn.events.flatMap(
          (event) =>
            event.error ??
            (["run_failed", "tool_failed", "tool_blocked", "responses_failed"].includes(event.event)
              ? event.event
              : []),
        ),
      );
      if (errors.length) fields.错误类型 = [...new Set(errors)].join(", ");
    }
    await write(() => client.create(id, fields));
    save.run("[]", Date.now(), 1, id);
    return number;
  }
  return (data: Feedback) => {
    const existing = pending.get(data.id);
    if (existing) {
      if (existing.digest !== data.digest) throw new Problem("conflict", 409);
      return existing.promise;
    }
    if (pending.size >= 4) throw new Problem("busy", 429);
    const promise = deliver(data).finally(() => pending.delete(data.id));
    pending.set(data.id, { digest: data.digest, promise });
    return promise;
  };
}
