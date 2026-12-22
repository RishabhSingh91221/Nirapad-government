import { createContext, useCallback, useContext, useEffect, useMemo, useState, type ReactNode } from "react";
import { api, type AuthMe, type LoginStatus, type Role } from "../api/endpoints";
import { setCsrfToken } from "../api/client";

/**
 * anonymous: no session. mfa: a privileged session exists but TOTP is not yet passed.
 * signed_in: fully authenticated for the roles listed.
 */
export type SessionState =
  | { phase: "loading" }
  | { phase: "anonymous" }
  | { phase: "mfa"; accountId: number; roles: Role[]; mode: "code" | "enrol" }
  | { phase: "signed_in"; accountId: number; roles: Role[] };

type SessionValue = {
  session: SessionState;
  signIn: (username: string, password: string) => Promise<void>;
  completeMfa: () => void;
  switchToEnrolment: () => void;
  signOut: () => Promise<void>;
};

const SessionContext = createContext<SessionValue | null>(null);

function fromMe(me: AuthMe): SessionState {
  if (me.mfa_verified) return { phase: "signed_in", accountId: me.account_id, roles: me.roles };
  return { phase: "mfa", accountId: me.account_id, roles: me.roles, mode: "code" };
}

export function SessionProvider({ children }: { children: ReactNode }) {
  const [session, setSession] = useState<SessionState>({ phase: "loading" });

  useEffect(() => {
    let cancelled = false;
    api
      .me()
      .then((me) => {
        if (cancelled) return;
        setCsrfToken(me.csrf_token);
        setSession(fromMe(me));
      })
      .catch(() => {
        if (!cancelled) setSession({ phase: "anonymous" });
      });
    return () => {
      cancelled = true;
    };
  }, []);

  const signIn = useCallback(async (username: string, password: string) => {
    const res = await api.login(username, password);
    setCsrfToken(res.csrf_token);
    const status: LoginStatus = res.status;
    if (status === "signed_in") {
      setSession({ phase: "signed_in", accountId: res.account_id, roles: res.roles });
    } else {
      setSession({
        phase: "mfa",
        accountId: res.account_id,
        roles: res.roles,
        mode: status === "enrolment_required" ? "enrol" : "code",
      });
    }
  }, []);

  const completeMfa = useCallback(() => {
    setSession((prev) =>
      prev.phase === "mfa" ? { phase: "signed_in", accountId: prev.accountId, roles: prev.roles } : prev
    );
  }, []);

  const switchToEnrolment = useCallback(() => {
    setSession((prev) => (prev.phase === "mfa" ? { ...prev, mode: "enrol" } : prev));
  }, []);

  const signOut = useCallback(async () => {
    try {
      await api.logout();
    } catch {
      /* the session may already have expired; clear local state regardless */
    }
    setCsrfToken(null);
    setSession({ phase: "anonymous" });
  }, []);

  const value = useMemo(
    () => ({ session, signIn, completeMfa, switchToEnrolment, signOut }),
    [session, signIn, completeMfa, switchToEnrolment, signOut]
  );

  return <SessionContext.Provider value={value}>{children}</SessionContext.Provider>;
}

export function useSession(): SessionValue {
  const ctx = useContext(SessionContext);
  if (!ctx) throw new Error("useSession must be used inside SessionProvider");
  return ctx;
}

/** Account id of the signed-in user. Screens render only after sign-in, so 0 never reaches the API. */
export function useAccountId(): number {
  const { session } = useSession();
  return session.phase === "signed_in" ? session.accountId : 0;
}
