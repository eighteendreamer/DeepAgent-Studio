import sharp from "sharp";
import { z } from "zod";
import { createHash } from "node:crypto";

export class Problem extends Error {
  status: number;
  constructor(code: string, status = 400) {
    super(code);
    this.status = status;
  }
}
const nonnegative = z.int().nonnegative();
const diagnostic = z.strictObject({
  schema_version: z.literal(1),
  app_version: z.string().regex(/^\d{1,5}\.\d{1,5}\.\d{1,5}$/),
  os: z.enum(["windows", "macos", "linux"]),
  turns: z
    .array(
      z.strictObject({
        status: z.enum(["succeeded", "failed", "cancelled", "interrupted", "unknown"]),
        truncated: z.boolean(),
        events: z
          .array(
            z.strictObject({
              event: z.enum([
                "run_started",
                "run_completed",
                "run_failed",
                "run_cancelled",
                "responses_request_started",
                "responses_attempt_receipt",
                "responses_failed",
                "responses_incomplete",
                "responses_completed",
                "tool_started",
                "tool_blocked",
                "tool_failed",
                "tool_completed",
              ]),
              ms: nonnegative,
              duration_ms: nonnegative.optional(),
              retry: nonnegative.optional(),
              error: z
                .enum([
                  "first_byte_timeout",
                  "timeout",
                  "stream_idle_timeout",
                  "response_body_idle_timeout",
                  "rate_limit",
                  "network",
                  "authentication",
                  "context_length",
                  "server_error",
                  "cancelled",
                  "other",
                ])
                .optional(),
            }),
          )
          .min(1)
          .max(120),
      }),
    )
    .min(1)
    .max(5),
});
const fields = z.strictObject({
  id: z.uuidv4(),
  kind: z.enum(["bug", "idea", "other"]),
  description: z.string().trim().min(1).max(2000),
  email: z.email().max(254).optional(),
  consent: z.enum(["true", "false"]),
});
export type Feedback = z.infer<typeof fields> & {
  images: File[];
  digest: string;
  report?: z.infer<typeof diagnostic>;
  snapshot?: string;
};
export async function validate(form: FormData): Promise<Feedback> {
  const data: Record<string, string> = Object.create(null);
  const images: File[] = [];
  for (const [key, v] of form) {
    if (key === "screenshot" && v instanceof File) {
      if (images.length >= 3 || !v.size || v.size > 5 * 1024 * 1024) throw new Problem("image");
      images.push(v);
    } else if (typeof v === "string" && !(key in data)) data[key] = v;
    else throw new Problem("invalid");
  }
  const { snapshot: wireSnapshot, ...raw } = data;
  // Multipart text fields normalize line endings to CRLF. Restore the Rust preview.
  const snapshot = wireSnapshot?.replace(/\r\n/g, "\n");
  const parsed = fields.safeParse(raw);
  if (!parsed.success) throw new Problem("invalid");
  const meta = parsed.data;
  if (
    (meta.consent === "true") !== (snapshot !== undefined) ||
    (snapshot !== undefined && meta.kind !== "bug")
  )
    throw new Problem("consent");
  let report;
  if (snapshot !== undefined) {
    if (Buffer.byteLength(snapshot) > 256 * 1024) throw new Problem("diagnostic");
    try {
      report = diagnostic.parse(JSON.parse(snapshot));
    } catch {
      throw new Problem("diagnostic");
    }
    // Preserve the preview bytes and reject hidden duplicate keys, including nested ones.
    const canonical = JSON.stringify(JSON.parse(snapshot), null, 2);
    if (canonical !== snapshot) throw new Problem("diagnostic");
  }
  const hash = createHash("sha256").update(JSON.stringify([meta, snapshot]));
  for (const image of images)
    hash.update(
      createHash("sha256")
        .update(new Uint8Array(await image.arrayBuffer()))
        .digest(),
    );
  return { ...meta, images, snapshot, report, digest: hash.digest("hex") };
}

// Decode only supported raster formats and strip source metadata and names before upload.
export async function cleanImage(file: File): Promise<Blob> {
  const buf = Buffer.from(await file.arrayBuffer());
  const mime = buf.subarray(0, 8).equals(Buffer.from("89504e470d0a1a0a", "hex"))
    ? "image/png"
    : buf[0] === 255 && buf[1] === 216 && buf[2] === 255
      ? "image/jpeg"
      : buf.toString("ascii", 0, 4) === "RIFF" && buf.toString("ascii", 8, 12) === "WEBP"
        ? "image/webp"
        : "";
  if (!mime || mime !== file.type) throw new Problem("image");
  try {
    const output = await sharp(buf, { limitInputPixels: 24_000_000, failOn: "warning" })
      .autoOrient()
      .webp({ quality: 92 })
      .toBuffer();
    if (output.length > 5 * 1024 * 1024) throw new Problem("image");
    return new Blob([new Uint8Array(output)], { type: "image/webp" });
  } catch {
    throw new Problem("image");
  }
}
