/// <reference types="vite/client" />

interface ImportMetaEnv {
  /** 接口前缀：开发 `/api`（Vite 反代），生产 `/oss-svr`（网关服务名前缀） */
  readonly VITE_API_BASE?: string;
  /** Vite 反代目标，默认 http://127.0.0.1:9840 */
  readonly VITE_PROXY_TARGET?: string;
  /** 页面挂载前缀，由 PUBLIC_BASE 注入 */
  readonly BASE_URL: string;
  /** `hash` = 用 hash 路由，免静态服务器 SPA 回退配置 */
  readonly VITE_ROUTER?: string;
  /** `required`（默认）或 `disabled`（仅开发免登录） */
  readonly VITE_AUTH_MODE?: "required" | "disabled";
  /** 认证接口前缀，生产通常是 `/adm-rs-svr` */
  readonly VITE_AUTH_BASE?: string;
}

interface ImportMeta {
  readonly env: ImportMetaEnv;
}
