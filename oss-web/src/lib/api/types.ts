/**
 * 前端领域模型，契约来自 oss-api 的 `#[vo]` / `#[crud_dto]`。
 * u64（雪花 ID / 毫秒时间戳 / 文件大小）在 JSON 里都是字符串，不能 Number() 它们。
 */

export type Id = string;

export interface Ro<T> {
  result: number;
  msg?: string;
  code?: string;
  detail?: string;
  timestamp?: string;
  extra?: T;
}

/** 框架分页响应（PageRx），pageNum 从 1 开始。 */
export interface Page<T> {
  pageNum: string;
  total: string;
  list: T[];
}

export interface Bucket {
  id: Id;
  name: string;
  remark: string | null;
  enabled: boolean;
  createrId: Id;
  createMs: string;
  updaterId: Id;
  updateMs: string;
}

export interface OssObj {
  id: Id;
  path: string;
  size: string | null;
  hash: string | null;
  completed: boolean;
  createrId: Id;
  createMs: string;
  updaterId: Id;
  updateMs: string;
}

/** `/oss/obj-ref/search/page-ex` 返回的引用（带桶与物理对象信息）。 */
export interface FileRef {
  id: Id;
  objId: Id;
  bucketId: Id;
  name: string;
  ext: string | null;
  downloadUrl: string;
  previewUrl: string | null;
  enabled: boolean;
  createrId: Id;
  createMs: string;
  updaterId: Id;
  updateMs: string;
  ossBucket: Bucket;
  ossObj: OssObj;
}

export interface BucketInput {
  name: string;
  remark: string | null;
  enabled: boolean;
}

export interface BucketQuery {
  page?: number;
  size?: number;
  keyword?: string;
  orderBy?: string;
}

export interface FileQuery {
  bucketId?: Id;
  page?: number;
  size?: number;
  keyword?: string;
  orderBy?: string;
}
