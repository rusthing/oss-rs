/**
 * 联邦入口：给 uiam 桌面用的页面级模块。
 *
 * 自带 ToastProvider + MemoryRouter，与独立站共用 AppRoutes。
 * 路由关在窗口内部，不碰宿主地址栏；主题与初始路径由 props 传入。
 */
import { useEffect } from "react";
import { MemoryRouter, useLocation, useNavigate } from "react-router-dom";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { AppRoutes } from "@/App";
import "@/app-navigation";
import { AuthProvider, useAuth } from "@/auth/AuthContext";
import { useScopedAppMenus } from "@/components/layout/use-shell-apps";
import { ConfirmProvider, ToastProvider } from "@/components/ui/overlay";
import { markFederated } from "@/lib/shell";
import { titleOfPath } from "./title";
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

markFederated();

function RouteReporter({ onRoute }: { onRoute?: OssFederatedProps["onRoute"] }) {
  const { pathname } = useLocation();
  const { authz } = useAuth();
  const { menus: scopedMenus } = useScopedAppMenus(authz?.menus, authz?.ephemeral === true);
  const title = titleOfPath(pathname, scopedMenus);
  useEffect(() => {
    if (pathname === "/login") return;
    onRoute?.(pathname, title);
  }, [pathname, title, onRoute]);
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

const queryClient = new QueryClient({
  defaultOptions: { queries: { retry: 1, staleTime: 10_000, refetchOnWindowFocus: false } },
});

export default function OssFederatedApp({
  theme = "light",
  initialPath = "/",
  onRoute,
  navRef,
}: OssFederatedProps) {
  const entry = initialPath.startsWith("/") ? initialPath : "/";
  return (
    <div className="oss-federated" data-theme={theme}>
      <QueryClientProvider client={queryClient}>
        <MemoryRouter initialEntries={[entry]}>
          <AuthProvider>
            <ToastProvider>
              <ConfirmProvider>
                <RouteReporter onRoute={onRoute} />
                <NavBridge navRef={navRef} />
                <AppRoutes />
              </ConfirmProvider>
            </ToastProvider>
          </AuthProvider>
        </MemoryRouter>
      </QueryClientProvider>
    </div>
  );
}
