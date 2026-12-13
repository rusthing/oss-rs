import type { AppConfig, Authz } from "@/lib/app-config";
import { BUILTIN_MENUS, BUILTIN_PERM_URNS } from "@/components/layout/builtin-menus";

/** oss 外壳差异；请求前缀、文件通道和页面实现留在本仓。 */
export const appConfig: AppConfig = {
  code: "oss",
  scopeClass: "oss-federated",
  brandName: "对象存储",
  brandSubtitle: "存储桶 · 文件引用",
  footerName: "OSS",
  footerDescription: "桶 · 文件 · 预览 · 下载",
  commandBrand: "oss-web",
  shellPrefsKey: "oss.shell.collapsed",
  renderRootMenu: true,
  homePath: null,
  authzFallback: (userId: string, reason: string): Authz | null => {
    if (!import.meta.env.DEV) return null;
    return {
      userId,
      roles: [],
      perms: [],
      menus: BUILTIN_MENUS,
      permUrns: BUILTIN_PERM_URNS,
      scopes: [],
      loadedAt: String(Date.now()),
      ephemeral: true,
      reason,
    } as Authz;
  },
  authzNotice: (authz: Authz): string | null =>
    authz.ephemeral ? "adm 暂不可用，当前以开发内置菜单运行；联调动态菜单与权限请启动 adm-svr。" : null,
  headerAccessory: null,
  fullBleed: null,
};
