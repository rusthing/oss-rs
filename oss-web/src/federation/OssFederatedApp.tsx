/**
 * 联邦入口：给 uiam 桌面用的页面级模块。
 *
 * 自带 ToastProvider + MemoryRouter，与独立站共用 AppRoutes。
 * 路由关在窗口内部，不碰宿主地址栏；主题与初始路径由 props 传入。
 */
import { useEffect } from "react";
import { MemoryRouter, useLocation, useNavigate } from "react-router-dom";
import { AppRoutes } from "@/App";
import { ToastProvider } from "@/components/ui";
import "@/styles.css";
import "./federation.css";

export interface OssFederatedProps {
  theme?: "light" | "dark";
  initialPath?: string;
  onRoute?: (path: string, title: string) => void;
  /**
   * 宿主拿到的窗口内导航入口。交了就只换页面（保住窗口内的展开状态和草稿），
   * 不交则宿主退回「改 key 重挂」的老办法。
   */
  navRef?: { current: { go: (path: string) => void } | null };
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

/**
 * 把窗口内的 navigate 交给宿主。
 *
 * uiam 标题栏的前进 / 后退优先走这里：只换当前页，窗口里的展开状态、表单草稿都留着。
 * 宿主拿不到这个入口（旧版远端模块，或组件还没挂上）时才退回「改 key 重挂远端组件」。
 * 用 replace 是因为历史由宿主统一记，子应用再 push 一条只会长出一份对不上的栈。
 */
function NavBridge({ navRef }: { navRef?: OssFederatedProps["navRef"] }) {
  const navigate = useNavigate();
  useEffect(() => {
    if (!navRef) return;
    navRef.current = { go: (path: string) => navigate(path, { replace: true }) };
    return () => {
      navRef.current = null;
    };
  }, [navRef, navigate]);
  return null;
}

export default function OssFederatedApp({
  theme = "light",
  initialPath = "/",
  onRoute,
  navRef,
}: OssFederatedProps) {
  const entry = initialPath.startsWith("/") ? initialPath : "/";
  return (
    <div className="oss-federated" data-theme={theme}>
      <ToastProvider>
        <MemoryRouter initialEntries={[entry]}>
          <RouteReporter onRoute={onRoute} />
          <NavBridge navRef={navRef} />
          <AppRoutes />
        </MemoryRouter>
      </ToastProvider>
    </div>
  );
}
