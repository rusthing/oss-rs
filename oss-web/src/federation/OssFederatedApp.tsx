/**
 * 联邦入口：给 uiam 桌面用的页面级模块。
 *
 * 自带 ToastProvider + MemoryRouter，与独立站共用 AppRoutes。
 * 路由关在窗口内部，不碰宿主地址栏；主题与初始路径由 props 传入。
 */
import { useEffect } from "react";
import { MemoryRouter, useLocation } from "react-router-dom";
import { AppRoutes } from "@/App";
import { ToastProvider } from "@/components/ui";
import "@/styles.css";
import "./federation.css";

export interface OssFederatedProps {
  theme?: "light" | "dark";
  initialPath?: string;
  onRoute?: (path: string, title: string) => void;
}

const PATH_TITLES: Record<string, string> = {
  "/": "对象存储总览",
  "/buckets": "存储桶",
  "/files": "文件台",
};

function titleOf(pathname: string): string {
  return PATH_TITLES[pathname] ?? "对象存储";
}

function RouteReporter({ onRoute }: { onRoute?: OssFederatedProps["onRoute"] }) {
  const { pathname } = useLocation();
  useEffect(() => {
    if (pathname === "/login") return;
    onRoute?.(pathname, titleOf(pathname));
  }, [pathname, onRoute]);
  return null;
}

export default function OssFederatedApp({
  theme = "light",
  initialPath = "/",
  onRoute,
}: OssFederatedProps) {
  const entry = initialPath.startsWith("/") ? initialPath : "/";
  return (
    <div className="oss-federated" data-theme={theme}>
      <ToastProvider>
        <MemoryRouter initialEntries={[entry]}>
          <RouteReporter onRoute={onRoute} />
          <AppRoutes />
        </MemoryRouter>
      </ToastProvider>
    </div>
  );
}
