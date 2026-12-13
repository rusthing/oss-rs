import type { AdmMenuContract } from "@/lib/adm-contract";

/** 共享认证内核只依赖这些会话字段；业务 DTO 仍在 `lib/api/types.ts`。 */
export interface AuthSession {
  token: string;
  tokenType: string;
  expireMs: string;
  userId: string;
  name: string;
  nickName?: string;
  accountAvatar?: string;
  loginPswdDefault: boolean;
  auditPswdSet: boolean;
  loginLogId: string;
}

export type AdmMenuVo = AdmMenuContract;
