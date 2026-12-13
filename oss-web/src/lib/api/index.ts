/**
 * oss-svr 接口集合。路径与 `#[router(crud)]` / 手写文件路由一致：
 * - 桶：`/oss/bucket/*`（search/page、search/list、POST/PUT、DELETE）
 * - 引用：`/oss/obj-ref/*`（search/page-ex 带桶与对象信息）
 * - 文件：`/oss/file/upload/{bucket}`、`/oss/file/download/{id}`、`/oss/file/preview/{id}`
 */
import { authHeaders, handleUnauthorized } from "@/lib/auth-core";
import { API_BASE, ApiError, apiUrl, request } from "./http";
import type {
  Bucket,
  BucketInput,
  BucketQuery,
  FileQuery,
  FileRef,
  Id,
  Page,
  Ro,
} from "./types";

function pageQuery(query: BucketQuery | FileQuery) {
  const { page = 1, size = 20, keyword, orderBy = "create_ms:desc", ...rest } = query;
  // 检索器只认列名（snake_case），前端的 bucketId 必须翻译成 bucket_id，
  // 否则筛选参数会被静默丢弃，页面看起来「选了桶」实际列的是全库文件。
  const filters: Record<string, string | number | boolean | null | undefined> = {};
  for (const [key, value] of Object.entries(rest)) {
    if (key === "bucketId") {
      if (value) filters.bucket_id = value;
    } else {
      filters[key] = value;
    }
  }
  return { ...filters, _page: page, _size: size, _keyword: keyword, _orderBy: orderBy };
}

export const buckets = {
  page: (query: BucketQuery = {}) =>
    request<Page<Bucket>>("/oss/bucket/search/page", { query: pageQuery(query) }),

  list: async (): Promise<Bucket[]> =>
    (await request<Bucket[]>("/oss/bucket/search/list", {
      query: { _size: 200, _orderBy: "name:asc" },
    })) ?? [],

  create: (input: BucketInput) => request<Bucket>("/oss/bucket", { method: "POST", body: input }),

  update: (id: Id, input: BucketInput) =>
    request<Bucket>("/oss/bucket", { method: "PUT", body: { ...input, id } }),

  remove: (id: Id) => request<null>(`/oss/bucket/${id}`, { method: "DELETE" }),

  /** 删桶并清掉桶下引用；物理对象失去所有引用后由服务端孤儿任务回收。 */
  removeCascade: (id: Id) =>
    request<Bucket>(`/oss/bucket/cascade/${id}`, { method: "DELETE" }),
};

export const files = {
  page: (query: FileQuery = {}) =>
    request<Page<FileRef>>("/oss/obj-ref/search/page-ex", { query: pageQuery(query) }),

  remove: (id: Id) => request<null>(`/oss/obj-ref/${id}`, { method: "DELETE" }),

  downloadUrl: (ref: FileRef) => apiUrl(ref.downloadUrl),

  previewUrl: (ref: FileRef) => (ref.previewUrl ? apiUrl(ref.previewUrl) : null),
};

export interface UploadOptions {
  onProgress?: (ratio: number) => void;
  signal?: AbortSignal;
}

/**
 * 上传文件。multipart 字段顺序有硬约束：`fileName` / `hash` / `size` 必须先到，
 * `file` 必须最后。这里不传指纹，让服务端按实际收到的字节算 SHA-256 并去重，
 * 避免大文件在浏览器里再读一遍。进度走 XHR（fetch 没有上传进度事件）。
 */
export function uploadFile(
  bucket: string,
  file: File,
  { onProgress, signal }: UploadOptions = {},
): Promise<FileRef> {
  return new Promise<FileRef>((resolve, reject) => {
    const form = new FormData();
    form.append("fileName", file.name);
    form.append("file", file, file.name);

    const xhr = new XMLHttpRequest();
    xhr.open("POST", `${API_BASE}/oss/file/upload/${encodeURIComponent(bucket)}`);
    xhr.withCredentials = true;
    for (const [key, value] of Object.entries(authHeaders())) xhr.setRequestHeader(key, value);

    const onAbort = () => xhr.abort();
    const cleanup = () => signal?.removeEventListener("abort", onAbort);
    signal?.addEventListener("abort", onAbort, { once: true });

    xhr.upload.onprogress = (event) => {
      if (event.lengthComputable) onProgress?.(event.loaded / event.total);
    };

    xhr.onload = () => {
      cleanup();
      let payload: Ro<FileRef> | null = null;
      try {
        payload = xhr.responseText ? (JSON.parse(xhr.responseText) as Ro<FileRef>) : null;
      } catch {
        payload = null;
      }
      if (xhr.status === 401) handleUnauthorized();
      if (xhr.status === 200 && payload?.result === 1 && payload.extra) {
        onProgress?.(1);
        resolve(payload.extra);
        return;
      }
      reject(
        new ApiError(
          payload?.msg || payload?.detail || `上传失败（HTTP ${xhr.status}）`,
          { status: xhr.status, result: payload?.result, code: payload?.code, detail: payload?.detail },
        ),
      );
    };

    xhr.onerror = () => {
      cleanup();
      reject(new ApiError("上传中断：无法连接到对象存储服务", { status: 0 }));
    };
    xhr.onabort = () => {
      cleanup();
      reject(new DOMException("上传已取消", "AbortError"));
    };

    xhr.send(form);
    if (signal?.aborted) onAbort();
  });
}

export { API_BASE, ApiError, apiUrl };
export * from "./types";
