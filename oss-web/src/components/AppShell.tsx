import { useLocation, useNavigate, NavLink, Outlet } from "react-router-dom";
import {
  Database,
  Files,
  LayoutDashboard,
  LogOut,
  ShieldCheck,
} from "lucide-react";
import { API_BASE } from "@/lib/api";
import { logoutRemote, readSession } from "@/lib/auth-core";

const NAV = [
  { to: "/", label: "总览", icon: LayoutDashboard, end: true },
  { to: "/buckets", label: "存储桶", icon: Database, end: false },
  { to: "/files", label: "文件台", icon: Files, end: false },
] as const;

const TITLES: Record<string, string> = {
  "/": "总览",
  "/buckets": "存储桶",
  "/files": "文件台",
};

export function AppShell() {
  const location = useLocation();
  const navigate = useNavigate();
  const session = readSession();
  const title = TITLES[location.pathname] ?? "对象存储";

  const onLogout = async () => {
    await logoutRemote();
    navigate("/login", { replace: true });
  };

  return (
    <div className="flex h-full min-h-[480px]">
      <aside className="hidden w-[200px] shrink-0 flex-col border-r border-line bg-surface md:flex">
        <div className="flex h-14 items-center gap-2.5 border-b border-line px-4">
          <div className="flex h-8 w-8 items-center justify-center rounded-lg bg-accent text-on-accent">
            <Database className="h-4 w-4" />
          </div>
          <div className="leading-tight">
            <div className="text-sm font-semibold text-ink">对象存储</div>
            <div className="text-[10px] text-muted">OSS Console</div>
          </div>
        </div>
        <nav className="flex-1 space-y-1 p-3">
          {NAV.map(({ to, label, icon: Icon, end }) => (
            <NavLink
              key={to}
              to={to}
              end={end}
              className={({ isActive }) =>
                `flex items-center gap-2.5 rounded-lg px-3 py-2 text-sm transition-colors ${
                  isActive ? "bg-accent-soft font-medium text-accent-strong" : "text-ink-soft hover:bg-sunken"
                }`
              }
            >
              <Icon className="h-4 w-4" />
              {label}
            </NavLink>
          ))}
        </nav>
        <div className="border-t border-line p-3 text-[10px] leading-relaxed text-muted">
          <div className="flex items-center gap-1.5">
            <ShieldCheck className="h-3.5 w-3.5" />
            网关注入身份，前端不存令牌
          </div>
          <div className="mt-1 truncate font-mono">{API_BASE}</div>
        </div>
      </aside>

      <div className="flex min-w-0 flex-1 flex-col">
        <header className="flex h-14 shrink-0 items-center justify-between gap-3 border-b border-line bg-surface px-5">
          <div className="flex items-center gap-3">
            <h1 className="text-[15px] font-semibold text-ink">{title}</h1>
            <span className="hidden text-xs text-muted sm:inline">
              存储桶与文件引用的统一管理
            </span>
          </div>
          <div className="flex items-center gap-3" data-federated-hide-user>
            <div className="hidden text-right sm:block">
              <div className="text-xs font-medium text-ink">{session?.nickName || session?.name || "未登录"}</div>
              <div className="font-mono text-[10px] text-muted">#{session?.userId ?? "0"}</div>
            </div>
            <button
              type="button"
              onClick={onLogout}
              title="退出登录"
              className="flex h-8 w-8 items-center justify-center rounded-lg border border-line text-muted hover:bg-sunken hover:text-ink"
            >
              <LogOut className="h-4 w-4" />
            </button>
          </div>
        </header>

        <main className="oss-scroll-thin min-h-0 flex-1 overflow-auto p-5">
          <div className="mx-auto flex h-full max-w-[1200px] flex-col">
            <Outlet />
          </div>
        </main>
      </div>
    </div>
  );
}
