import { createServer, type IncomingMessage } from "node:http";
import { DatabaseSync } from "node:sqlite";
import { isIP } from "node:net";
import { receiver } from "./feedback.ts";
import { feishu, type Config } from "./feishu.ts";
import { Problem, validate } from "./validation.ts";

const maxBytes = 16 * 1024 * 1024;
async function readForm(req: IncomingMessage) {
  const type = req.headers["content-type"] ?? "";
  if (!/^multipart\/form-data;/i.test(type)) throw new Problem("invalid", 415);
  if (Number(req.headers["content-length"]) > maxBytes) throw new Problem("size", 413);
  const chunks: Buffer[] = [];
  let size = 0;
  for await (const chunk of req) {
    size += chunk.length;
    if (size > maxBytes) throw new Problem("size", 413);
    chunks.push(chunk);
  }
  try {
    return await new Response(Buffer.concat(chunks), { headers: { "content-type": type } }).formData();
  } catch {
    throw new Problem("invalid");
  }
}
export function createFeedbackServer(
  config: Config,
  db: DatabaseSync,
  origins: string[],
  transport: typeof fetch = fetch,
  trustProxy = false,
) {
  const submit = receiver(db, feishu(config, transport));
  const attempts = new Map<string, number>();
  let active = 0,
    minute = -1,
    total = 0;
  const server = createServer({ requestTimeout: 30_000, headersTimeout: 10_000 }, async (req, res) => {
    res.setHeader("Cache-Control", "no-store");
    res.setHeader("Content-Type", "application/json");
    const reply = (status: number, data: unknown) => {
      res.writeHead(status);
      res.end(JSON.stringify(data));
    };
    if (req.url === "/healthz" && req.method === "GET") return reply(200, { ok: true });
    if (req.url !== "/api/v1/feedback") return reply(404, { error: "not_found" });
    const origin = req.headers.origin;
    if (origin && !origins.includes(origin)) return reply(403, { error: "origin" });
    if (origin) {
      res.setHeader("Access-Control-Allow-Origin", origin);
      res.setHeader("Vary", "Origin");
    }
    if (req.method === "OPTIONS") {
      res.setHeader("Access-Control-Allow-Methods", "POST");
      res.setHeader("Access-Control-Allow-Headers", "Content-Type");
      res.writeHead(204);
      res.end();
      return;
    }
    if (req.method !== "POST") return reply(405, { error: "method" });
    const now = Math.floor(Date.now() / 60_000);
    if (now !== minute) {
      attempts.clear();
      total = 0;
      minute = now;
    }
    const forwarded = req.headers["x-real-ip"];
    const ip =
      trustProxy && typeof forwarded === "string" && isIP(forwarded)
        ? forwarded
        : (req.socket.remoteAddress ?? "unknown");
    const count = attempts.get(ip) ?? 0;
    if (count >= 10 || total >= 60 || active >= 6) return reply(429, { error: "busy" });
    attempts.set(ip, count + 1);
    total++;
    active++;
    try {
      const data = await validate(await readForm(req));
      const number = await submit(data);
      reply(200, { feedbackId: number });
    } catch (e) {
      const error = e instanceof Problem ? e : new Problem("internal", 500);
      reply(error.status, { error: error.message });
    } finally {
      active--;
    }
  });
  const sweep = () => db.prepare("DELETE FROM receipts WHERE updated < ?").run(Date.now() - 7 * 86400000);
  sweep();
  const cleanup = setInterval(sweep, 3600000).unref();
  server.on("close", () => clearInterval(cleanup));
  return server;
}
