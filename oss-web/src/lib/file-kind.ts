/** 文件扩展名 → 预览与图标类型（oss 业务语义，不进 kit）。 */

export function fileKind(name: string, ext?: string | null): "image" | "video" | "audio" | "pdf" | "text" | "file" {
  const suffix = (ext || name.split(".").pop() || "").toLowerCase();
  if (["png", "jpg", "jpeg", "gif", "webp", "bmp", "svg", "avif"].includes(suffix)) return "image";
  if (["mp4", "webm", "mov", "m4v", "mkv"].includes(suffix)) return "video";
  if (["mp3", "wav", "ogg", "flac", "m4a", "aac"].includes(suffix)) return "audio";
  if (suffix === "pdf") return "pdf";
  if (["txt", "md", "csv", "json", "log", "xml", "html", "css", "js", "ts", "yaml", "yml"].includes(suffix)) return "text";
  return "file";
}
