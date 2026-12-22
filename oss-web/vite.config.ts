import { defineConfig, loadEnv } from "vite";
import react from "@vitejs/plugin-react";
import tailwindcss from "@tailwindcss/vite";
import { federation } from "@module-federation/vite";
import { fileURLToPath, URL } from "node:url";
import { scopeUtilities } from "./vite-plugin-scope-utilities.mjs";

/**
 * 开发期把 `/api`（或 `/oss-svr`）反代到 oss-svr（默认 127.0.0.1:9840，见 oss-svr.toml），
 * 并剥掉第一段前缀 —— 后端真实路径是 `/oss/bucket/...`，不带代理前缀。
 *
 * 换后端地址：VITE_PROXY_TARGET=http://10.0.0.7:9840 pnpm dev
 *
 * 部署到子路径时 PUBLIC_BASE 必须与 nginx / gatex 的静态 location 一字不差，
 * 否则 `/assets/*.js` 会 404：
 *   PUBLIC_BASE=/oss-web/ pnpm build
 */
export default defineConfig(({ mode }) => {
  const env = loadEnv(mode, process.cwd(), "");
  const base = env.PUBLIC_BASE?.trim() || "/";
  const sharedReact = { singleton: true, allowNodeModulesSuffixMatch: true } as const;
  const proxyTarget = env.VITE_PROXY_TARGET?.trim() || "http://127.0.0.1:9840";

  return {
    base,
    plugins: [
      federation({
        name: "oss-web",
        filename: "remoteEntry.js",
        exposes: { "./oss-app": "./src/federation/OssFederatedApp.tsx" },
        shared: {
          react: sharedReact,
          "react/jsx-runtime": sharedReact,
          "react-dom": sharedReact,
          "react-dom/client": sharedReact,
        },
        bundleAllCSS: true,
        manifest: true,
        dts: false,
        // 不生成 @mf-types 类型包：同一 workspace 内各端直接引用源码类型，运行时不消费该 zip；
        // 构建容器里没有 zip 命令，插件只会留下 0 字节 @mf-types.zip 并让 mf-manifest 指向它。
      }),
      react(),
      tailwindcss(),
      // 多个 Tailwind 联邦同处一个文档时，工具类必须收进各自根节点，避免互相覆盖。
      scopeUtilities(".oss-federated"),
    ],
    resolve: {
      alias: { "@": fileURLToPath(new URL("./src", import.meta.url)) },
    },
    server: {
      port: 5179,
      // 联邦 runtime 在 uiam 的 dev server 下要拿绝对地址取 remoteEntry.js。
      origin: env.VITE_DEV_ORIGIN?.trim() || "http://localhost:5179",
      proxy: {
        "/api": {
          target: proxyTarget,
          changeOrigin: true,
          rewrite: (path) => path.replace(/^\/api/, ""),
        },
        "/oss-svr": {
          target: proxyTarget,
          changeOrigin: true,
          rewrite: (path) => path.replace(/^\/oss-svr/, ""),
        },
        // 统一登录 / 权限 / 审核口令：/adm-rs-svr/adm/auth/... → adm-svr /adm/auth/...
        "/adm-rs-svr": {
          target: env.VITE_ADM_PROXY_TARGET?.trim() || "http://127.0.0.1:9007",
          changeOrigin: true,
          rewrite: (path) => path.replace(/^\/adm-rs-svr/, ""),
        },
      },
    },
    preview: { port: 4179 },
    build: { target: "es2022", sourcemap: false },
    test: {
      environment: "node",
      include: ["src/**/*.test.{ts,tsx}"],
    },
  };
});
