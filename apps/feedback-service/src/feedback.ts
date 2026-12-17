import { DatabaseSync } from "node:sqlite";
import { cleanImage, Problem, type Feedback } from "./validation.ts";
import type { feishu } from "./feishu.ts";
import { diagnosticZip } from "./bundle.ts";

// Single-process service, one writer per table. Only receipts and in-progress upload references persist.
export function receiver(db: DatabaseSync, client: ReturnType<typeof feishu>) {
  db.exec(`CREATE TABLE IF NOT EXISTS receipts (
    id TEXT PRIMARY KEY, digest TEXT NOT NULL, updated INTEGER NOT NULL,
    tokens TEXT NOT NULL DEFAULT '[]', done INTEGER NOT NULL DEFAULT 0)`);
  const find = db.prepare("SELECT digest,tokens,done FROM receipts WHERE id=?");
  const save = db.prepare("UPDATE receipts SET tokens=?,updated=?,done=? WHERE id=?");
  const pending = new Map<string, { digest: string; promise: Promise<string> }>();
  let writer = Promise.resolve();
  async function deliver(data: Feedback) {
    const { id, digest, kind, email, description, snapshot, report } = data;
    const number = "FB-" + id.replaceAll("-", "").slice(0, 16).toUpperCase();
    const row = find.get(id);
    if (row && row.digest !== digest) throw new Problem("conflict", 409);
    if (row?.done) return number;
    const images: Blob[] = [];
    for (const file of data.images) images.push(await cleanImage(file));
    const tokens: string[] = JSON.parse(String(row?.tokens ?? "[]"));
    if (!row)
      db.prepare("INSERT INTO receipts (id,digest,updated) VALUES (?,?,?)").run(id, digest, Date.now());
    const files = images.map((blob, i) => ({ blob, name: `${number}-${i + 1}.webp` }));
    if (report?.schema_version===3)
      files.push({blob:diagnosticZip(report),name:`${number}.zip`});
    else if (snapshot)
      files.push({ blob: new Blob([snapshot], { type: "application/json" }), name: `${number}.json` });
    for (const { blob, name } of files.slice(tokens.length)) {
      tokens.push(await client.upload(blob, name));
      save.run(JSON.stringify(tokens), Date.now(), 0, id);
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
    if (images.length) fields.用户截图 = tokens.slice(0, images.length).map((file_token) => ({ file_token }));
    if (report) {
      fields.诊断日志 = [{ file_token: tokens[images.length] }];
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
    await client.create(id, fields);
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
    const promise = writer.then(() => deliver(data)).finally(() => pending.delete(data.id));
    writer = promise.then(
      () => {},
      () => {},
    );
    pending.set(data.id, { digest: data.digest, promise });
    return promise;
  };
}
