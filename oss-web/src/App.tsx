import { BrowserRouter, HashRouter, Navigate, Route, Routes } from "react-router-dom";
import { AuthGate } from "@/auth/AuthGate";
import { AppShell } from "@/components/AppShell";
import { ToastProvider } from "@/components/ui";
import { OverviewPage } from "@/features/OverviewPage";
import { BucketsPage } from "@/features/BucketsPage";
import { FilesPage } from "@/features/FilesPage";
import LoginPage from "@/pages/LoginPage";

/** 静态服务器不方便配 SPA 回退时，用 hash 路由避免刷新 404。 */
const USE_HASH = import.meta.env.VITE_ROUTER === "hash";
const BASENAME = USE_HASH ? "" : import.meta.env.BASE_URL.replace(/\/+$/, "");
const Router = USE_HASH ? HashRouter : BrowserRouter;

/** 独立入口与联邦入口共用这张路由表；外层需已有 Router。 */
export function AppRoutes() {
  return (
    <Routes>
      <Route path="login" element={<LoginPage />} />
      <Route
        element={
          <AuthGate>
            <AppShell />
          </AuthGate>
        }
      >
        <Route index element={<OverviewPage />} />
        <Route path="buckets" element={<BucketsPage />} />
        <Route path="files" element={<FilesPage />} />
        <Route path="*" element={<Navigate to="/" replace />} />
      </Route>
    </Routes>
  );
}

export default function App() {
  return (
    <ToastProvider>
      <Router basename={BASENAME || undefined}>
        <AppRoutes />
      </Router>
    </ToastProvider>
  );
}
