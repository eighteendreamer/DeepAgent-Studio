// Mounted exclusively by compose.local.yaml. This fixture has no upstream network transport.
import { DatabaseSync } from "node:sqlite";
import { createHash, randomUUID } from "node:crypto";
import { createFeedbackServer } from "../src/server.ts";
import { unzipSync, strFromU8 } from "fflate";

const simulate: typeof fetch = async (url, init) => {
  const request = new Request(url, init);
  const route = new URL(request.url);
  if (request.method !== "POST") throw Error("Unexpected method");
  if (route.href === "https://accounts.feishu.cn/oauth/v3/token") {
    const form = await request.formData();
    if (form.get("client_id") !== "local" || form.get("grant_type") !== "client_credentials") throw Error();
    return Response.json({ code: 0, access_token: "simulation", expires_in: 7200 });
  }
  if (
    route.origin !== "https://open.feishu.cn" ||
    request.headers.get("authorization") !== "Bearer simulation"
  )
    throw Error();
  if (route.pathname === "/open-apis/drive/v1/medias/upload_all") {
    const form = await request.formData();
    const file = form.get("file");
    if (
      !(file instanceof File) ||
      String(file.size) !== form.get("size") ||
      form.get("parent_node") !== "local"
    )
      throw Error();
    const isReport = file.type === "application/json" || file.type==="application/zip";
    if (form.get("parent_type") !== (isReport ? "bitable_file" : "bitable_image")) throw Error();
    if (isReport) {
      const text = file.type==="application/zip"
        ? strFromU8(unzipSync(new Uint8Array(await file.arrayBuffer()))["summary.json"])
        : await file.text();
      console.log(
        JSON.stringify({
          simulation: "report",
          turns: JSON.parse(text).turns.length,
          sha256: createHash("sha256").update(text).digest("hex"),
        }),
      );
    } else {
      if (file.type !== "image/webp") throw Error();
      console.log(JSON.stringify({ simulation: "image" }));
    }
    return Response.json({ code: 0, data: { file_token: randomUUID() } });
  }
  if (
    route.pathname !== "/open-apis/bitable/v1/apps/local/tables/test/records" ||
    !route.searchParams.get("client_token")
  )
    throw Error();
  const { fields } = await request.json();
  if (Boolean(fields.诊断日志) !== fields.附带诊断) throw Error();
  console.log(
    JSON.stringify({
      simulation: "receipt",
      id: fields.反馈编号,
      images: fields.用户截图?.length ?? 0,
      turns: fields.诊断轮数,
    }),
  );
  return Response.json({ code: 0, data: { record: { record_id: randomUUID() } } });
};
const db = new DatabaseSync("data/local.db");
const server = createFeedbackServer(
  { appId: "local", secret: "simulation", base: "local", table: "test" },
  db,
  ["http://localhost:1420", "http://127.0.0.1:1420"],
  simulate,
  true,
);
server.listen(8787, "0.0.0.0", () => console.log("LOCAL ONLY | simulated Feishu delivery"));
for (const signal of ["SIGTERM", "SIGINT"]) process.once(signal, () => server.close(() => db.close()));
