import * as React from "react";
import { api, ApiError } from "./api";
import type { Role, SessionInfo } from "./types";

interface AuthState {
  token: string | null;
  role: Role | null;
  username: string | null;
  forcePwChange: boolean;
  idleTimeoutMs: number;
}

interface AuthContextValue extends AuthState {
  login: (username: string, password: string) => Promise<SessionInfo>;
  logout: () => Promise<void>;
  lock: () => Promise<void>;
  clearForceFlag: () => void;
  setIdleTimeout: (minutes: number) => void;
}

const AuthContext = React.createContext<AuthContextValue | null>(null);

const INITIAL: AuthState = {
  token: null,
  role: null,
  username: null,
  forcePwChange: false,
  idleTimeoutMs: 10 * 60 * 1000,
};

export function AuthProvider({ children }: { children: React.ReactNode }) {
  const [state, setState] = React.useState<AuthState>(INITIAL);
  const idleTimer = React.useRef<number | null>(null);

  const doLock = React.useCallback(async () => {
    const token = state.token;
    setState((s) => ({ ...s, token: null, role: null, forcePwChange: false }));
    if (token) {
      try {
        await api.lockSession(token);
      } catch {
        /* best effort */
      }
    }
  }, [state.token]);

  // Idle auto-lock: reset timer on user activity; lock when it elapses.
  React.useEffect(() => {
    if (!state.token) return;
    const reset = () => {
      if (idleTimer.current) window.clearTimeout(idleTimer.current);
      idleTimer.current = window.setTimeout(() => {
        void doLock();
      }, state.idleTimeoutMs);
    };
    const events = ["mousemove", "keydown", "click", "scroll"];
    events.forEach((e) => window.addEventListener(e, reset, { passive: true }));
    reset();
    return () => {
      events.forEach((e) => window.removeEventListener(e, reset));
      if (idleTimer.current) window.clearTimeout(idleTimer.current);
    };
  }, [state.token, state.idleTimeoutMs, doLock]);

  const value: AuthContextValue = {
    ...state,
    login: async (username, password) => {
      const info = await api.login(username, password);
      setState((s) => ({
        ...s,
        token: info.token,
        role: info.role,
        username: info.username,
        forcePwChange: info.forcePwChange,
      }));
      return info;
    },
    logout: async () => {
      const token = state.token;
      setState(INITIAL);
      if (token) {
        try {
          await api.logout(token);
        } catch {
          /* best effort */
        }
      }
    },
    lock: doLock,
    clearForceFlag: () => setState((s) => ({ ...s, forcePwChange: false })),
    setIdleTimeout: (minutes) =>
      setState((s) => ({ ...s, idleTimeoutMs: Math.max(1, minutes) * 60 * 1000 })),
  };

  return <AuthContext.Provider value={value}>{children}</AuthContext.Provider>;
}

export function useAuth(): AuthContextValue {
  const ctx = React.useContext(AuthContext);
  if (!ctx) throw new Error("useAuth must be used within AuthProvider");
  return ctx;
}

/** Narrow helper: is the current error an expired-session error? */
export function isSessionError(e: unknown): boolean {
  return e instanceof ApiError && e.code === "ErrUnauthorized";
}
