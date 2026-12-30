/** Early UI feedback only. The backend validates the original raster bytes. */
export function validateComposerImage(file: Pick<File, "type" | "size">): void {
  const mime = file.type.toLowerCase();
  if (!["image/jpeg", "image/png", "image/gif", "image/webp"].includes(mime)) {
    throw new Error("Only JPEG, PNG, GIF, and WebP images are supported.");
  }
  if (file.size <= 0 || file.size > 32 * 1024 * 1024) {
    throw new Error("The image cannot be empty or larger than 32 MiB.");
  }
}
