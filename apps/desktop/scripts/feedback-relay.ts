import type { Plugin } from "vite";
import { Readable } from "node:stream";

const endpoint = "https://fsnode.pantoria.cn/api/v1/feedback";

/** The production service permits packaged WebView origins. Opted-in local dev
 * windows submit to their own Vite server. Only the feedback body goes upstream. */
export function feedbackRelay(): Plugin {
  return {
    name: "deepagent:feedback-relay",
    apply: "serve",
    configureServer(server) {
      if (server.config.env.VITE_FEEDBACK_URL !== endpoint) return;
      server.middlewares.use(async (req, res, next) => {
        if (req.url !== "/api/v1/feedback") return next();
        const fail = (status: number, error: string) => {
          res.writeHead(status, { "Content-Type": "application/json", "Cache-Control": "no-store" });
          res.end(JSON.stringify({ error }));
        };
        const host = req.headers.host;
        if (
          !host ||
          !/^(localhost|127\.0\.0\.1|\[::1\]):\d+$/.test(host) ||
          !["127.0.0.1", "::1", "::ffff:127.0.0.1"].includes(req.socket.remoteAddress ?? "") ||
          req.headers.origin !== `http://${host}`
        )
          return fail(403, "origin");
        if (req.method !== "POST") return fail(405, "method");
        const type = req.headers["content-type"] ?? "";
        if (!/^multipart\/form-data;\s*boundary=/i.test(type)) return fail(415, "invalid");
        const length = Number(req.headers["content-length"]);
        if (!Number.isSafeInteger(length) || length < 1 || length > 16 * 1024 * 1024)
          return fail(413, "size");
        const signal = AbortSignal.timeout(85_000);
        try {
          const init = {
            method: "POST",
            redirect: "error",
            signal,
            headers: { "content-type": type, "content-length": String(length) },
            body: Readable.toWeb(req) as ReadableStream<Uint8Array>,
            duplex: "half",
          } as const;
          const response = await fetch(endpoint, init);
          const payload = await response.text();
          res.writeHead(response.status, { "Content-Type": "application/json", "Cache-Control": "no-store" });
          res.end(payload);
        } catch {
          fail(signal.aborted ? 504 : 502, signal.aborted ? "timeout" : "network");
        }
      });
    },
  };
}
