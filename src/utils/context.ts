import type { Review } from "../types/chat";

export function byteSize(bytes: number): string {
  if (bytes < 1024) return bytes + " B";
  const divisor = bytes >= 1024 * 1024 ? 1024 * 1024 : 1024;
  return Number((bytes / divisor).toFixed(1)) + (divisor === 1024 ? " KiB" : " MiB");
}

// Only the display changes here. Rust reassembles and authorizes the
// exact plan, including the byte limits, at the start of each run.
export function budget(review: Review, excluded: string[] = []) {
  let { bytes, imageBytes } = review;
  let issue = false;
  const ignored = new Set(excluded);
  for (const part of review.history) {
    if (ignored.has(part.id)) {
      bytes -= part.bytes;
      imageBytes -= part.imageBytes;
    } else if (part.issue) issue = true;
  }
  const over = bytes > review.limit || imageBytes > review.imageLimit;
  return { bytes, imageBytes, over, blocked: issue || over };
}
