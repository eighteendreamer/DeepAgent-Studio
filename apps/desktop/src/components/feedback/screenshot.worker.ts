// Encode away from the UI thread so pasting a large screenshot doesn't stall typing.
async function encode(file: File) {
  const bitmap = await createImageBitmap(file);
  try {
    const { width, height } = bitmap;
    if (width * height > 24_000_000) return null;
    const scale = Math.min(1, 2560 / Math.max(width, height));
    const canvas = new OffscreenCanvas(
      Math.max(1, Math.round(width * scale)),
      Math.max(1, Math.round(height * scale)),
    );
    const context = canvas.getContext("2d");
    if (!context) return null;
    context.imageSmoothingQuality = "high";
    context.drawImage(bitmap, 0, 0, canvas.width, canvas.height);
    const blob = await canvas.convertToBlob({ type: "image/webp", quality: 0.9 });
    if (blob.type !== "image/webp" || !blob.size || blob.size > file.size * 0.9) return null;
    return new File([blob], "screenshot.webp", { type: blob.type });
  } finally {
    bitmap.close();
  }
}

self.onmessage = async ({ data }: MessageEvent<File>) => {
  self.postMessage(await encode(data).catch(() => null));
};
