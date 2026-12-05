/** 展示层格式化：后端返回的 u64 是字符串，只在展示时转成 Number。 */

export function formatBytes(value: string | number | null | undefined): string {
  if (value === null || value === undefined || value === "") return "—";
  const bytes = Number(value);
  if (!Number.isFinite(bytes) || bytes < 0) return "—";
  if (bytes < 1024) return `${bytes} B`;
  const units = ["KB", "MB", "GB", "TB", "PB"];
  let size = bytes / 1024;
  let index = 0;
  while (size >= 1024 && index < units.length - 1) {
    size /= 1024;
    index += 1;
  }
  return `${size >= 10 ? size.toFixed(1) : size.toFixed(2)} ${units[index]}`;
}

export function formatTime(ms: string | number | null | undefined): string {
  if (!ms) return "—";
  const time = Number(ms);
  if (!Number.isFinite(time) || time <= 0) return "—";
  const date = new Date(time);
  if (Number.isNaN(date.getTime())) return "—";
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())} ${pad(date.getHours())}:${pad(date.getMinutes())}`;
}

export function shortId(id: string | number | null | undefined, head = 6, tail = 4): string {
  if (!id) return "—";
  const text = String(id);
  return text.length > head + tail + 1 ? `${text.slice(0, head)}…${text.slice(-tail)}` : text;
}

export function fileKind(name: string, ext?: string | null): "image" | "video" | "audio" | "pdf" | "text" | "file" {
  const suffix = (ext || name.split(".").pop() || "").toLowerCase();
  if (["png", "jpg", "jpeg", "gif", "webp", "bmp", "svg", "avif"].includes(suffix)) return "image";
  if (["mp4", "webm", "mov", "m4v", "mkv"].includes(suffix)) return "video";
  if (["mp3", "wav", "ogg", "flac", "m4a", "aac"].includes(suffix)) return "audio";
  if (suffix === "pdf") return "pdf";
  if (["txt", "md", "csv", "json", "log", "xml", "html", "css", "js", "ts", "yaml", "yml"].includes(suffix)) return "text";
  return "file";
}
