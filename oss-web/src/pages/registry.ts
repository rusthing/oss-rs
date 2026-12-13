import type { ComponentType } from "react";
import { OverviewPage } from "@/features/OverviewPage";
import { BucketsPage } from "@/features/BucketsPage";
import { FilesPage } from "@/features/FilesPage";

export const PAGE_COMPONENTS: Record<string, ComponentType> = {
  overview: OverviewPage,
  buckets: BucketsPage,
  files: FilesPage,
};

export const PAGE_PERMS: Record<string, string> = {
  buckets: "GET:/oss/bucket/search/page",
  files: "GET:/oss/obj-ref/search/page-ex",
};

export const PAGE_PERM_EXCEPTIONS: Record<string, string> = {
  overview: "聚合页同时读取 GET:/oss/bucket 与 GET:/oss/obj-ref；由两个真实查询 URN 控制，无独立 overview URN",
};

export function isRegisteredComponent(component?: string): boolean {
  return Boolean(component && PAGE_COMPONENTS[component]);
}
