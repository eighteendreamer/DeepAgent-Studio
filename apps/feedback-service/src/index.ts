import { DatabaseSync } from "node:sqlite";
import { mkdirSync } from "node:fs";
import { createFeedbackServer } from "./server.ts";

function required(name: string) {
  const value = process.env[name]?.trim();
  if (!value) throw new Error(`Missing ${name}`);
  return value;
}
const config = {
  appId: required("FEISHU_APP_ID"),
  secret: required("FEISHU_APP_SECRET"),
  base: required("FEISHU_BASE_APP_TOKEN"),
  table: required("FEISHU_TABLE_ID"),
};
const origins = (
  process.env.ALLOWED_ORIGINS ?? "http://tauri.localhost,https://tauri.localhost,tauri://localhost"
)
  .split(",")
  .map((v) => v.trim());
const port = Number(process.env.PORT ?? 8787);
const host = process.env.HOST ?? "127.0.0.1";
mkdirSync("data", { recursive: true, mode: 0o700 });
const db = new DatabaseSync("data/feedback.db");
const server = createFeedbackServer(config, db, origins, fetch, process.env.TRUST_PROXY === "1");
server.listen(port, host, () => console.log(`Feedback ready on ${host}:${port}`));
for (const signal of ["SIGTERM", "SIGINT"]) process.once(signal, () => server.close(() => db.close()));
