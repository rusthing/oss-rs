import { useState, type FormEvent } from "react";
import { useNavigate, useSearchParams } from "react-router-dom";
import { Database, LockKeyhole, UserRound } from "lucide-react";
import { AUTH_REQUIRED, loginWithPassword } from "@/lib/auth-core";
import { Button, Field, inputClass } from "@/components/ui";

/** 独立站登录页；联邦窗口里由 uiam 宿主统一登录，正常不会走到这里。 */
export default function LoginPage() {
  const navigate = useNavigate();
  const [params] = useSearchParams();
  const [account, setAccount] = useState("");
  const [password, setPassword] = useState("");
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);

  const submit = async (event: FormEvent) => {
    event.preventDefault();
    setError("");
    setBusy(true);
    try {
      await loginWithPassword(account, password);
      const target = params.get("returnUrl") || "/";
      navigate(target.startsWith("/") ? target : "/", { replace: true });
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : "登录失败");
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="flex min-h-full items-center justify-center p-6">
      <form
        onSubmit={submit}
        className="w-full max-w-sm rounded-xl border border-line bg-surface p-6 shadow-panel"
      >
        <div className="mb-6 flex items-center gap-3">
          <div className="flex h-10 w-10 items-center justify-center rounded-xl bg-accent text-on-accent">
            <Database className="h-5 w-5" />
          </div>
          <div>
            <h1 className="text-base font-semibold text-ink">对象存储控制台</h1>
            <p className="text-xs text-muted">登录后管理存储桶与文件</p>
          </div>
        </div>

        <div className="space-y-4">
          <Field label="账号">
            <div className="relative">
              <UserRound className="pointer-events-none absolute left-3 top-2.5 h-4 w-4 text-muted" />
              <input
                className={`${inputClass} pl-9`}
                value={account}
                onChange={(event) => setAccount(event.target.value)}
                autoComplete="username"
                placeholder="请输入账号"
                required={AUTH_REQUIRED}
              />
            </div>
          </Field>
          <Field label="密码">
            <div className="relative">
              <LockKeyhole className="pointer-events-none absolute left-3 top-2.5 h-4 w-4 text-muted" />
              <input
                type="password"
                className={`${inputClass} pl-9`}
                value={password}
                onChange={(event) => setPassword(event.target.value)}
                autoComplete="current-password"
                placeholder="请输入密码"
                required={AUTH_REQUIRED}
              />
            </div>
          </Field>
        </div>

        {error && <p className="mt-4 text-xs text-danger">{error}</p>}
        {!AUTH_REQUIRED && (
          <p className="mt-4 text-xs text-muted">开发免登录模式：直接点击「进入控制台」。</p>
        )}

        <Button type="submit" variant="primary" className="mt-5 w-full" disabled={busy}>
          {busy ? "正在登录…" : AUTH_REQUIRED ? "登录" : "进入控制台"}
        </Button>
      </form>
    </div>
  );
}
