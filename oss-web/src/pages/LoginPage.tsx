import { useNavigate, useSearchParams } from "react-router-dom";
import { useAuth } from "@/auth/AuthContext";
import { LoginShell } from "@/login/LoginShell";

function safeReturnUrl(raw: string | null): string {
  if (
    !raw ||
    !raw.startsWith("/") ||
    raw.startsWith("//") ||
    raw.includes("\\") ||
    /[\u0000-\u001f]/.test(raw) ||
    raw.split(/[?#]/)[0] === "/login"
  ) {
    return "/";
  }
  return raw;
}

export function LoginPage() {
  const { login } = useAuth();
  const navigate = useNavigate();
  const [params] = useSearchParams();
  const returnUrl = safeReturnUrl(params.get("returnUrl"));

  async function submit(account: string, password: string) {
    try {
      await login(account, password);
    } catch (reason) {
      throw reason instanceof Error ? reason : new Error("登录失败，请稍后重试");
    }
    navigate(returnUrl, { replace: true });
  }

  // brands.tsx 的既有品牌键中没有 oss；先复用 syn 的版式之外的统一登录骨架，
  // 通过下方 oss 品牌注册显示本端文案，不复制第二套 LoginShell。
  return <LoginShell brand="oss" onSubmit={submit} />;
}

export default LoginPage;
