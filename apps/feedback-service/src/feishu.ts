import { Problem } from "./validation.ts";

export type Config = { appId: string; secret: string; base: string; table: string };
const api = "https://open.feishu.cn/open-apis";
export function feishu(config: Config, transport: typeof fetch = fetch) {
  let cached: { token: string; until: number } | undefined;
  let refreshing: Promise<string> | undefined;
  async function request(stage: string, url: string, body: BodyInit, token?: string) {
    try {
      const headers = new Headers();
      if (token) headers.set("Authorization", `Bearer ${token}`);
      if (typeof body === "string") headers.set("Content-Type", "application/json; charset=utf-8");
      const res = await transport(url, {
        method: "POST",
        redirect: "error",
        body,
        headers,
        signal: AbortSignal.timeout(12_000),
      });
      const result = await res.json();
      if (!res.ok || result?.code !== 0) {
        if (res.status === 401 || [99991663, 99991668, 99991671].includes(result?.code)) cached = undefined;
        console.warn("Feishu", stage, res.status, Number(result?.code) || 0);
        throw new Error();
      }
      return result;
    } catch {
      throw new Problem(stage, 502);
    }
  }
  async function refresh() {
    const result = await request(
      "auth",
      "https://accounts.feishu.cn/oauth/v3/token",
      new URLSearchParams({
        grant_type: "client_credentials",
        client_id: config.appId,
        client_secret: config.secret,
      }),
    );
    if (!result.access_token || !result.expires_in) throw new Problem("auth", 502);
    cached = { token: result.access_token, until: Date.now() + 1000 * (Number(result.expires_in) - 120) };
    return cached.token;
  }
  async function auth() {
    if (cached && cached.until > Date.now()) return cached.token;
    return (refreshing ??= refresh().finally(() => {
      refreshing = undefined;
    }));
  }
  return {
    async upload(file: Blob, name: string) {
      const form = new FormData();
      form.set("file_name", name);
      form.set("parent_type", file.type.startsWith("image/") ? "bitable_image" : "bitable_file");
      form.set("parent_node", config.base);
      form.set("extra", JSON.stringify({ drive_route_token: config.base }));
      form.set("size", String(file.size));
      form.set("file", file, name);
      const result = await request("upload", `${api}/drive/v1/medias/upload_all`, form, await auth());
      const token = result.data?.file_token;
      if (typeof token !== "string" || !token) throw new Problem("upload", 502);
      return token;
    },
    async create(id: string, fields: Record<string, unknown>) {
      const url = `${api}/bitable/v1/apps/${encodeURIComponent(config.base)}/tables/${encodeURIComponent(config.table)}/records?client_token=${id}`;
      const result = await request("record", url, JSON.stringify({ fields }), await auth());
      if (!result.data?.record?.record_id) throw new Problem("record", 502);
    },
  };
}
