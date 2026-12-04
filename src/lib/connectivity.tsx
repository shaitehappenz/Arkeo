import * as React from "react";
import { api } from "./api";
import type { InternetStatus } from "./types";

interface ConnectivityCtx extends InternetStatus {
  /** True while a probe is in flight. */
  checking: boolean;
  /** Force an immediate re-check. */
  recheck: () => Promise<void>;
}

const Ctx = React.createContext<ConnectivityCtx>({
  online: true,
  latencyMs: null,
  via: "",
  checking: false,
  recheck: async () => {},
});

const POLL_MS = 30_000;

/**
 * App-wide internet connectivity. Combines the OS online/offline events (instant)
 * with a backend TCP probe (confirms real reachability, not just a LAN link),
 * re-checked every 30s and whenever the OS reports a change.
 */
export function ConnectivityProvider({ children }: { children: React.ReactNode }) {
  const [state, setState] = React.useState<InternetStatus>({
    online: typeof navigator !== "undefined" ? navigator.onLine : true,
    latencyMs: null,
    via: "",
  });
  const [checking, setChecking] = React.useState(false);

  const recheck = React.useCallback(async () => {
    setChecking(true);
    try {
      setState(await api.checkInternet());
    } catch {
      // Not running under Tauri, or the probe failed outright.
      setState({ online: false, latencyMs: null, via: "" });
    } finally {
      setChecking(false);
    }
  }, []);

  React.useEffect(() => {
    void recheck();
    const id = window.setInterval(() => void recheck(), POLL_MS);
    const onOnline = () => void recheck();
    const onOffline = () => setState({ online: false, latencyMs: null, via: "" });
    window.addEventListener("online", onOnline);
    window.addEventListener("offline", onOffline);
    return () => {
      window.clearInterval(id);
      window.removeEventListener("online", onOnline);
      window.removeEventListener("offline", onOffline);
    };
  }, [recheck]);

  return (
    <Ctx.Provider value={{ ...state, checking, recheck }}>{children}</Ctx.Provider>
  );
}

export function useConnectivity(): ConnectivityCtx {
  return React.useContext(Ctx);
}
