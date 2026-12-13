import type { AdmMenuContract } from "@/lib/adm-contract";

/** 仅开发环境且 adm 不可达时使用；生产严格依赖 /adm/auth/me。 */
export const BUILTIN_MENUS: AdmMenuContract[] = [
  ["001", "overview", "总览", "/"],
  ["002", "buckets", "存储桶", "/buckets"],
  ["003", "files", "文件台", "/files"],
].map(([treeCode, code, name, path]) => ({
  id: `builtin-${code}`,
  appId: "oss",
  treeCode,
  code,
  name,
  path,
  component: code,
  linkType: 1,
  icon: code === "overview" ? "gauge" : code === "buckets" ? "database" : "files",
  keepAlive: false,
  visible: true,
  enabled: true,
}));

/** 总览需要同时读取桶列表与文件分页，因此两个查询 URN 都放行。 */
export const BUILTIN_PERM_URNS = ["GET:/oss/bucket", "GET:/oss/obj-ref"];
