/**
 * oss 业务请求适配：通用 Ro/认证/错误处理来自 kit `lib/http.ts`，
 * 这里只保留 oss VO 的 URL 补全与旧导入出口。
 */
import { API_BASE, ApiError, request } from "@/lib/http";

export { API_BASE, ApiError, request };

/** VO 里的 download_url / preview_url 是后端路由，补上当前环境的服务前缀。 */
export function apiUrl(path: string): string {
  if (/^https?:\/\//i.test(path)) return path;
  if (!path.startsWith("/")) return `${API_BASE}/${path}`;
  if (path.startsWith(`${API_BASE}/`)) return path;
  return `${API_BASE}${path}`;
}
