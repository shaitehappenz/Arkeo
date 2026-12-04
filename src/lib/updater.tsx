import * as React from "react";
import { check, type Update } from "@tauri-apps/plugin-updater";
import { relaunch } from "@tauri-apps/plugin-process";
import { toast } from "@/components/ui/use-toast";
import { useConnectivity } from "./connectivity";

export type UpdatePhase =
  | "idle"
  | "checking"
  | "available"
  | "downloading"
  | "ready"
  | "error";

interface UpdaterCtx {
  phase: UpdatePhase;
  version: string | null;
  notes: string | null;
  /** 0..100 download progress (best-effort). */
  progress: number;
  error: string | null;
  /** Check GitHub for a newer release. `silent` suppresses the "up to date" toast. */
  checkNow: (opts?: { silent?: boolean }) => Promise<void>;
  /** Download, install, and relaunch into the new version. */
  installNow: () => Promise<void>;
  dismiss: () => void;
}

const Ctx = React.createContext<UpdaterCtx>({
  phase: "idle",
  version: null,
  notes: null,
  progress: 0,
  error: null,
  checkNow: async () => {},
  installNow: async () => {},
  dismiss: () => {},
});

export function UpdaterProvider({ children }: { children: React.ReactNode }) {
  const { online } = useConnectivity();
  const [phase, setPhase] = React.useState<UpdatePhase>("idle");
  const [progress, setProgress] = React.useState(0);
  const [error, setError] = React.useState<string | null>(null);
  const updateRef = React.useRef<Update | null>(null);
  const [meta, setMeta] = React.useState<{ version: string | null; notes: string | null }>({
    version: null,
    notes: null,
  });
  const autoCheckedRef = React.useRef(false);

  const checkNow = React.useCallback(
    async (opts?: { silent?: boolean }) => {
      setError(null);
      setPhase("checking");
      try {
        const update = await check();
        if (update) {
          updateRef.current = update;
          setMeta({ version: update.version, notes: update.body ?? null });
          setPhase("available");
        } else {
          setPhase("idle");
          if (!opts?.silent) {
            toast({
              variant: "success",
              title: "You're up to date",
              description: "Arkeo is running the latest version.",
            });
          }
        }
      } catch (e) {
        setPhase(opts?.silent ? "idle" : "error");
        const msg = e instanceof Error ? e.message : String(e);
        setError(msg);
        if (!opts?.silent) {
          toast({
            variant: "destructive",
            title: "Update check failed",
            description: msg,
          });
        }
      }
    },
    [],
  );

  const installNow = React.useCallback(async () => {
    const update = updateRef.current;
    if (!update) return;
    setError(null);
    setPhase("downloading");
    setProgress(0);
    try {
      let total = 0;
      let got = 0;
      await update.downloadAndInstall((event) => {
        switch (event.event) {
          case "Started":
            total = event.data.contentLength ?? 0;
            setProgress(0);
            break;
          case "Progress":
            got += event.data.chunkLength;
            if (total > 0) setProgress(Math.min(100, Math.round((got / total) * 100)));
            break;
          case "Finished":
            setProgress(100);
            break;
        }
      });
      setPhase("ready");
      // Relaunch into the freshly installed version.
      await relaunch();
    } catch (e) {
      const msg = e instanceof Error ? e.message : String(e);
      setError(msg);
      setPhase("error");
      toast({ variant: "destructive", title: "Update failed", description: msg });
    }
  }, []);

  const dismiss = React.useCallback(() => setPhase("idle"), []);

  // One silent auto-check shortly after the app is online.
  React.useEffect(() => {
    if (!online || autoCheckedRef.current) return;
    autoCheckedRef.current = true;
    const t = window.setTimeout(() => void checkNow({ silent: true }), 4000);
    return () => window.clearTimeout(t);
  }, [online, checkNow]);

  return (
    <Ctx.Provider
      value={{
        phase,
        version: meta.version,
        notes: meta.notes,
        progress,
        error,
        checkNow,
        installNow,
        dismiss,
      }}
    >
      {children}
    </Ctx.Provider>
  );
}

export function useUpdater(): UpdaterCtx {
  return React.useContext(Ctx);
}
