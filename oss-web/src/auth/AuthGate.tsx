/** 登录门：required 模式没有会话就跳本应用登录页；disabled 模式直接放行。 */
import { useEffect, useState, type ReactNode } from "react";
import { Navigate, useLocation } from "react-router-dom";
import {
  SESSION_EXPIRED_EVENT,
  clearSession,
  readSession,
  startSessionWatch,
} from "@/lib/auth-core";

export function AuthGate({ children }: { children: ReactNode }) {
  const [session, setSession] = useState(() => readSession());
  const location = useLocation();

  useEffect(() => {
    const onExpired = () => {
      clearSession();
      setSession(null);
    };
    window.addEventListener(SESSION_EXPIRED_EVENT, onExpired);
    const stopWatch = startSessionWatch();
    return () => {
      window.removeEventListener(SESSION_EXPIRED_EVENT, onExpired);
      stopWatch();
    };
  }, []);

  if (!session) {
    const returnUrl = `${location.pathname}${location.search}`;
    return <Navigate to={`/login?returnUrl=${encodeURIComponent(returnUrl)}`} replace />;
  }
  return <>{children}</>;
}
