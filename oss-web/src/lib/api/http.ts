/**
 * HTTP 基座：oss-svr 的响应统一包在 `Ro<T>` 里。
 * 请求头按认证模式处理：required 模式只靠adm下发的 HttpOnly Cookie，
 * disabled 模式固定带 `X-User-Id: 0`（本地直连 oss-svr 时用）。
 */
import { authHeaders, handleUnauthorized } from "../auth-core";
import type { Ro } from "./types";

const RAW_API_BASE = (import.meta.env.VITE_API_BASE ?? "").trim();
export const API_BASE = (RAW_API_BASE || "/api").replace(/\/+$/, "");

export class ApiError extends Error {
  readonly status: number;
  readonly result?: number;
  readonly code?: string;

  constructor(message: string, status: number, result?: number, code?: string) {
    super(message);
    this.name = "ApiError";
    this.status = status;
    this.result = result;
    this.code = code;
  }

  get isNetworkError() {
    return this.status === 0;
  }

  get isAuthError() {
    return this.status === 401 || this.status === 403;
  }
}

function errorText(response: Response, payload: Ro<unknown> | null): string {
  if (response.status === 401) return "登录状态已失效，请重新登录后再试";
  if (response.status === 403) return "当前操作人没有权限执行该操作";
  if (response.status >= 500) return payload?.msg || `服务端异常（HTTP ${response.status}）`;
  return payload?.msg || payload?.detail || payload?.code || `请求失败（HTTP ${response.status}）`;
}

/** VO 里的 download_url / preview_url 是后端路由；补上当前环境的服务前缀。 */
export function apiUrl(path: string): string {
  if (/^https?:\/\//i.test(path)) return path;
  if (!path.startsWith("/")) return `${API_BASE}/${path}`;
  if (path.startsWith(`${API_BASE}/`)) return path;
  return `${API_BASE}${path}`;
}

type QueryValue = string | number | boolean | null | undefined;

export interface RequestOptions {
  method?: "GET" | "POST" | "PUT" | "DELETE";
  query?: Record<string, QueryValue>;
  body?: unknown;
  signal?: AbortSignal;
  timeoutMs?: number;
}

function buildUrl(path: string, query?: Record<string, QueryValue>) {
  const url = `${API_BASE}${path}`;
  if (!query) return url;
  const params = new URLSearchParams();
  for (const [key, value] of Object.entries(query)) {
    if (value === undefined || value === null || value === "") continue;
    params.set(key, String(value));
  }
  const qs = params.toString();
  return qs ? `${url}?${qs}` : url;
}

export async function request<T>(path: string, options: RequestOptions = {}): Promise<T> {
  const { method = "GET", query, body, signal, timeoutMs = 20_000 } = options;
  const timeout = AbortSignal.timeout(timeoutMs);
  const composed = signal ? AbortSignal.any([signal, timeout]) : timeout;

  let response: Response;
  try {
    response = await fetch(buildUrl(path, query), {
      method,
      signal: composed,
      credentials: "include",
      headers: {
        Accept: "application/json",
        ...authHeaders(),
        ...(body === undefined ? {} : { "Content-Type": "application/json" }),
      },
      body: body === undefined ? undefined : JSON.stringify(body),
    });
  } catch (error) {
    if (error instanceof DOMException && error.name === "AbortError") throw error;
    throw new ApiError("无法连接到对象存储服务", 0);
  }

  if (response.status === 401) handleUnauthorized();

  const text = await response.text();
  let payload: Ro<T> | null = null;
  if (text) {
    try {
      payload = JSON.parse(text) as Ro<T>;
    } catch {
      payload = null;
    }
  }

  if (!payload) {
    if (response.ok) return undefined as T;
    throw new ApiError(
      `服务返回了非 JSON 响应（HTTP ${response.status}），检查 ${API_BASE}/oss/* 是否被反代到 oss-svr`,
      response.status,
    );
  }

  if (!response.ok || payload.result !== 1) {
    throw new ApiError(
      errorText(response, payload as Ro<unknown>),
      response.status,
      payload.result,
      payload.code,
    );
  }
  return payload.extra as T;
}
